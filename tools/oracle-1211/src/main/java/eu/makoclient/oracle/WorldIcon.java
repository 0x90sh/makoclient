package eu.makoclient.oracle;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.client.Minecraft;

/** When the game writes the picture that the world list shows of a world, and what is in it. */
final class WorldIcon {
	private static final List<Map<String, Object>> CHANGES = new ArrayList<>();
	private static long worldSince;
	private static int ticks;
	private static long written = -1;

	private WorldIcon() {
	}

	static Path file(Minecraft mc, String world) {
		return mc.gameDirectory.toPath().resolve("saves").resolve(world).resolve("icon.png");
	}

	/** Counts from the first tick with a world, long before the first scenario starts. */
	static void tick(Minecraft mc, String world, File outDir, String scenario, int scenarioTick) {
		if (mc.level == null) {
			return;
		}
		if (worldSince == 0) {
			worldSince = System.currentTimeMillis();
		}
		ticks++;
		Path icon = file(mc, world);
		try {
			long now = Files.exists(icon) ? Files.getLastModifiedTime(icon).toMillis() : 0;
			if (now == written) {
				return;
			}
			written = now;
			Map<String, Object> change = new LinkedHashMap<>();
			change.put("scenario", scenario);
			change.put("scenario_tick", scenarioTick);
			change.put("ticks", ticks);
			change.put("millis", System.currentTimeMillis() - worldSince);
			change.put("exists", now != 0);
			if (now != 0) {
				change.put("written_millis", now - worldSince);
				change.put("bytes", Files.size(icon));
				String name = "world-icon-" + CHANGES.size() + ".png";
				Path shots = outDir.toPath().resolve("screenshots");
				Files.createDirectories(shots);
				Files.copy(icon, shots.resolve(name), StandardCopyOption.REPLACE_EXISTING);
				change.put("copy", name);
			}
			CHANGES.add(change);
		} catch (IOException e) {
			throw new IllegalStateException("cannot read " + icon, e);
		}
	}

	static List<Map<String, Object>> changes() {
		return CHANGES;
	}

	/** Puts a picture of its own in the place of the world's, 64 x 64 and all green. */
	static void put(Minecraft mc, String world) {
		java.awt.image.BufferedImage image =
				new java.awt.image.BufferedImage(64, 64, java.awt.image.BufferedImage.TYPE_INT_ARGB);
		for (int at = 0; at < 64 * 64; at++) {
			image.setRGB(at % 64, at / 64, 0xff00ff00);
		}
		try {
			javax.imageio.ImageIO.write(image, "png", file(mc, world).toFile());
		} catch (IOException e) {
			throw new IllegalStateException("cannot write the world's icon", e);
		}
	}

	static void delete(Minecraft mc, String world) {
		try {
			Files.deleteIfExists(file(mc, world));
		} catch (IOException e) {
			throw new IllegalStateException("cannot delete the world's icon", e);
		}
	}
}
