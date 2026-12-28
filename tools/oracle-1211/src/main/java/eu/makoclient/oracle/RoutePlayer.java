package eu.makoclient.oracle;

import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.Set;
import net.minecraft.client.KeyMapping;
import net.minecraft.client.Minecraft;
import net.minecraft.client.Options;
import net.minecraft.client.player.RemotePlayer;
import net.minecraft.world.entity.Entity;

/** Plays a route of our own bot (tools/anticheat-1211/scenarios) with the real client, one frame before each tick. */
final class RoutePlayer {
	/** Where the bot aims: this far above the feet of the nearest other player. */
	private static final double BODY_HEIGHT = 1.0;
	/** One step of the mouse at the default sensitivity, in degrees. */
	private static final double MOUSE_STEP = 0.15;
	private static final Set<String> HELD = Set.of("forward", "back", "left", "right", "jump", "sneak", "sprint",
			"lhold", "rhold", "aim=player");

	private record Frame(Set<String> held, boolean click, boolean use, Double yaw, Double pitch, double turn,
			Integer slot, String chat) {
	}

	private final List<Frame> frames;
	private int next;

	RoutePlayer(List<String> lines) {
		frames = parse(lines.iterator());
	}

	private static List<Frame> parse(Iterator<String> lines) {
		List<Frame> out = new ArrayList<>();
		while (lines.hasNext()) {
			String line = lines.next().split("#", 2)[0].trim();
			if (line.isEmpty()) {
				continue;
			}
			String[] words = line.split("\\s+");
			switch (words[0]) {
				case "end" -> {
					return out;
				}
				case "repeat" -> {
					List<Frame> block = parse(lines);
					for (int i = Integer.parseInt(words[1]); i > 0; i--) {
						out.addAll(block);
					}
				}
				case "chat" -> out.add(new Frame(Set.of(), false, false, null, null, 0, null, line.substring(5).trim()));
				default -> {
					for (int tick = 0; tick < Integer.parseInt(words[0]); tick++) {
						out.add(frame(words, tick));
					}
				}
			}
		}
		return out;
	}

	private static Frame frame(String[] words, int tick) {
		Set<String> held = new java.util.HashSet<>();
		boolean click = false;
		boolean use = false;
		Double yaw = null;
		Double pitch = null;
		double turn = 0;
		Integer slot = null;
		for (int i = 1; i < words.length; i++) {
			String[] pair = words[i].split("=", 2);
			if (HELD.contains(words[i])) {
				held.add(words[i]);
				continue;
			}
			switch (pair[0]) {
				case "lclick" -> click = pair.length == 1 ? tick == 0 : tick % Integer.parseInt(pair[1]) == 0;
				case "rclick" -> use = pair.length == 1 ? tick == 0 : tick % Integer.parseInt(pair[1]) == 0;
				case "yaw" -> yaw = tick == 0 ? Double.valueOf(pair[1]) : null;
				case "pitch" -> pitch = tick == 0 ? Double.valueOf(pair[1]) : null;
				case "turn" -> turn = Double.parseDouble(pair[1]);
				case "slot" -> slot = tick == 0 ? Integer.valueOf(pair[1]) : null;
				default -> throw new IllegalArgumentException("unknown word in a route: " + words[i]);
			}
		}
		return new Frame(held, click, use, yaw, pitch, turn, slot, null);
	}

	/** Presses what the route wants for the coming tick; false when the route is over. */
	boolean tick(Minecraft mc) throws Exception {
		boolean over = next >= frames.size();
		Frame frame = over ? new Frame(Set.of(), false, false, null, null, 0, null, null) : frames.get(next++);
		Options o = mc.options;
		o.keyUp.setDown(frame.held.contains("forward"));
		o.keyDown.setDown(frame.held.contains("back"));
		o.keyLeft.setDown(frame.held.contains("left"));
		o.keyRight.setDown(frame.held.contains("right"));
		o.keyJump.setDown(frame.held.contains("jump"));
		o.keyShift.setDown(frame.held.contains("sneak"));
		o.keySprint.setDown(frame.held.contains("sprint"));
		o.keyAttack.setDown(frame.held.contains("lhold"));
		o.keyUse.setDown(frame.held.contains("rhold"));
		if (frame.slot != null) {
			mc.player.getInventory().setSelectedSlot(frame.slot);
		}
		if (frame.chat != null) {
			PackSession.say(mc, frame.chat);
		}
		Double yaw = frame.yaw;
		Double pitch = frame.pitch;
		Entity target = frame.held.contains("aim=player") ? nearestPlayer(mc) : null;
		if (target != null) {
			double dx = target.getX() - mc.player.getX();
			double dy = target.getY() + BODY_HEIGHT - mc.player.getY() - mc.player.getEyeHeight();
			double dz = target.getZ() - mc.player.getZ();
			yaw = Math.toDegrees(Math.atan2(-dx, dz));
			pitch = -Math.toDegrees(Math.atan2(dy, Math.hypot(dx, dz)));
		}
		double turn = frame.turn + (yaw == null ? 0 : Math.IEEEremainder(yaw - mc.player.getYRot(), 360.0));
		double tilt = pitch == null ? 0 : pitch - mc.player.getXRot();
		if (turn != 0 || tilt != 0) {
			mc.player.turn(Math.rint(turn / MOUSE_STEP), Math.rint(tilt / MOUSE_STEP));
		}
		if (frame.click) {
			KeyMapping.click(o.keyAttack.getDefaultKey());
		}
		if (frame.use) {
			KeyMapping.click(o.keyUse.getDefaultKey());
		}
		return !over;
	}

	private static Entity nearestPlayer(Minecraft mc) {
		Entity nearest = null;
		double best = Double.MAX_VALUE;
		for (Entity entity : mc.level.entitiesForRendering()) {
			if (entity instanceof RemotePlayer) {
				double distance = Math.hypot(entity.getX() - mc.player.getX(), entity.getZ() - mc.player.getZ());
				if (distance < best) {
					best = distance;
					nearest = entity;
				}
			}
		}
		return nearest;
	}
}
