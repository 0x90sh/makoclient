package eu.makoclient.oracle;

import com.mojang.authlib.GameProfile;
import io.netty.channel.Channel;
import io.netty.channel.embedded.EmbeddedChannel;
import java.lang.reflect.Field;
import java.nio.charset.StandardCharsets;
import java.util.UUID;
import net.minecraft.network.Connection;
import net.minecraft.network.PacketListener;
import net.minecraft.network.ProtocolInfo;
import net.minecraft.network.protocol.PacketFlow;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ClientInformation;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.server.network.CommonListenerCookie;

/**
 * A second connected player on the integrated server: a server-side player whose connection is an
 * embedded channel nobody reads. The real client sees an ordinary player entity (Player Info Update,
 * Add Entity, entity data, Animate, Damage Event), which is all the entity state recording needs.
 */
final class FakePlayer {
	private FakePlayer() {
	}

	private static final class QuietConnection extends Connection {
		QuietConnection() {
			super(PacketFlow.SERVERBOUND);
		}

		@Override
		public <T extends PacketListener> void setupInboundProtocol(ProtocolInfo<T> info, T listener) {
		}

		@Override
		public void setReadOnly() {
		}

		@Override
		public void handleDisconnection() {
		}
	}

	static void spawn(MinecraftServer server, String name, String tag) throws Exception {
		ServerLevel level = server.overworld();
		GameProfile profile = new GameProfile(
				UUID.nameUUIDFromBytes(("OfflinePlayer:" + name).getBytes(StandardCharsets.UTF_8)), name);
		ServerPlayer player = new ServerPlayer(server, level, profile, ClientInformation.createDefault());
		Connection connection = new QuietConnection();
		for (Field f : Connection.class.getDeclaredFields()) {
			if (Channel.class.isAssignableFrom(f.getType())) {
				f.setAccessible(true);
				f.set(connection, new EmbeddedChannel());
			}
		}
		server.getPlayerList().placeNewPlayer(connection, player,
				new CommonListenerCookie(profile, 0, player.clientInformation(), false));
		if (tag != null) {
			player.addTag(tag);
		}
		markLoaded(player);
		PLAYERS.add(player);
	}

	private static final java.util.List<ServerPlayer> PLAYERS = new java.util.ArrayList<>();

	/** A real client tells the server it finished loading; without that the server treats the player as not there yet. */
	private static void markLoaded(ServerPlayer player) {
		try {
			Class<?> packet = Class.forName("net.minecraft.network.protocol.game.ServerboundPlayerLoadedPacket");
			Object instance;
			try {
				java.lang.reflect.Constructor<?> c = packet.getDeclaredConstructor();
				c.setAccessible(true);
				instance = c.newInstance();
			} catch (NoSuchMethodException e) {
				Field f = packet.getDeclaredField("INSTANCE");
				instance = f.get(null);
			}
			for (java.lang.reflect.Method m : player.connection.getClass().getMethods()) {
				if (m.getParameterCount() == 1 && m.getParameterTypes()[0] == packet) {
					m.invoke(player.connection, instance);
				}
			}
		} catch (ReflectiveOperationException | RuntimeException e) {
			System.out.println("[mako-oracle] fake player loaded flag: " + e);
		}
	}

	/** The server ticks a connected player from its connection; ours has none, so tick it by hand. */
	static void tick(MinecraftServer server) {
		if (server == null || PLAYERS.isEmpty()) {
			return;
		}
		server.execute(() -> {
			for (ServerPlayer p : new java.util.ArrayList<>(PLAYERS)) {
				p.doTick();
			}
		});
	}

	static void remove(MinecraftServer server, String name) {
		ServerPlayer player = server.getPlayerList().getPlayerByName(name);
		if (player != null) {
			PLAYERS.remove(player);
			server.getPlayerList().remove(player);
		}
	}
}
