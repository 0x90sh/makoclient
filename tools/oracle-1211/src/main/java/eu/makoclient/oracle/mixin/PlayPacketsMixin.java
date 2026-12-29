package eu.makoclient.oracle.mixin;

import eu.makoclient.oracle.Oracle;
import net.minecraft.client.multiplayer.ClientPacketListener;
import net.minecraft.network.protocol.game.ClientboundBlockChangedAckPacket;
import net.minecraft.network.protocol.game.ClientboundBlockUpdatePacket;
import net.minecraft.network.protocol.game.ClientboundCooldownPacket;
import net.minecraft.network.protocol.game.ClientboundGameEventPacket;
import net.minecraft.network.protocol.game.ClientboundInitializeBorderPacket;
import net.minecraft.network.protocol.game.ClientboundPlayerAbilitiesPacket;
import net.minecraft.network.protocol.game.ClientboundPlayerInfoRemovePacket;
import net.minecraft.network.protocol.game.ClientboundPlayerInfoUpdatePacket;
import net.minecraft.network.protocol.game.ClientboundPlayerLookAtPacket;
import net.minecraft.network.protocol.game.ClientboundPlayerPositionPacket;
import net.minecraft.network.protocol.game.ClientboundPlayerRotationPacket;
import net.minecraft.network.protocol.game.ClientboundRemoveMobEffectPacket;
import net.minecraft.network.protocol.game.ClientboundSectionBlocksUpdatePacket;
import net.minecraft.network.protocol.game.ClientboundSetBorderCenterPacket;
import net.minecraft.network.protocol.game.ClientboundSetBorderLerpSizePacket;
import net.minecraft.network.protocol.game.ClientboundSetBorderSizePacket;
import net.minecraft.network.protocol.game.ClientboundSetBorderWarningDelayPacket;
import net.minecraft.network.protocol.game.ClientboundSetBorderWarningDistancePacket;
import net.minecraft.network.protocol.game.ClientboundSetHealthPacket;
import net.minecraft.network.protocol.game.ClientboundSetHeldSlotPacket;
import net.minecraft.network.protocol.game.ClientboundUpdateAttributesPacket;
import net.minecraft.network.protocol.game.ClientboundUpdateMobEffectPacket;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** The packets that change the own player or its blocks, for scenarios with `play_packets`. */
@Mixin(ClientPacketListener.class)
public abstract class PlayPacketsMixin {
	@Inject(method = "handleUpdateAttributes", at = @At("HEAD"))
	private void makoOraclePlayUpdateAttributes(ClientboundUpdateAttributesPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("update_attributes", packet);
	}

	@Inject(method = "handleMovePlayer", at = @At("HEAD"))
	private void makoOraclePlayMovePlayer(ClientboundPlayerPositionPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("player_position", packet);
	}

	@Inject(method = "handlePlayerAbilities", at = @At("HEAD"))
	private void makoOraclePlayPlayerAbilities(ClientboundPlayerAbilitiesPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("player_abilities", packet);
	}

	@Inject(method = "handleSetHeldSlot", at = @At("HEAD"))
	private void makoOraclePlaySetHeldSlot(ClientboundSetHeldSlotPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("set_held_slot", packet);
	}

	@Inject(method = "handleSetHealth", at = @At("HEAD"))
	private void makoOraclePlaySetHealth(ClientboundSetHealthPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("set_health", packet);
	}

	@Inject(method = "handleItemCooldown", at = @At("HEAD"))
	private void makoOraclePlayItemCooldown(ClientboundCooldownPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("cooldown", packet);
	}

	@Inject(method = "handleBlockUpdate", at = @At("HEAD"))
	private void makoOraclePlayBlockUpdate(ClientboundBlockUpdatePacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("block_update", packet);
	}

	@Inject(method = "handleChunkBlocksUpdate", at = @At("HEAD"))
	private void makoOraclePlayChunkBlocksUpdate(ClientboundSectionBlocksUpdatePacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("section_blocks_update", packet);
	}

	@Inject(method = "handleBlockChangedAck", at = @At("HEAD"))
	private void makoOraclePlayBlockChangedAck(ClientboundBlockChangedAckPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("block_changed_ack", packet);
	}

	@Inject(method = "handleUpdateMobEffect", at = @At("HEAD"))
	private void makoOraclePlayUpdateMobEffect(ClientboundUpdateMobEffectPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("update_mob_effect", packet);
	}

	@Inject(method = "handleRemoveMobEffect", at = @At("HEAD"))
	private void makoOraclePlayRemoveMobEffect(ClientboundRemoveMobEffectPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("remove_mob_effect", packet);
	}

	@Inject(method = "handleGameEvent", at = @At("HEAD"))
	private void makoOraclePlayGameEvent(ClientboundGameEventPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("game_event", packet);
	}

	@Inject(method = "handleRotatePlayer", at = @At("HEAD"))
	private void makoOraclePlayRotatePlayer(ClientboundPlayerRotationPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("player_rotation", packet);
	}

	@Inject(method = "handlePlayerInfoUpdate", at = @At("HEAD"))
	private void makoOraclePlayPlayerInfoUpdate(ClientboundPlayerInfoUpdatePacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("player_info_update", packet);
	}

	@Inject(method = "handlePlayerInfoRemove", at = @At("HEAD"))
	private void makoOraclePlayPlayerInfoRemove(ClientboundPlayerInfoRemovePacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("player_info_remove", packet);
	}

	@Inject(method = "handleInitializeBorder", at = @At("HEAD"), require = 0)
	private void makoOraclePlayInitializeBorder(ClientboundInitializeBorderPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("initialize_border", packet);
	}

	@Inject(method = "handleSetBorderCenter", at = @At("HEAD"), require = 0)
	private void makoOraclePlaySetBorderCenter(ClientboundSetBorderCenterPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("set_border_center", packet);
	}

	@Inject(method = "handleSetBorderLerpSize", at = @At("HEAD"), require = 0)
	private void makoOraclePlaySetBorderLerpSize(ClientboundSetBorderLerpSizePacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("set_border_lerp_size", packet);
	}

	@Inject(method = "handleSetBorderSize", at = @At("HEAD"), require = 0)
	private void makoOraclePlaySetBorderSize(ClientboundSetBorderSizePacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("set_border_size", packet);
	}

	@Inject(method = "handleSetBorderWarningDelay", at = @At("HEAD"), require = 0)
	private void makoOraclePlaySetBorderWarningDelay(ClientboundSetBorderWarningDelayPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("set_border_warning_delay", packet);
	}

	@Inject(method = "handleSetBorderWarningDistance", at = @At("HEAD"), require = 0)
	private void makoOraclePlaySetBorderWarningDistance(ClientboundSetBorderWarningDistancePacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("set_border_warning_distance", packet);
	}

	@Inject(method = "handleLookAt", at = @At("HEAD"), require = 0)
	private void makoOraclePlayPlayerLookAt(ClientboundPlayerLookAtPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("player_look_at", packet);
	}
}
