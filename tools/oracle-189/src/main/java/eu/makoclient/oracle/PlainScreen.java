package eu.makoclient.oracle;

import io.netty.buffer.ByteBuf;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import eu.makoclient.oracle.mixin.ScreenAccessor;
import net.minecraft.client.gui.screen.Screen;
import net.minecraft.client.gui.widget.ButtonWidget;
import net.minecraft.client.gui.widget.TextFieldWidget;
import net.minecraft.network.Packet;

/** Presses keys and buttons of a screen without slots and writes down what stands where on it. */
final class PlainScreen {
	/** What a server tells about a command block and answers to its screen. */
	private static final Set<String> READ = new HashSet<>(Arrays.asList("BlockEntityUpdateS2CPacket",
			"EntitySpawnS2CPacket", "EntityTrackerUpdateS2CPacket", "ChatMessageS2CPacket",
			"CommandSuggestionsS2CPacket", "EntityStatusS2CPacket"));

	private PlainScreen() {
	}

	static boolean reads(Packet<?> packet) {
		return READ.contains(packet.getClass().getSimpleName());
	}

	static void press(Screen screen, Scenario.Press press) {
		if (press.button != null) {
			ButtonWidget button = ((ScreenAccessor) screen).makoButtons().get(press.button);
			click(screen, button.x + 5, button.y + 5);
		}
		if (press.at != null) {
			click(screen, press.at[0], press.at[1]);
		}
		if (press.type != null) {
			for (char c : press.type.toCharArray()) {
				call(screen, "keyPressed", new Class<?>[] {char.class, int.class}, c, 0);
			}
		}
		if (press.key != null) {
			char c = press.ch == null || press.ch.isEmpty() ? '\0' : press.ch.charAt(0);
			call(screen, "keyPressed", new Class<?>[] {char.class, int.class}, c, press.key);
		}
	}

	private static void click(Screen screen, int x, int y) {
		Class<?>[] types = {int.class, int.class, int.class};
		call(screen, "mouseClicked", types, x, y, 0);
		call(screen, "mouseReleased", types, x, y, 0);
	}

	private static void call(Screen screen, String name, Class<?>[] types, Object... args) {
		try {
			Method method = Screen.class.getDeclaredMethod(name, types);
			method.setAccessible(true);
			method.invoke(screen, args);
		} catch (ReflectiveOperationException e) {
			throw new IllegalStateException(e);
		}
	}

	static Map<String, Object> state(Screen screen) {
		Map<String, Object> out = new LinkedHashMap<>();
		out.put("screen", screen.getClass().getSimpleName());
		out.put("width", screen.width);
		out.put("height", screen.height);
		List<Map<String, Object>> buttons = new ArrayList<>();
		for (ButtonWidget button : ((ScreenAccessor) screen).makoButtons()) {
			buttons.add(plainFields(button, ButtonWidget.class));
		}
		out.put("buttons", buttons);
		Map<String, Object> fields = new LinkedHashMap<>();
		for (Field field : screen.getClass().getDeclaredFields()) {
			if (field.getType() == TextFieldWidget.class) {
				fields.put(field.getName(), plainFields(read(field, screen), TextFieldWidget.class));
			}
		}
		out.put("fields", fields);
		return out;
	}

	private static Map<String, Object> plainFields(Object from, Class<?> type) {
		Map<String, Object> out = new LinkedHashMap<>();
		for (Field field : type.getDeclaredFields()) {
			Class<?> kind = field.getType();
			if (!Modifier.isStatic(field.getModifiers())
					&& (kind == int.class || kind == boolean.class || kind == String.class)) {
				out.put(field.getName(), read(field, from));
			}
		}
		return out;
	}

	/** The buffers a packet carries. Writing the packet down reads them empty, so they are wound back. */
	static List<ByteBuf> buffers(Packet<?> packet) {
		List<ByteBuf> out = new ArrayList<>();
		for (Field field : packet.getClass().getDeclaredFields()) {
			if (ByteBuf.class.isAssignableFrom(field.getType())) {
				out.add((ByteBuf) read(field, packet));
			}
		}
		return out;
	}

	private static Object read(Field field, Object from) {
		try {
			field.setAccessible(true);
			return field.get(from);
		} catch (IllegalAccessException e) {
			throw new IllegalStateException(e);
		}
	}
}
