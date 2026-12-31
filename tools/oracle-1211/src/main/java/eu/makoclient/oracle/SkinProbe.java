package eu.makoclient.oracle;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.mojang.authlib.GameProfile;
import java.awt.image.BufferedImage;
import java.io.File;
import java.io.IOException;
import java.io.Writer;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.TreeMap;
import java.util.function.Supplier;
import javax.imageio.ImageIO;
import net.minecraft.client.Minecraft;
import net.minecraft.resources.Identifier;

/**
 * What the real client makes of a skin file. It gets made-up skins from the server that the scenario folder's
 * during.sh starts on this machine, and the textures it draws players with are read back.
 */
final class SkinProbe {
	private static final int WAIT = 200;
	private static final Map<String, Supplier<?>> LOADED = new LinkedHashMap<>();
	private static int ticks;

	private SkinProbe() {
	}

	/** True once the skins are written, or when this run asks for none. */
	static boolean done(Minecraft mc, File outDir) {
		if (ticks > WAIT || !new File(System.getProperty("mako.oracle.scenarios"), "skin-probe.txt").exists()) {
			return true;
		}
		try {
			if (ticks == 0) {
				load(mc, outDir);
			}
			for (Supplier<?> skin : LOADED.values()) {
				skin.get();
			}
			if (++ticks > WAIT) {
				write(mc, outDir);
			}
		} catch (Exception e) {
			throw new IllegalStateException("skin probe", e);
		}
		return false;
	}

	/** Every picture by name: what is clear in it, the rest is solid. */
	private static Map<String, BufferedImage> pictures() {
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

	private static void load(Minecraft mc, File outDir) throws Exception {
		Object skins = mc.getSkinManager();
		Method lookup = null;
		for (Method method : skins.getClass().getMethods()) {
			Class<?>[] types = method.getParameterTypes();
			if (types.length == 2 && types[0] == GameProfile.class && types[1] == boolean.class
					&& method.getReturnType() == Supplier.class) {
				lookup = method;
			}
		}
		if (lookup == null) {
			throw new IllegalStateException("no skin lookup");
		}
		File served = new File(outDir, "texture");
		served.mkdirs();
		for (Map.Entry<String, BufferedImage> entry : pictures().entrySet()) {
			String hash = "mako" + entry.getKey().replace("_", "x");
			ImageIO.write(entry.getValue(), "png", new File(served, hash));
			GameProfile profile = FakePlayer.profileOf(entry.getKey(), hash, null, false);
			LOADED.put(entry.getKey(), (Supplier<?>) lookup.invoke(skins, profile, false));
		}
	}

	private static void write(Minecraft mc, File outDir) throws Exception {
		Map<String, Object> out = new TreeMap<>();
		for (Map.Entry<String, Supplier<?>> entry : LOADED.entrySet()) {
			Object skin = entry.getValue().get();
			Identifier id = (Identifier) Oracle.reflect(Oracle.reflect(skin, "body"), "texturePath");
			Object texture = mc.getTextureManager().getTexture(id);
			Object pixels = Oracle.reflect(texture, "getPixels");
			if (pixels == null) {
				out.put(entry.getKey(), "no pixels: " + id + " " + texture.getClass().getName());
				continue;
			}
			int width = (Integer) Oracle.reflect(pixels, "getWidth");
			int height = (Integer) Oracle.reflect(pixels, "getHeight");
			Method pixel = pixels.getClass().getMethod("getPixel", int.class, int.class);
			int[] rgba = new int[width * height];
			for (int i = 0; i < rgba.length; i++) {
				rgba[i] = Integer.rotateLeft((Integer) pixel.invoke(pixels, i % width, i / width), 8);
			}
			out.put(entry.getKey(), describe(width, height, rgba));
		}
		Gson gson = new GsonBuilder().setPrettyPrinting().create();
		try (Writer writer = Files.newBufferedWriter(new File(outDir, "skins.json").toPath(), StandardCharsets.UTF_8)) {
			gson.toJson(out, writer);
		}
	}

	/** The size, one pixel of each layer as RGBA, and the alpha of all pixels as "value*count" in reading order. */
	private static Map<String, Object> describe(int width, int height, int[] rgba) {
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
				alphas.append(alphas.isEmpty() ? "" : " ").append(rgba[start] & 255).append('*').append(i - start);
				start = i;
			}
		}
		out.put("alpha", alphas.toString());
		return out;
	}
}
