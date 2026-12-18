package eu.makoclient.oracle;

import com.google.gson.Gson;
import com.google.gson.reflect.TypeToken;
import java.io.File;
import java.io.Reader;
import java.lang.reflect.Field;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.components.Button;
import net.minecraft.client.gui.components.events.GuiEventListener;
import net.minecraft.client.gui.screens.ConnectScreen;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.gui.screens.TitleScreen;
import net.minecraft.client.multiplayer.ServerData;
import net.minecraft.client.multiplayer.resolver.ServerAddress;

/**
 * Resource pack mode: the real client joins tools/pack-fixture-server.py once per scenario in
 * `-Dmako.oracle.packscenarios`, presses a button of the consent screen (the scenario's
 * "press": 0 first button, 1 second, -1 none), waits for the server to end the connection and
 * goes on to the next scenario. The server logs what the client sent.
 */
final class PackSession {
	private enum Phase { TITLE, CONNECT, PROMPT, END, DONE }

	private static final String ADDRESS = System.getProperty("mako.oracle.packserver");
	private static final String SCENARIOS = System.getProperty("mako.oracle.packscenarios");
	private static final int PROMPT_TICKS = 600;
	private static final int END_TICKS = 1200;

	private static List<Map<String, Object>> scenarios;
	private static Phase phase = Phase.TITLE;
	private static int index = -1;
	private static int ticks;

	private PackSession() {
	}

	static boolean active() {
		return ADDRESS != null && SCENARIOS != null;
	}

	static void tick(Minecraft mc) {
		try {
			step(mc);
		} catch (Exception e) {
			e.printStackTrace();
			log("FAILED " + e);
			mc.stop();
		}
	}

	private static void step(Minecraft mc) throws Exception {
		if (scenarios == null) {
			try (Reader reader = Files.newBufferedReader(new File(SCENARIOS).toPath(), StandardCharsets.UTF_8)) {
				scenarios = new Gson().fromJson(reader, new TypeToken<List<Map<String, Object>>>() { }.getType());
			}
			log("loaded " + scenarios.size() + " pack scenarios");
		}
		ticks++;
		Screen screen = mc.screen;
		String name = screen == null ? "none" : screen.getClass().getSimpleName();
		switch (phase) {
			case TITLE -> {
				if (ticks % 200 == 0) {
					log("waiting on screen " + name + " overlay " + (mc.getOverlay() != null));
				}
				if (screen != null && mc.getOverlay() == null && ticks > 60) {
					index++;
					if (index >= scenarios.size()) {
						phase = Phase.DONE;
						log("all pack scenarios done");
						mc.stop();
						return;
					}
					log("scenario " + scenarios.get(index).get("name"));
					ServerData data = new ServerData("pack", ADDRESS, ServerData.Type.OTHER);
					ConnectScreen.startConnecting(screen, mc, ServerAddress.parseString(ADDRESS), data, false, null);
					phase = Phase.PROMPT;
					ticks = 0;
				}
			}
			case PROMPT -> {
				if (name.contains("PackConfirmScreen")) {
					int press = ((Number) scenarios.get(index).getOrDefault("press", 0)).intValue();
					if (ticks > 20 && press >= 0) {
						press(screen, press);
						phase = Phase.END;
						ticks = 0;
					}
				} else if (name.contains("Disconnected") || ticks > PROMPT_TICKS) {
					log("no prompt (" + name + ")");
					phase = Phase.END;
					ticks = 0;
				}
			}
			case END -> {
				boolean over = name.contains("Disconnected") || screen instanceof TitleScreen;
				if (over || ticks > END_TICKS) {
					log("scenario over on " + name + " after " + ticks + " ticks");
					if (mc.level != null || mc.getConnection() != null) {
						mc.disconnect(new TitleScreen(), false);
					} else {
						mc.setScreen(new TitleScreen());
					}
					phase = Phase.TITLE;
					ticks = 0;
				}
			}
			default -> { }
		}
	}

	/** Presses the nth button of the screen the way a click would. */
	private static void press(Screen screen, int index) throws Exception {
		List<Button> buttons = new ArrayList<>();
		for (GuiEventListener child : screen.children()) {
			if (child instanceof Button button) {
				buttons.add(button);
			}
		}
		StringBuilder names = new StringBuilder();
		for (Button button : buttons) {
			names.append('[').append(button.getMessage().getString()).append(']');
		}
		log("screen " + screen.getClass().getName() + " buttons " + names + " press " + index);
		Button button = buttons.get(index);
		for (Field field : Button.class.getDeclaredFields()) {
			if (Button.OnPress.class.isAssignableFrom(field.getType())) {
				field.setAccessible(true);
				((Button.OnPress) field.get(button)).onPress(button);
				return;
			}
		}
		throw new IllegalStateException("no press handler on " + button);
	}

	private static void log(String message) {
		System.out.println("[mako-oracle] " + message);
	}
}
