package eu.makoclient.oracle;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.client.Minecraft;
import net.minecraft.client.OptionInstance;
import org.lwjgl.glfw.GLFW;
import org.lwjgl.glfw.GLFWCursorPosCallback;
import org.lwjgl.glfw.GLFWMouseButtonCallback;

/**
 * Feeds mouse reports between two frames, through the real cursor callback, and writes down where the
 * player looks after every frame, bit for bit.
 */
final class LookRecorder {
	/** The `look` block of a scenario. */
	static final class Look {
		/** The Sensitivity option, 0 to 1. */
		double sensitivity = 0.5;
		boolean invert_x;
		boolean invert_y;
		/** The smooth camera is on. */
		boolean smooth;
		/** The scenario tick from which on frames are fed. */
		int from = 4;
		List<Frame> frames = new ArrayList<>();
	}

	/** What happens before one frame, in this order. */
	static final class Frame {
		/** Reports of the mouse: [dx, dy] in window pixels. */
		double[][] events = new double[0][];
		/** A key pressed after them, as a GLFW key code. */
		Integer key;
		/** A mouse button pressed and let go after them, as a GLFW button code. */
		Integer button;
		/** A mouse button that goes down after them and stays down. The steps hold no button then. */
		Integer down;
		/** A mouse button let go of after them. */
		Integer up;
		/** More reports after the key or the button. */
		double[][] after = new double[0][];
		/** Makes this frame slow. */
		int stall_ms;
		/** Waits for the frame right after a tick before it feeds this one. */
		boolean after_tick;
	}

	private final Look look;
	/** The mouse, and not the steps, holds the attack and use keys. */
	final boolean holdsButtons;
	private int next;
	private int lastTick = -1;
	private double x = 400.0;
	private double y = 300.0;
	private boolean held = true;
	private List<Map<String, Object>> frames = new ArrayList<>();

	LookRecorder(Minecraft mc, Look look) {
		this.look = look;
		holdsButtons = look.frames.stream().anyMatch(frame -> frame.down != null);
		option(mc, "sensitivity", look.sensitivity, "wheel");
		option(mc, "invertmousex", look.invert_x, null);
		option(mc, "invertmousey", look.invert_y, null);
		mc.options.smoothCamera = look.smooth;
	}

	void start(Minecraft mc) {
		if (!mc.mouseHandler.isMouseGrabbed()) {
			mc.mouseHandler.grabMouse();
		}
		report(mc, new double[][] {{0.0, 0.0}});
	}

	/** `packets` is how many packets of the running tick came before this frame. */
	void frame(Minecraft mc, int tick, int packets) {
		if (mc.mouseHandler.isMouseGrabbed() != held) {
			// The game puts the real pointer into the middle of the window then.
			held = !held;
			x = mc.getWindow().getScreenWidth() / 2.0;
			y = mc.getWindow().getScreenHeight() / 2.0;
		}
		boolean ticked = tick != lastTick;
		lastTick = tick;
		if (tick < look.from) {
			return;
		}
		Map<String, Object> seen = new LinkedHashMap<>();
		seen.put("tick", tick);
		seen.put("packets", packets);
		seen.put("nanos", System.nanoTime());
		seen.put("yaw", bits(mc.player.getYRot()));
		seen.put("pitch", bits(mc.player.getXRot()));
		seen.put("grabbed", mc.mouseHandler.isMouseGrabbed());
		seen.put("active", mc.isWindowActive());
		seen.put("screen", mc.screen == null ? "" : mc.screen.getClass().getSimpleName());
		if (next < look.frames.size() && (ticked || !look.frames.get(next).after_tick)) {
			Frame fed = look.frames.get(next);
			seen.put("fed", next);
			next++;
			report(mc, fed.events);
			if (fed.key != null) {
				Oracle.pressKey(mc, fed.key);
			}
			if (fed.button != null) {
				buttons(mc, fed.button, GLFW.GLFW_PRESS, GLFW.GLFW_RELEASE);
			}
			if (fed.down != null) {
				buttons(mc, fed.down, GLFW.GLFW_PRESS);
			}
			if (fed.up != null) {
				buttons(mc, fed.up, GLFW.GLFW_RELEASE);
			}
			report(mc, fed.after);
			if (fed.stall_ms > 0) {
				try {
					Thread.sleep(fed.stall_ms);
				} catch (InterruptedException e) {
					throw new IllegalStateException(e);
				}
			}
		}
		frames.add(seen);
	}

	List<Map<String, Object>> take() {
		List<Map<String, Object>> taken = frames;
		frames = new ArrayList<>();
		return taken;
	}

	/** Puts the options back. */
	void stop(Minecraft mc) {
		// A key that toggles stays down until the next press.
		if (holdsButtons && mc.options.keyAttack.isDown()) {
			buttons(mc, GLFW.GLFW_MOUSE_BUTTON_LEFT, GLFW.GLFW_PRESS, GLFW.GLFW_RELEASE);
		}
		if (holdsButtons && mc.options.keyUse.isDown()) {
			buttons(mc, GLFW.GLFW_MOUSE_BUTTON_RIGHT, GLFW.GLFW_PRESS, GLFW.GLFW_RELEASE);
		}
		option(mc, "sensitivity", 0.5, "wheel");
		option(mc, "invertmousex", false, null);
		option(mc, "invertmousey", false, null);
		mc.options.smoothCamera = false;
	}

	private void report(Minecraft mc, double[][] events) {
		if (events.length == 0) {
			return;
		}
		long handle = mc.getWindow().handle();
		GLFWCursorPosCallback callback = GLFW.glfwSetCursorPosCallback(handle, null);
		if (callback == null) {
			throw new IllegalStateException("no cursor callback");
		}
		for (double[] event : events) {
			x += event[0];
			y += event[1];
			callback.invoke(handle, x, y);
		}
		GLFW.glfwSetCursorPosCallback(handle, callback);
	}

	private static void buttons(Minecraft mc, int button, int... actions) {
		long handle = mc.getWindow().handle();
		GLFWMouseButtonCallback callback = GLFW.glfwSetMouseButtonCallback(handle, null);
		if (callback == null) {
			throw new IllegalStateException("no mouse button callback");
		}
		for (int action : actions) {
			callback.invoke(handle, button, action, 0);
		}
		GLFW.glfwSetMouseButtonCallback(handle, callback);
	}

	private static String bits(float value) {
		return Integer.toHexString(Float.floatToRawIntBits(value));
	}

	/** Sets the option whose accessor is called `name`, ignoring case. */
	@SuppressWarnings("unchecked")
	private static void option(Minecraft mc, String name, Object value, String not) {
		StringBuilder known = new StringBuilder();
		for (Method method : mc.options.getClass().getMethods()) {
			if (method.getParameterCount() != 0 || method.getReturnType() != OptionInstance.class) {
				continue;
			}
			String called = method.getName().toLowerCase(java.util.Locale.ROOT);
			known.append(' ').append(method.getName());
			if (called.contains(name) && (not == null || !called.contains(not))) {
				try {
					((OptionInstance<Object>) method.invoke(mc.options)).set(value);
					return;
				} catch (IllegalAccessException | InvocationTargetException e) {
					throw new IllegalStateException("cannot set " + method.getName(), e);
				}
			}
		}
		throw new IllegalStateException("no option " + name + " among" + known);
	}
}
