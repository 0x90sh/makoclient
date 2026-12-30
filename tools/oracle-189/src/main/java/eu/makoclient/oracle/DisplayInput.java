package eu.makoclient.oracle;

import java.io.IOException;
import java.lang.reflect.Field;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import net.minecraft.client.MinecraftClient;
import net.minecraft.client.option.GameOptions;
import net.minecraft.client.option.KeyBinding;
import org.lwjgl.input.Keyboard;
import org.lwjgl.input.Mouse;
import org.lwjgl.opengl.Display;

/** Keys and buttons of the display itself, pressed with xdotool: the game reads them as from a real keyboard. */
final class DisplayInput {
	private static final Set<String> HELD = new LinkedHashSet<>();

	private static final boolean WINDOWS = System.getProperty("os.name").startsWith("Windows");
	private static Process helper;
	private static java.io.BufferedReader answers;

	private DisplayInput() {
	}

	/** Without a window manager nobody gives the window the keyboard. */
	static void focus() {
		if (WINDOWS) {
			tell("focus");
			return;
		}
		run("search", "--name", "Minecraft", "windowfocus", "mousemove", "--window", "%1", "400", "200");
	}

	static void change(Scenario.Display change) {
		for (String name : change.down) {
			press(name, true);
		}
		for (String name : change.up) {
			press(name, false);
		}
	}

	static void releaseAll() {
		for (String name : new ArrayList<>(HELD)) {
			press(name, false);
		}
	}

	private static void press(String name, boolean down) {
		if (down) {
			HELD.add(name);
		} else {
			HELD.remove(name);
		}
		if (WINDOWS) {
			tell((down ? "down " : "up ") + name);
		} else if (name.startsWith("button")) {
			run(down ? "mousedown" : "mouseup", name.substring("button".length()));
		} else {
			run(down ? "keydown" : "keyup", name);
		}
	}

	private static void tell(String line) {
		try {
			if (helper == null) {
				helper = new ProcessBuilder("powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
						System.getProperty("mako.oracle.keys")).redirectError(ProcessBuilder.Redirect.INHERIT).start();
				answers = new java.io.BufferedReader(new java.io.InputStreamReader(helper.getInputStream()));
			}
			helper.getOutputStream().write((line + "\n").getBytes(java.nio.charset.StandardCharsets.US_ASCII));
			helper.getOutputStream().flush();
			String answer = answers.readLine();
			System.out.println("[mako-oracle] keys " + answer);
			if (answer == null || !answer.startsWith("ok")) {
				throw new IllegalStateException("no answer to " + line);
			}
		} catch (IOException e) {
			throw new IllegalStateException("cannot press keys", e);
		}
	}

	private static void run(String... arguments) {
		List<String> command = new ArrayList<>();
		command.add("xdotool");
		command.addAll(Arrays.asList(arguments));
		try {
			int exit = new ProcessBuilder(command).inheritIO().start().waitFor();
			if (exit != 0) {
				throw new IllegalStateException(command + " ended with " + exit);
			}
		} catch (IOException e) {
			throw new IllegalStateException("cannot run xdotool", e);
		} catch (InterruptedException e) {
			Thread.currentThread().interrupt();
			throw new IllegalStateException("interrupted while pressing keys", e);
		}
	}

	/** "down": what the keyboard and mouse report, "held": the binds the game counts as held after this tick. */
	static Map<String, Object> state(MinecraftClient mc) {
		List<String> down = new ArrayList<>();
		List<String> held = new ArrayList<>();
		try {
			for (Field field : GameOptions.class.getFields()) {
				if (field.getType() != KeyBinding.class) {
					continue;
				}
				KeyBinding key = (KeyBinding) field.get(mc.options);
				int code = key.getCode();
				if (code < 0 ? Mouse.isButtonDown(code + 100) : code != 0 && Keyboard.isKeyDown(code)) {
					down.add(field.getName());
				}
				if (key.isPressed()) {
					held.add(field.getName());
				}
			}
		} catch (IllegalAccessException e) {
			throw new IllegalStateException(e);
		}
		Map<String, Object> state = new LinkedHashMap<>();
		state.put("window_active", Display.isActive());
		state.put("focused", mc.focused);
		state.put("down", down);
		state.put("held", held);
		return state;
	}
}
