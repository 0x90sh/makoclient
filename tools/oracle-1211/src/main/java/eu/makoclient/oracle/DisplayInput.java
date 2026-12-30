package eu.makoclient.oracle;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.IntSupplier;
import net.minecraft.client.KeyMapping;
import net.minecraft.client.Minecraft;
import org.lwjgl.glfw.GLFW;
import org.lwjgl.glfw.GLFWKeyCallback;
import org.lwjgl.glfw.GLFWMouseButtonCallback;

/** What the display's keyboard and mouse tell the game, and which binds it then counts as held. */
final class DisplayInput {
	private final long window;
	private final GLFWKeyCallback keys;
	private final GLFWMouseButtonCallback buttons;
	private List<Map<String, Object>> events = new ArrayList<>();

	/** Listens in front of the game's own callbacks; `packets` is how many packets of the running tick came so far. */
	DisplayInput(Minecraft mc, IntSupplier packets) {
		window = mc.getWindow().handle();
		keys = GLFW.glfwSetKeyCallback(window, null);
		buttons = GLFW.glfwSetMouseButtonCallback(window, null);
		if (keys == null || buttons == null) {
			throw new IllegalStateException("no key or mouse button callback");
		}
		GLFW.glfwSetKeyCallback(window, (handle, key, scancode, action, mods) -> {
			note("key", key, action, packets.getAsInt());
			keys.invoke(handle, key, scancode, action, mods);
		});
		GLFW.glfwSetMouseButtonCallback(window, (handle, button, action, mods) -> {
			note("button", button, action, packets.getAsInt());
			buttons.invoke(handle, button, action, mods);
		});
	}

	private void note(String kind, int code, int action, int packets) {
		Map<String, Object> event = new LinkedHashMap<>();
		event.put(kind, code);
		event.put("action", action);
		event.put("packets", packets);
		events.add(event);
	}

	/** The state after a tick, with the presses, releases and repeats since the tick before. */
	Map<String, Object> take(Minecraft mc) {
		List<String> held = new ArrayList<>();
		for (KeyMapping key : mc.options.keyMappings) {
			// The debug keys share their letters with the others.
			if (key.isDown() && !key.getName().startsWith("key.debug.")) {
				held.add(key.getName());
			}
		}
		Map<String, Object> state = new LinkedHashMap<>();
		state.put("window_active", mc.isWindowActive());
		state.put("grabbed", mc.mouseHandler.isMouseGrabbed());
		state.put("camera", mc.options.getCameraType().name());
		state.put("held", held);
		state.put("events", events);
		events = new ArrayList<>();
		return state;
	}

	void stop() {
		GLFW.glfwSetKeyCallback(window, keys).free();
		GLFW.glfwSetMouseButtonCallback(window, buttons).free();
	}
}
