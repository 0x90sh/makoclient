package eu.makoclient.oracle;

import java.io.IOException;
import java.lang.reflect.Field;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.client.KeyMapping;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.components.AbstractWidget;
import net.minecraft.client.gui.components.Button;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.gui.screens.TitleScreen;
import net.minecraft.client.gui.screens.multiplayer.JoinMultiplayerScreen;
import net.minecraft.client.multiplayer.ServerData;
import net.minecraft.client.multiplayer.ServerList;
import net.minecraft.network.chat.Component;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.phys.Vec3;

/** What {@link PackSession} needs for the network scenarios (`tools/net-fixture-server.py`). */
final class NetSession {
	private static final List<Map<String, Object>> TRACK = new ArrayList<>();
	private static ServerData lastServer;
	private static Screen answered;
	private static int screenAge;
	private static int nextAnswer;

	private NetSession() {
	}

	static ServerData server(Map<String, Object> scenario, String address) {
		answered = null;
		nextAnswer = 0;
		TRACK.clear();
		if (lastServer == null || !Boolean.TRUE.equals(scenario.get("same_server"))) {
			lastServer = new ServerData("pack", address, ServerData.Type.OTHER);
		}
		return lastServer;
	}

	/** The scenario's "answers" in order: {"screen": part of the class name, "press": button text or number (none only looks), "after": ticks}. */
	@SuppressWarnings("unchecked")
	static void answer(Minecraft mc, Map<String, Object> scenario) throws Exception {
		List<Map<String, Object>> answers = (List<Map<String, Object>>) scenario.getOrDefault("answers", List.of());
		Screen screen = mc.screen;
		if (screen == null || nextAnswer >= answers.size()) {
			return;
		}
		Map<String, Object> answer = answers.get(nextAnswer);
		if (!screen.getClass().getSimpleName().contains((String) answer.get("screen"))) {
			return;
		}
		if (screen != answered) {
			answered = screen;
			screenAge = 0;
			PackSession.probe(mc, "answer-" + nextAnswer);
		}
		screenAge++;
		int after = ((Number) answer.getOrDefault("after", 20)).intValue();
		if (screenAge == after - 5 && answer.get("shot") != null) {
			PackSession.takeShot(mc, (String) answer.get("shot"));
		}
		if (screenAge < after) {
			return;
		}
		nextAnswer++;
		answered = null;
		if (answer.get("press") instanceof String text) {
			PackSession.pressText(screen, text);
			return;
		}
		if (answer.get("press") instanceof Number number) {
			List<Button> buttons = new ArrayList<>();
			for (AbstractWidget widget : PackSession.widgets(screen)) {
				if (widget instanceof Button button) {
					buttons.add(button);
				}
			}
			PackSession.pressText(screen, buttons.get(number.intValue()).getMessage().getString());
		}
	}

	/**
	 * The scenario's "input": a list of {"tick", "keys", "turn", "slot"}. W S A D J N (sneak) R (sprint) L (attack) and
	 * U (use) are held until the next entry; C, V, M and F are one click of attack, use, pick
	 * block and swap hands; "slot" presses a number key.
	 */
	@SuppressWarnings("unchecked")
	static void input(Minecraft mc, Map<String, Object> scenario, int levelTicks) {
		List<Map<String, Object>> list = (List<Map<String, Object>>) scenario.get("input");
		if (list == null || mc.player == null) {
			return;
		}
		if (levelTicks <= 1) {
			hold(mc, "");
		}
		for (Map<String, Object> entry : list) {
			if (((Number) entry.get("tick")).intValue() != levelTicks) {
				continue;
			}
			String keys = (String) entry.getOrDefault("keys", "");
			hold(mc, keys);
			for (int i = 0; i < keys.length(); i++) {
				if (keys.charAt(i) == 'C') {
					KeyMapping.click(mc.options.keyAttack.getDefaultKey());
				} else if (keys.charAt(i) == 'V') {
					KeyMapping.click(mc.options.keyUse.getDefaultKey());
				} else if (keys.charAt(i) == 'F') {
					KeyMapping.click(mc.options.keySwapOffhand.getDefaultKey());
				} else if (keys.charAt(i) == 'M') {
					KeyMapping.click(mc.options.keyPickItem.getDefaultKey());
				}
			}
			if (entry.get("turn") instanceof List<?> turn) {
				mc.player.turn(((Number) turn.get(0)).doubleValue() / 0.15, ((Number) turn.get(1)).doubleValue() / 0.15);
			}
			if (entry.get("slot") instanceof Number slot) {
				KeyMapping.click(mc.options.keyHotbarSlots[slot.intValue() - 1].getDefaultKey());
			}
		}
	}

	private static void hold(Minecraft mc, String keys) {
		mc.options.keyUp.setDown(keys.indexOf('W') >= 0);
		mc.options.keyDown.setDown(keys.indexOf('S') >= 0);
		mc.options.keyLeft.setDown(keys.indexOf('A') >= 0);
		mc.options.keyRight.setDown(keys.indexOf('D') >= 0);
		mc.options.keyJump.setDown(keys.indexOf('J') >= 0);
		mc.options.keyShift.setDown(keys.indexOf('N') >= 0);
		mc.options.keySprint.setDown(keys.indexOf('R') >= 0);
		mc.options.keyAttack.setDown(keys.indexOf('L') >= 0);
		mc.options.keyUse.setDown(keys.indexOf('U') >= 0);
	}

	static void track(Minecraft mc, Map<String, Object> scenario, int levelTicks) {
		if (!Boolean.TRUE.equals(scenario.get("track")) || mc.player == null) {
			return;
		}
		Map<String, Object> entry = new LinkedHashMap<>();
		Vec3 motion = mc.player.getDeltaMovement();
		entry.put("tick", levelTicks);
		entry.put("x", bits(mc.player.getX()));
		entry.put("y", bits(mc.player.getY()));
		entry.put("z", bits(mc.player.getZ()));
		entry.put("vx", bits(motion.x));
		entry.put("vy", bits(motion.y));
		entry.put("vz", bits(motion.z));
		entry.put("yaw", mc.player.getYRot());
		entry.put("pitch", mc.player.getXRot());
		entry.put("on_ground", mc.player.onGround());
		entry.put("flying", mc.player.getAbilities().flying);
		entry.put("camera", mc.getCameraEntity() == null ? null : mc.getCameraEntity().getId());
		if (mc.getCameraEntity() != null && mc.getCameraEntity() != mc.player) {
			Entity watched = mc.getCameraEntity();
			entry.put("watched", List.of(bits(watched.getX()), bits(watched.getY()), bits(watched.getZ()),
					bits(watched.xo), bits(watched.yo), bits(watched.zo)));
		}
		Entity vehicle = mc.player.getVehicle();
		entry.put("vehicle", vehicle == null ? null : vehicle.getId());
		if (vehicle != null) {
			entry.put("vehicle_place", List.of(bits(vehicle.getX()), bits(vehicle.getY()), bits(vehicle.getZ()),
					vehicle.getYRot()));
		}
		entry.put("screen", mc.screen == null ? null : mc.screen.getClass().getSimpleName());
		TRACK.add(entry);
	}

	private static String bits(double value) {
		return String.format("%016x", Double.doubleToRawLongBits(value));
	}

	static void finish(Map<String, Object> scenario) throws IOException {
		if (TRACK.isEmpty()) {
			return;
		}
		Map<String, Object> entry = new LinkedHashMap<>();
		entry.put("scenario", scenario.get("name"));
		entry.put("label", "track");
		entry.put("ticks", new ArrayList<>(TRACK));
		TRACK.clear();
		PackSession.record(entry);
	}

	/** Opens the server list with the fixture as its only server. */
	static void openList(Minecraft mc, String address) {
		ServerList servers = new ServerList(mc);
		servers.load();
		while (servers.size() > 0) {
			servers.remove(servers.get(0));
		}
		servers.add(new ServerData("fixture", address, ServerData.Type.OTHER), false);
		servers.save();
		mc.setScreen(new JoinMultiplayerScreen(new TitleScreen()));
	}

	/** What the list shows for the fixture. */
	static void probeList(Minecraft mc, Map<String, Object> scenario) throws Exception {
		Map<String, Object> entry = new LinkedHashMap<>();
		entry.put("scenario", scenario.get("name"));
		entry.put("label", "list");
		for (Field field : JoinMultiplayerScreen.class.getDeclaredFields()) {
			if (field.getType() == ServerList.class) {
				field.setAccessible(true);
				ServerData data = ((ServerList) field.get(mc.screen)).get(0);
				entry.put("motd", text(data.motd));
				entry.put("status", text(data.status));
				entry.put("version", text(data.version));
				entry.put("protocol", data.protocol);
				entry.put("answered", data.ping >= 0);
				entry.put("players", data.players == null ? null : data.players.online() + "/" + data.players.max());
				entry.put("state", data.state().name());
			}
		}
		PackSession.record(entry);
	}

	private static String text(Component component) {
		return component == null ? null : component.getString();
	}
}
