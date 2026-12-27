package eu.makoclient.oracle.mixin;

import eu.makoclient.oracle.Capture;
import eu.makoclient.oracle.Latency;
import eu.makoclient.oracle.Oracle;
import io.netty.channel.ChannelFutureListener;
import io.netty.channel.ChannelHandlerContext;
import net.minecraft.network.Connection;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.PacketFlow;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Shadow;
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

	@Shadow
	protected abstract void channelRead0(ChannelHandlerContext context, Packet<?> packet);

	@Inject(method = "channelRead0(Lio/netty/channel/ChannelHandlerContext;Lnet/minecraft/network/protocol/Packet;)V", at = @At("HEAD"), cancellable = true)
	private void makoOracleConnectionReceived(ChannelHandlerContext context, Packet<?> packet, CallbackInfo ci) {
		if (packet.type().flow() == PacketFlow.CLIENTBOUND && Latency.hold(context, () -> channelRead0(context, packet))) {
			ci.cancel();
			return;
		}
		Capture.received(packet);
	}
}
