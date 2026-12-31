package eu.makoclient.oracle.mixin;

import eu.makoclient.oracle.Oracle;
import io.netty.channel.ChannelHandlerContext;
import net.minecraft.network.ClientConnection;
import net.minecraft.network.Packet;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

@Mixin(ClientConnection.class)
public abstract class ClientConnectionMixin {
	@Inject(method = "send(Lnet/minecraft/network/Packet;)V", at = @At("HEAD"))
	private void makoOracleConnectionSent(Packet<?> packet, CallbackInfo ci) {
		Oracle.get().sentOnConnection(packet);
	}

	@Inject(method = "channelRead0(Lio/netty/channel/ChannelHandlerContext;Lnet/minecraft/network/Packet;)V", at = @At("HEAD"))
	private void makoOracleConnectionRead(ChannelHandlerContext context, Packet<?> packet, CallbackInfo ci) {
		Oracle.get().readOnConnection(packet);
	}
}
