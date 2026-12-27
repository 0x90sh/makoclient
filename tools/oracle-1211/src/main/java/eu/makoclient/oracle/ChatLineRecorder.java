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
import net.minecraft.util.FormattedCharSequence;

/**
 * What the open chat screen holds for the typed line: the suggestions (computed by the client or
 * answered by the server) and the usage or error lines above the box. The fields are found by
 * their type, not by name.
 */
final class ChatLineRecorder {
	private static final int MAX_LISTED = 40;

	private ChatLineRecorder() {
	}

	static Map<String, Object> take(Object screen) {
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
						if (texts.size() < MAX_LISTED) {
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
