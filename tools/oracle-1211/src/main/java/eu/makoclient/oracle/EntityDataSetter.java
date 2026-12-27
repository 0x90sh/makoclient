package eu.makoclient.oracle;

import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import net.minecraft.network.syncher.EntityDataAccessor;
import net.minecraft.server.MinecraftServer;
import net.minecraft.world.entity.Entity;

/** Sets a synced data entry of server entities, for states no command reaches (a pouncing fox). */
final class EntityDataSetter {
	private EntityDataSetter() {
	}

	static void apply(MinecraftServer server, Scenario.EntityDataSpec spec) {
		for (Entity entity : server.overworld().getAllEntities()) {
			if (entity.getTags().contains(spec.tag)) {
				EntityDataAccessor<Object> accessor = accessor(entity, spec.index);
				Object now = entity.getEntityData().get(accessor);
				entity.getEntityData().set(accessor, parse(now, spec.value));
			}
		}
	}

	@SuppressWarnings("unchecked")
	private static EntityDataAccessor<Object> accessor(Entity entity, int index) {
		for (Class<?> type = entity.getClass(); type != Object.class; type = type.getSuperclass()) {
			for (Field field : type.getDeclaredFields()) {
				if (!Modifier.isStatic(field.getModifiers()) || field.getType() != EntityDataAccessor.class) {
					continue;
				}
				try {
					field.setAccessible(true);
					EntityDataAccessor<Object> accessor = (EntityDataAccessor<Object>) field.get(null);
					if (accessor.id() == index) {
						return accessor;
					}
				} catch (ReflectiveOperationException e) {
					throw new IllegalStateException("cannot read " + field.getName(), e);
				}
			}
		}
		throw new IllegalStateException(entity + " has no data entry " + index);
	}

	private static Object parse(Object now, String value) {
		if (now instanceof Byte) {
			return Byte.valueOf(value);
		}
		if (now instanceof Integer) {
			return Integer.valueOf(value);
		}
		if (now instanceof Long) {
			return Long.valueOf(value);
		}
		if (now instanceof Float) {
			return Float.valueOf(value);
		}
		if (now instanceof Boolean) {
			return Boolean.valueOf(value);
		}
		if (now instanceof Enum<?> constant) {
			for (Object other : constant.getDeclaringClass().getEnumConstants()) {
				if (((Enum<?>) other).name().equals(value)) {
					return other;
				}
			}
		}
		throw new IllegalStateException("cannot set " + now + " to " + value);
	}
}
