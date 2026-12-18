package eu.makoclient.oracle;

import com.sun.net.httpserver.HttpServer;
import java.io.File;
import java.lang.reflect.Field;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.nio.file.Files;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.List;
import java.util.Optional;
import java.util.UUID;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.components.Button;
import net.minecraft.client.gui.components.events.GuiEventListener;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.common.ClientboundResourcePackPopPacket;
import net.minecraft.network.protocol.common.ClientboundResourcePackPushPacket;
import net.minecraft.server.level.ServerPlayer;

/**
 * Server resource packs for the packs scenarios: the integrated server pushes a pack that this
 * class serves from 127.0.0.1 (the zip next to the scenario files), and presses the consent
 * screen's buttons. The packets the real client sends back are recorded by {@link Capture}.
 */
final class PackPush {
	private static HttpServer http;
	private static byte[] bytes;
	private static String sha1;
	private static volatile int requests;

	private PackPush() {
	}

	private static synchronized String url() throws Exception {
		if (http == null) {
			File zip = new File(System.getProperty("mako.oracle.scenarios"), "mako-test-pack.zip");
			bytes = Files.readAllBytes(zip.toPath());
			StringBuilder hex = new StringBuilder();
			for (byte b : MessageDigest.getInstance("SHA-1").digest(bytes)) {
				hex.append(String.format("%02x", b));
			}
			sha1 = hex.toString();
			http = HttpServer.create(new InetSocketAddress(InetAddress.getLoopbackAddress(), 0), 0);
			http.createContext("/pack.zip", exchange -> {
				requests++;
				log("pack request " + requests);
				exchange.getResponseHeaders().add("Content-Type", "application/zip");
				exchange.sendResponseHeaders(200, bytes.length);
				try (var out = exchange.getResponseBody()) {
					out.write(bytes);
				}
			});
			http.start();
			log("serving " + zip + " (" + bytes.length + " bytes, sha1 " + sha1 + ")");
		}
		return "http://127.0.0.1:" + http.getAddress().getPort() + "/pack.zip";
	}

	static void run(Minecraft mc, Scenario.PackAction action) {
		try {
			switch (action.op) {
				case "push" -> push(mc, action);
				case "pop" -> send(mc, new ClientboundResourcePackPopPacket(Optional.of(id(action))));
				case "pop_all" -> send(mc, new ClientboundResourcePackPopPacket(Optional.empty()));
				case "press" -> press(mc, action.button);
				default -> throw new IllegalStateException("unknown resource_pack op " + action.op);
			}
		} catch (Exception e) {
			throw new IllegalStateException("resource_pack " + action.op + " failed", e);
		}
	}

	private static UUID id(Scenario.PackAction action) {
		return new UUID(0x6d616b6f5061636bL, Long.parseLong(action.id));
	}

	private static void push(Minecraft mc, Scenario.PackAction action) throws Exception {
		String url = action.url != null ? action.url : url();
		url();
		String hash = switch (action.hash) {
			case "good" -> sha1;
			case "bad" -> "0123456789abcdef0123456789abcdef01234567";
			default -> "";
		};
		Optional<Component> prompt = action.prompt == null ? Optional.empty() : Optional.of(Component.literal(action.prompt));
		log("push " + url + " hash " + hash + " forced " + action.forced);
		send(mc, new ClientboundResourcePackPushPacket(id(action), url, hash, action.forced, prompt));
	}

	private static void send(Minecraft mc, net.minecraft.network.protocol.Packet<?> packet) {
		mc.getSingleplayerServer().execute(() -> {
			ServerPlayer player = mc.getSingleplayerServer().getPlayerList().getPlayers().get(0);
			player.connection.send(packet);
		});
	}

	/** Presses the nth button of the open screen the way a click would. */
	private static void press(Minecraft mc, int index) throws Exception {
		Screen screen = mc.screen;
		if (screen == null) {
			log("no screen to press button " + index + " on");
			return;
		}
		List<Button> buttons = new ArrayList<>();
		for (GuiEventListener child : screen.children()) {
			if (child instanceof Button button) {
				buttons.add(button);
			}
		}
		StringBuilder names = new StringBuilder();
		for (Button button : buttons) {
			names.append('[').append(button.getMessage().getString()).append(']');
		}
		log("screen " + screen.getClass().getName() + " buttons " + names);
		Button button = buttons.get(index);
		for (Field field : Button.class.getDeclaredFields()) {
			if (Button.OnPress.class.isAssignableFrom(field.getType())) {
				field.setAccessible(true);
				((Button.OnPress) field.get(button)).onPress(button);
				return;
			}
		}
		throw new IllegalStateException("no press handler on " + button);
	}

	private static void log(String message) {
		System.out.println("[mako-oracle] " + message);
	}
}
