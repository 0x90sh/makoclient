package eu.makoclient.oracle;

import java.lang.reflect.Field;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.client.KeyMapping;
import net.minecraft.client.Minecraft;
import net.minecraft.client.Options;
import org.lwjgl.glfw.GLFW;

/** What the display's keyboard and mouse report, and what the game makes of it. */
final class DisplayInput {
	private DisplayInput() {
	}

	/** "down": what the keyboard and mouse report, "held": the binds the game counts as held after this tick. */
	static Map<String, Object> state(Minecraft mc) {
		long window = GLFW.glfwGetCurrentContext();
		List<String> down = new ArrayList<>();
		List<String> held = new ArrayList<>();
		try {
			for (Field field : Options.class.getFields()) {
				if (field.getType() != KeyMapping.class) {
					continue;
				}
				KeyMapping key = (KeyMapping) field.get(mc.options);
				int code = key.getDefaultKey().getValue();
				boolean mouse = key.getDefaultKey().getName().startsWith("key.mouse");
				if (mouse ? GLFW.glfwGetMouseButton(window, code) == GLFW.GLFW_PRESS
						: code > 0 && GLFW.glfwGetKey(window, code) == GLFW.GLFW_PRESS) {
					down.add(field.getName());
				}
				if (key.isDown()) {
					held.add(field.getName());
				}
			}
		} catch (IllegalAccessException e) {
			throw new IllegalStateException(e);
		}
		Map<String, Object> state = new LinkedHashMap<>();
		state.put("window_active", mc.isWindowActive());
		state.put("grabbed", mc.mouseHandler.isMouseGrabbed());
		state.put("screen", mc.screen == null ? "" : mc.screen.getClass().getSimpleName());
		state.put("down", down);
		state.put("held", held);
		return state;
	}
}
