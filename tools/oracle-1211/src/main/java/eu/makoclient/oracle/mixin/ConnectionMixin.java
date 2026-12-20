package eu.makoclient.oracle.mixin;

import eu.makoclient.oracle.Capture;
import eu.makoclient.oracle.Oracle;
import io.netty.channel.ChannelFutureListener;
import io.netty.channel.ChannelHandlerContext;
import net.minecraft.network.Connection;
import net.minecraft.network.protocol.Packet;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

@Mixin(Connection.class)
public abstract class ConnectionMixin {
	@Inject(method = "send(Lnet/minecraft/network/protocol/Packet;Lio/netty/channel/ChannelFutureListener;Z)V", at = @At("HEAD"))
	private void makoOracleConnectionSent(Packet<?> packet, ChannelFutureListener listener, boolean flush, CallbackInfo ci) {
		Oracle.get().sent(packet);
		Capture.sent(packet);
	}

	@Inject(method = "channelRead0(Lio/netty/channel/ChannelHandlerContext;Lnet/minecraft/network/protocol/Packet;)V", at = @At("HEAD"))
	private void makoOracleConnectionReceived(ChannelHandlerContext context, Packet<?> packet, CallbackInfo ci) {
		Capture.received(packet);
	}
}
