package eu.makoclient.oracle;

import java.io.File;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import org.lwjgl.BufferUtils;
import org.lwjgl.opengl.GL11;
import org.lwjgl.opengl.GL30;
import net.minecraft.client.MinecraftClient;
import net.minecraft.client.gui.screen.GameMenuScreen;
import net.minecraft.client.gui.screen.ResourcePackScreen;
import net.minecraft.client.gui.screen.SettingsScreen;
import net.minecraft.client.gui.screen.VideoOptionsScreen;
import net.minecraft.client.gui.screen.multiplayer.MultiplayerScreen;
import net.minecraft.client.gui.screen.options.ChatOptionsScreen;
import net.minecraft.client.gui.screen.options.ControlsOptionsScreen;
import net.minecraft.client.gui.screen.options.LanguageOptionsScreen;
import net.minecraft.client.gui.screen.options.SkinOptionsScreen;
import net.minecraft.client.gui.screen.world.CreateWorldScreen;
import net.minecraft.client.gui.screen.world.SelectWorldScreen;
import net.minecraft.client.gui.widget.ListWidget;
import net.minecraft.client.option.KeyBinding;
import net.minecraft.client.util.ScreenshotUtils;
import org.lwjgl.opengl.Display;

public final class Shot {
	private static final String DIR = System.getProperty("mako.shot.dir");
	private static final long START_MS = Long.getLong("mako.shot.start", 3000L);
	private static final long EVERY_MS = Long.getLong("mako.shot.every", 100L);
	private static final int COUNT = Integer.getInteger("mako.shot.count", 1);
	private static final boolean TAB = Boolean.getBoolean("mako.shot.tab");
	private static final String SCREEN = System.getProperty("mako.shot.screen", "");
	private static boolean screenOpened;
	private static boolean tabClicked;
	private static final int SCROLL = Integer.getInteger("mako.shot.scroll", 0);

	private static final String PROBE_OUT = System.getProperty("mako.probe.out");
	private static final int PROBE_X0 = Integer.getInteger("mako.probe.x0", 0);
	private static final int PROBE_X1 = Integer.getInteger("mako.probe.x1", 1);
	private static final int PROBE_Y = Integer.getInteger("mako.probe.y", 0);
	private static final long PROBE_UNTIL_MS = Long.getLong("mako.probe.ms", 12000L);
	private static final StringBuilder PROBE_LOG = new StringBuilder();
	private static boolean probeWritten;

	private static long joinedAt;
	private static int taken;

	private Shot() {
	}

	private static int fboId(MinecraftClient mc) {
		Object fb = mc.getFramebuffer();
		for (java.lang.reflect.Field f : fb.getClass().getDeclaredFields()) {
			if (f.getType() == int.class && (f.getName().equals("field_7986") || f.getName().equals("fbo") || f.getName().equals("f"))) {
				try {
					f.setAccessible(true);
					return f.getInt(fb);
				} catch (IllegalAccessException e) {
					throw new IllegalStateException(e);
				}
			}
		}
		throw new IllegalStateException("no fbo field");
	}

	private static void probe(MinecraftClient mc, long now) {
		if (PROBE_OUT == null || probeWritten) {
			return;
		}
		if (now - joinedAt > PROBE_UNTIL_MS) {
			probeWritten = true;
			try {
				Files.write(new File(PROBE_OUT).toPath(), PROBE_LOG.toString().getBytes(StandardCharsets.UTF_8));
			} catch (IOException e) {
				throw new IllegalStateException(e);
			}
			System.exit(0);
		}
		int width = PROBE_X1 - PROBE_X0;
		ByteBuffer buffer = BufferUtils.createByteBuffer(width * 3);
		GL30.glBindFramebuffer(GL30.GL_READ_FRAMEBUFFER, fboId(mc));
		GL11.glReadPixels(PROBE_X0, Display.getHeight() - 1 - PROBE_Y, width, 1, GL11.GL_RGB, GL11.GL_UNSIGNED_BYTE, buffer);
		GL30.glBindFramebuffer(GL30.GL_READ_FRAMEBUFFER, 0);
		PROBE_LOG.append(now);
		for (int i = 0; i < width * 3; i++) {
			PROBE_LOG.append(' ').append(buffer.get(i) & 0xff);
		}
		PROBE_LOG.append('\n');
	}

	private static void openScreen(MinecraftClient mc) {
		switch (SCREEN) {
			case "options":
				mc.setScreen(new SettingsScreen(null, mc.options));
				break;
			case "video":
				mc.setScreen(new VideoOptionsScreen(null, mc.options));
				break;
			case "controls":
				mc.setScreen(new ControlsOptionsScreen(null, mc.options));
				break;
			case "pause":
				mc.setScreen(new GameMenuScreen());
				break;
			case "multiplayer":
				mc.setScreen(new MultiplayerScreen(null));
				break;
			case "pause-achievements":
				mc.setScreen(new GameMenuScreen());
				clickScreen(mc, mc.currentScreen.width / 2 - 50, 100);
				break;
			case "pause-stats":
			case "pause-stats-blocks":
			case "pause-stats-items":
			case "pause-stats-mobs":
				mc.setScreen(new GameMenuScreen());
				clickScreen(mc, mc.currentScreen.width / 2 + 50, 100);
				break;
			case "direct-connect":
				mc.setScreen(new MultiplayerScreen(null));
				clickScreen(mc, mc.currentScreen.width / 2, mc.currentScreen.height - 42);
				break;
			case "direct-connect-join":
				// type an address into the Direct Connect field and press Join Server; the game stores it as lastServer
				mc.setScreen(new MultiplayerScreen(null));
				clickScreen(mc, mc.currentScreen.width / 2, mc.currentScreen.height - 42);
				typeScreen(mc, System.getProperty("mako.shot.text", "Play.Example.com:25599"));
				clickScreen(mc, mc.currentScreen.width / 2, mc.currentScreen.height / 4 + 96 + 12);
				break;
			case "add-server":
				mc.setScreen(new MultiplayerScreen(null));
				clickScreen(mc, mc.currentScreen.width / 2 + 104, mc.currentScreen.height - 42);
				break;
			case "edit-server":
				// select the first saved server, then press Edit (left button of the second button row)
				mc.setScreen(new MultiplayerScreen(null));
				clickScreen(mc, mc.currentScreen.width / 2 - 60, 50);
				clickScreen(mc, mc.currentScreen.width / 2 - 119, mc.currentScreen.height - 18);
				break;
			case "language":
				mc.setScreen(new LanguageOptionsScreen(null, mc.options, mc.getLanguageManager()));
				break;
			case "chat":
				mc.setScreen(new ChatOptionsScreen(null, mc.options));
				break;
			case "skin":
				mc.setScreen(new SkinOptionsScreen(null));
				break;
			case "packs":
				mc.setScreen(new ResourcePackScreen(null));
				break;
			case "worlds":
				mc.setScreen(new SelectWorldScreen(null));
				break;
			case "create-world":
				mc.setScreen(new CreateWorldScreen(null));
				break;
			case "create-world-more":
				mc.setScreen(new CreateWorldScreen(null));
				clickScreen(mc, mc.currentScreen.width / 2, 197);
				break;
			default:
				throw new IllegalArgumentException("unknown screen " + SCREEN);
		}
	}

	private static void clickScreen(MinecraftClient mc, int x, int y) {
		for (Class<?> c = mc.currentScreen.getClass(); c != null; c = c.getSuperclass()) {
			for (java.lang.reflect.Method m : c.getDeclaredMethods()) {
				Class<?>[] p = m.getParameterTypes();
				if (m.getName().equals("mouseClicked") && p.length == 3 && p[0] == int.class && p[1] == int.class && p[2] == int.class) {
					try {
						m.setAccessible(true);
						m.invoke(mc.currentScreen, x, y, 0);
						return;
					} catch (ReflectiveOperationException e) {
						throw new IllegalStateException(e);
					}
				}
			}
		}
		throw new IllegalStateException("no mouseClicked");
	}

	private static void typeScreen(MinecraftClient mc, String text) {
		for (char ch : text.toCharArray()) {
			search:
			for (Class<?> c = mc.currentScreen.getClass(); c != null; c = c.getSuperclass()) {
				for (java.lang.reflect.Method m : c.getDeclaredMethods()) {
					Class<?>[] p = m.getParameterTypes();
					if (m.getName().equals("keyPressed") && p.length == 2 && p[0] == char.class && p[1] == int.class) {
						try {
							m.setAccessible(true);
							m.invoke(mc.currentScreen, ch, 0);
						} catch (ReflectiveOperationException e) {
							throw new IllegalStateException(e);
						}
						break search;
					}
				}
			}
		}
	}

	private static void scrollList(MinecraftClient mc) {
		Object screen = mc.currentScreen;
		if (screen == null) {
			return;
		}
		for (java.lang.reflect.Field f : screen.getClass().getDeclaredFields()) {
			if (ListWidget.class.isAssignableFrom(f.getType())) {
				try {
					f.setAccessible(true);
					((ListWidget) f.get(screen)).scroll(SCROLL);
				} catch (IllegalAccessException e) {
					throw new IllegalStateException(e);
				}
				return;
			}
		}
	}

	public static void beforeFrame(MinecraftClient mc) {
		if ((DIR == null && PROBE_OUT == null) || mc.world == null || mc.player == null || (DIR != null && PROBE_OUT == null && taken >= COUNT)) {
			return;
		}
		long now = System.currentTimeMillis();
		if (joinedAt == 0) {
			joinedAt = now;
		}
		probe(mc, now);
		if (TAB) {
			KeyBinding.setKeyPressed(mc.options.playerListKey.getCode(), true);
		}
		if (!SCREEN.isEmpty() && !screenOpened && now - joinedAt >= START_MS / 2) {
			screenOpened = true;
			openScreen(mc);
		}
		if (SCREEN.startsWith("pause-stats-") && !tabClicked && now - joinedAt >= START_MS * 3 / 4) {
			// the tab buttons work once the statistics have arrived; they sit at height - 52, 80 wide, from width / 2 - 160
			tabClicked = true;
			int index = SCREEN.endsWith("blocks") ? 1 : SCREEN.endsWith("items") ? 2 : 3;
			clickScreen(mc, mc.currentScreen.width / 2 - 160 + index * 80 + 40, mc.currentScreen.height - 42);
		}
		if (DIR == null || taken >= COUNT || now - joinedAt < START_MS + taken * EVERY_MS) {
			return;
		}
		ScreenshotUtils.saveScreenshot(new File(DIR), "shot-" + now + ".png", Display.getWidth(), Display.getHeight(), mc.getFramebuffer());
		taken++;
		if (SCROLL != 0) {
			scrollList(mc);
		}
		if (taken >= COUNT && PROBE_OUT == null) {
			System.exit(0);
		}
	}
}
