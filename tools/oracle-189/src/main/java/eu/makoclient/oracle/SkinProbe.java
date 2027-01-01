package eu.makoclient.oracle;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.mojang.authlib.minecraft.MinecraftProfileTexture;
import java.awt.image.BufferedImage;
import java.io.File;
import java.io.IOException;
import java.io.Writer;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.TreeMap;
import javax.imageio.ImageIO;
import net.minecraft.client.MinecraftClient;
import net.minecraft.util.Identifier;
import org.lwjgl.BufferUtils;
import org.lwjgl.opengl.GL11;

/**
 * What the real client makes of a skin file. It gets made-up skins from the server that the scenario folder's
 * during.sh starts on this machine, and the textures it draws players with are read back.
 */
final class SkinProbe {
	private static final int WAIT = 200;
	private static final Map<String, Identifier> LOADED = new LinkedHashMap<>();
	private static int ticks;

	private SkinProbe() {
	}

	/** True once the skins are written, or when this run asks for none. */
	static boolean done(MinecraftClient mc, File outDir) {
		if (ticks > WAIT || !new File(System.getProperty("mako.oracle.scenarios"), "skin-probe.txt").exists()) {
			return true;
		}
		try {
			if (ticks == 0) {
				load(mc, outDir);
			}
			if (++ticks > WAIT) {
				write(mc, outDir);
			}
		} catch (IOException | ReflectiveOperationException e) {
			throw new IllegalStateException("skin probe", e);
		}
		return false;
	}

	/** Every picture by name: what is clear in it, the rest is solid. */
	static Map<String, BufferedImage> pictures() {
		Map<String, BufferedImage> out = new LinkedHashMap<>();
		out.put("solid", picture(64, 255, -1, -1, 0));
		out.put("legacy_solid", picture(32, 255, -1, -1, 0));
		for (int alpha : new int[] {0, 1, 25, 26, 100, 127, 128, 200, 254}) {
			out.put("all_" + alpha, picture(64, alpha, -1, -1, 0));
			out.put("legacy_all_" + alpha, picture(32, alpha, -1, -1, 0));
			out.put("hat_" + alpha, picture(64, 255, 41, 10, alpha));
			out.put("legacy_hat_" + alpha, picture(32, 255, 41, 10, alpha));
		}
		for (int y = 2; y < 64; y += 4) {
			for (int x = 1; x < 64; x += 4) {
				out.put("hole_" + x + "_" + y, picture(64, 255, x, y, 0));
				if (y < 32) {
					out.put("legacy_hole_" + x + "_" + y, picture(32, 255, x, y, 0));
				}
			}
		}
		return out;
	}

	private static BufferedImage picture(int height, int alpha, int holeX, int holeY, int hole) {
		BufferedImage image = new BufferedImage(64, height, BufferedImage.TYPE_INT_ARGB);
		for (int y = 0; y < height; y++) {
			for (int x = 0; x < 64; x++) {
				int a = x == holeX && y == holeY ? hole : alpha;
				image.setRGB(x, y, a << 24 | (x * 3 + 20) << 16 | (y * 3 + 20) << 8 | 90);
			}
		}
		return image;
	}

	private static void load(MinecraftClient mc, File outDir) throws IOException, ReflectiveOperationException {
		Object provider = null;
		Method loader = null;
		for (Method method : MinecraftClient.class.getMethods()) {
			if (method.getParameterCount() != 0) {
				continue;
			}
			for (Method inner : method.getReturnType().getDeclaredMethods()) {
				Class<?>[] types = inner.getParameterTypes();
				if (types.length == 2 && types[0] == MinecraftProfileTexture.class
						&& types[1] == MinecraftProfileTexture.Type.class && inner.getReturnType() == Identifier.class) {
					provider = method.invoke(mc);
					loader = inner;
				}
			}
		}
		if (provider == null) {
			throw new IllegalStateException("no skin provider");
		}
		File served = new File(outDir, "texture");
		served.mkdirs();
		for (Map.Entry<String, BufferedImage> entry : pictures().entrySet()) {
			String hash = "mako" + entry.getKey().replace("_", "x");
			ImageIO.write(entry.getValue(), "png", new File(served, hash));
			MinecraftProfileTexture texture = new MinecraftProfileTexture("http://textures.minecraft.net/texture/" + hash, null);
			loader.setAccessible(true);
			LOADED.put(entry.getKey(), (Identifier) loader.invoke(provider, texture, MinecraftProfileTexture.Type.SKIN));
		}
	}

	private static void write(MinecraftClient mc, File outDir) throws IOException, ReflectiveOperationException {
		Object textures = mc.getTextureManager();
		Method find = null;
		for (Method method : textures.getClass().getMethods()) {
			if (method.getParameterCount() == 1 && method.getParameterTypes()[0] == Identifier.class
					&& method.getReturnType() != void.class && method.getReturnType() != boolean.class
					&& !method.getReturnType().isPrimitive()) {
				find = method;
			}
		}
		if (find == null) {
			throw new IllegalStateException("no texture lookup");
		}
		int bound = GL11.glGetInteger(GL11.GL_TEXTURE_BINDING_2D);
		Map<String, Object> out = new TreeMap<>();
		for (Map.Entry<String, Identifier> entry : LOADED.entrySet()) {
			GL11.glBindTexture(GL11.GL_TEXTURE_2D, glId(find.invoke(textures, entry.getValue())));
			int width = GL11.glGetTexLevelParameteri(GL11.GL_TEXTURE_2D, 0, GL11.GL_TEXTURE_WIDTH);
			int height = GL11.glGetTexLevelParameteri(GL11.GL_TEXTURE_2D, 0, GL11.GL_TEXTURE_HEIGHT);
			ByteBuffer pixels = BufferUtils.createByteBuffer(width * height * 4).order(ByteOrder.BIG_ENDIAN);
			GL11.glPixelStorei(GL11.GL_PACK_ALIGNMENT, 1);
			GL11.glGetTexImage(GL11.GL_TEXTURE_2D, 0, GL11.GL_RGBA, GL11.GL_UNSIGNED_BYTE, pixels);
			int[] rgba = new int[width * height];
			for (int i = 0; i < rgba.length; i++) {
				rgba[i] = pixels.getInt(i * 4);
			}
			out.put(entry.getKey(), describe(width, height, rgba));
		}
		GL11.glBindTexture(GL11.GL_TEXTURE_2D, bound);
		Gson gson = new GsonBuilder().setPrettyPrinting().create();
		try (Writer writer = Files.newBufferedWriter(new File(outDir, "skins.json").toPath(), StandardCharsets.UTF_8)) {
			gson.toJson(out, writer);
		}
	}

	private static int glId(Object texture) throws ReflectiveOperationException {
		for (Class<?> type = texture.getClass(); type != Object.class; type = type.getSuperclass()) {
			for (Method method : type.getDeclaredMethods()) {
				if (method.getParameterCount() == 0 && method.getReturnType() == int.class
						&& Modifier.isPublic(method.getModifiers()) && !method.getName().equals("hashCode")) {
					method.setAccessible(true);
					return (Integer) method.invoke(texture);
				}
			}
		}
		throw new IllegalStateException("no texture id in " + texture.getClass());
	}

	/** The size, one pixel of each layer as RGBA, and the alpha of all pixels as "value*count" in reading order. */
	static Map<String, Object> describe(int width, int height, int[] rgba) {
		Map<String, Object> out = new LinkedHashMap<>();
		out.put("size", width + "x" + height);
		for (int[] at : new int[][] {{8, 9}, {41, 10}, {20, 21}, {20, 37}, {20, 53}, {5, 53}}) {
			if (at[0] < width && at[1] < height) {
				out.put(at[0] + "," + at[1], String.format("%08x", rgba[at[1] * width + at[0]]));
			}
		}
		StringBuilder alphas = new StringBuilder();
		int start = 0;
		for (int i = 1; i <= rgba.length; i++) {
			if (i == rgba.length || (rgba[i] & 255) != (rgba[start] & 255)) {
				alphas.append(alphas.length() == 0 ? "" : " ").append(rgba[start] & 255).append('*').append(i - start);
				start = i;
			}
		}
		out.put("alpha", alphas.toString());
		return out;
	}
}
