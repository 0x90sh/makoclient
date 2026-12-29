package eu.makoclient.oracle;

import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.Map;
import java.util.TreeMap;
import net.minecraft.client.Minecraft;

/** What the client's world border answers after a tick: every getter without a parameter, and those of a partial tick. */
final class BorderRecorder {
	private BorderRecorder() {
	}

	static Map<String, Object> state(Minecraft mc) {
		Object border = mc.level.getWorldBorder();
		Map<String, Object> out = new TreeMap<>();
		for (Method method : border.getClass().getMethods()) {
			if (Modifier.isStatic(method.getModifiers()) || method.getDeclaringClass() == Object.class) {
				continue;
			}
			Class<?>[] parameters = method.getParameterTypes();
			Class<?> kind = method.getReturnType();
			if (kind != double.class && kind != int.class && kind != long.class && !kind.isEnum()) {
				continue;
			}
			try {
				if (parameters.length == 0) {
					out.put(method.getName(), value(method.invoke(border)));
				} else if (parameters.length == 1 && parameters[0] == float.class) {
					for (float partial : new float[] {0.0F, 0.25F, 1.0F}) {
						out.put(method.getName() + "@" + partial, value(method.invoke(border, partial)));
					}
				}
			} catch (ReflectiveOperationException e) {
				out.put(method.getName(), "failed: " + e);
			}
		}
		return out;
	}

	private static Object value(Object value) {
		return value instanceof Double d ? Long.toHexString(Double.doubleToRawLongBits(d)) : String.valueOf(value);
	}
}
