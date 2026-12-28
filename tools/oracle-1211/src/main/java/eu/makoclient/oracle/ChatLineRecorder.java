package eu.makoclient.oracle;

import com.mojang.brigadier.suggestion.Suggestion;
import com.mojang.brigadier.suggestion.Suggestions;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.util.FormattedCharSequence;

/**
 * What the open chat screen holds for the typed line: the suggestions (computed by the client or
 * answered by the server) and the usage or error lines above the box. The fields are found by
 * their type, not by name.
 */
final class ChatLineRecorder {
	private ChatLineRecorder() {
	}

	static Map<String, Object> take(Object screen, int most) {
		Map<String, Object> out = new LinkedHashMap<>();
		for (Object part : values(screen)) {
			if (part == null || !part.getClass().getName().startsWith("net.minecraft.client.gui.components.")) {
				continue;
			}
			for (Object value : values(part)) {
				if (value instanceof CompletableFuture<?> future && future.isDone() && !future.isCompletedExceptionally()
						&& future.getNow(null) instanceof Suggestions suggestions) {
					List<String> texts = new ArrayList<>();
					for (Suggestion suggestion : suggestions.getList()) {
						if (texts.size() < most) {
							texts.add(suggestion.getText());
						}
					}
					out.put("start", suggestions.getRange().getStart());
					out.put("end", suggestions.getRange().getEnd());
					out.put("count", suggestions.getList().size());
					out.put("texts", texts);
				}
				if (value instanceof List<?> list && !list.isEmpty() && list.get(0) instanceof FormattedCharSequence) {
					List<String> lines = new ArrayList<>();
					for (Object line : list) {
						StringBuilder text = new StringBuilder();
						((FormattedCharSequence) line).accept((at, style, codePoint) -> {
							text.appendCodePoint(codePoint);
							return true;
						});
						lines.add(text.toString());
					}
					out.put("lines", lines);
				}
			}
		}
		return out;
	}

	/** The names of the registries the arguments draw on, and the values of every block's properties. */
	static Map<String, Object> names() {
		Map<String, Object> out = new LinkedHashMap<>();
		for (String registry : List.of("block", "item", "entity_type", "sound_event", "particle_type", "mob_effect", "attribute",
				"point_of_interest_type", "data_component_type", "custom_stat")) {
			out.put(registry, inOrder(BuiltInRegistries.REGISTRY.getValue(Identifier.withDefaultNamespace(registry))));
		}
		net.minecraft.core.RegistryAccess sent = net.minecraft.client.Minecraft.getInstance().level.registryAccess();
		out.put("damage_type", inOrder(sent.lookupOrThrow(net.minecraft.core.registries.Registries.DAMAGE_TYPE)));
		out.put("enchantment", inOrder(sent.lookupOrThrow(net.minecraft.core.registries.Registries.ENCHANTMENT)));
		out.put("worldgen/biome", inOrder(sent.lookupOrThrow(net.minecraft.core.registries.Registries.BIOME)));
		out.put("dialog", inOrder(sent.lookupOrThrow(net.minecraft.core.registries.Registries.DIALOG)));
		out.put("test_instance", inOrder(sent.lookupOrThrow(net.minecraft.core.registries.Registries.TEST_INSTANCE)));
		Map<String, Object> blocks = new LinkedHashMap<>();
		BuiltInRegistries.BLOCK.forEach(block -> {
			Map<String, Object> properties = new LinkedHashMap<>();
			block.getStateDefinition().getProperties().forEach(property -> properties.put(property.getName(), valueNames(property)));
			if (!properties.isEmpty()) {
				blocks.put(String.valueOf(BuiltInRegistries.BLOCK.getKey(block)), properties);
			}
		});
		out.put("block_properties", blocks);
		return out;
	}

	/** The names in the order of their numbers, which the tags use. */
	private static <T> List<String> inOrder(net.minecraft.core.Registry<T> registry) {
		List<String> names = new ArrayList<>();
		for (T entry : registry) {
			names.add(String.valueOf(registry.getKey(entry)));
		}
		return names;
	}

	private static <T extends Comparable<T>> List<String> valueNames(net.minecraft.world.level.block.state.properties.Property<T> property) {
		return property.getPossibleValues().stream().map(property::getName).toList();
	}

	private static List<Object> values(Object owner) {
		List<Object> out = new ArrayList<>();
		for (Class<?> type = owner.getClass(); type != null && type.getName().startsWith("net.minecraft."); type = type.getSuperclass()) {
			for (Field field : type.getDeclaredFields()) {
				if (Modifier.isStatic(field.getModifiers()) || field.getType().isPrimitive()) {
					continue;
				}
				try {
					field.setAccessible(true);
					out.add(field.get(owner));
				} catch (ReflectiveOperationException e) {
					throw new IllegalStateException("cannot read " + field, e);
				}
			}
		}
		return out;
	}
}
