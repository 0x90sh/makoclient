package eu.makoclient.oracle;

import com.mojang.blaze3d.platform.InputConstants;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.client.KeyMapping;
import net.minecraft.client.Minecraft;
import org.lwjgl.glfw.GLFW;

/** What the display's keyboard and mouse report, and what the game makes of it. */
final class DisplayInput {
	private List<Map<String, Object>> frames = new ArrayList<>();
	private Map<String, Object> last = Map.of();

	/** "down": the binds whose key or button is pressed on the display, "held": those the game counts as held. */
	private static Map<String, Object> state(Minecraft mc) {
		long window = GLFW.glfwGetCurrentContext();
		List<String> down = new ArrayList<>();
		List<String> held = new ArrayList<>();
		for (KeyMapping key : mc.options.keyMappings) {
			String bound = key.saveString();
			int code = InputConstants.getKey(bound).getValue();
			if (bound.startsWith("key.mouse") ? GLFW.glfwGetMouseButton(window, code) == GLFW.GLFW_PRESS
					: code > 0 && GLFW.glfwGetKey(window, code) == GLFW.GLFW_PRESS) {
				down.add(key.getName());
			}
			if (key.isDown()) {
				held.add(key.getName());
			}
		}
		Map<String, Object> state = new LinkedHashMap<>();
		state.put("window_active", mc.isWindowActive());
		state.put("grabbed", mc.mouseHandler.isMouseGrabbed());
		state.put("screen", mc.screen == null ? "" : mc.screen.getClass().getSimpleName());
		state.put("escape", GLFW.glfwGetKey(window, GLFW.GLFW_KEY_ESCAPE) == GLFW.GLFW_PRESS);
		state.put("down", down);
		state.put("held", held);
		return state;
	}

	/** Once a frame is over: kept if something changed, with the packets that had arrived in this tick by then. */
	void frame(Minecraft mc, int packets) {
		Map<String, Object> state = state(mc);
		if (state.equals(last)) {
			return;
		}
		last = state;
		Map<String, Object> frame = new LinkedHashMap<>(state);
		frame.put("packets", packets);
		frames.add(frame);
	}

	/** The state after a tick and in "frames" what changed between it and the tick before. */
	Map<String, Object> take(Minecraft mc) {
		Map<String, Object> state = state(mc);
		last = state;
		Map<String, Object> taken = new LinkedHashMap<>(state);
		taken.put("frames", frames);
		frames = new ArrayList<>();
		return taken;
	}
}
