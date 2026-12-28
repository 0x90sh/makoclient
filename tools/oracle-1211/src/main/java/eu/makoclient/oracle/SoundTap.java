package eu.makoclient.oracle;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * The sounds the client starts while a probe makes one call. The names go into a code per click;
 * volumes, pitches, sources and places are kept per event over the whole probe, because most pitches
 * are random.
 */
final class SoundTap {
	private static final int MAX_PLACES = 8;

	private static final class Range {
		int count;
		final Set<String> sources = new LinkedHashSet<>();
		final Set<String> places = new LinkedHashSet<>();
		float lowVolume = Float.MAX_VALUE;
		float highVolume = -Float.MAX_VALUE;
		float lowPitch = Float.MAX_VALUE;
		float highPitch = -Float.MAX_VALUE;
	}

	private static final Map<String, Range> RANGES = new LinkedHashMap<>();
	private static final List<String> HEARD = new ArrayList<>();
	private static boolean open;
	private static double[] origin = new double[3];

	private SoundTap() {
	}

	/** Starts listening; places are written relative to `at`. */
	static void open(double x, double y, double z) {
		RANGES.clear();
		HEARD.clear();
		origin = new double[] {x, y, z};
		open = true;
	}

	static void heard(String id, String source, float volume, float pitch, double x, double y, double z) {
		if (!open) {
			return;
		}
		String name = id.startsWith("minecraft:") ? id.substring(10) : id;
		HEARD.add(name);
		Range r = RANGES.computeIfAbsent(name, k -> new Range());
		r.count++;
		r.sources.add(source);
		if (r.places.size() < MAX_PLACES) {
			r.places.add(String.format(java.util.Locale.ROOT, "%.3f %.3f %.3f", x - origin[0], y - origin[1], z - origin[2]));
		}
		r.lowVolume = Math.min(r.lowVolume, volume);
		r.highVolume = Math.max(r.highVolume, volume);
		r.lowPitch = Math.min(r.lowPitch, pitch);
		r.highPitch = Math.max(r.highPitch, pitch);
	}

	/** The events since the last call, joined by "+"; `ordinary` (a placed block's own sound) becomes "*". */
	static String take(String ordinary) {
		if (HEARD.isEmpty()) {
			return "";
		}
		StringBuilder code = new StringBuilder();
		for (String name : HEARD) {
			if (code.length() > 0) {
				code.append('+');
			}
			code.append(name.equals(ordinary) ? "*" : name);
		}
		HEARD.clear();
		return code.toString();
	}

	static Map<String, Object> close() {
		open = false;
		Map<String, Object> out = new LinkedHashMap<>();
		RANGES.forEach((name, r) -> {
			Map<String, Object> s = new LinkedHashMap<>();
			s.put("count", r.count);
			s.put("sources", new ArrayList<>(r.sources));
			s.put("places", new ArrayList<>(r.places));
			s.put("volume", new float[] {r.lowVolume, r.highVolume});
			s.put("pitch", new float[] {r.lowPitch, r.highPitch});
			out.put(name, s);
		});
		return out;
	}
}
