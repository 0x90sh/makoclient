package eu.makoclient.oracle.mixin;

import eu.makoclient.oracle.Oracle;
import net.minecraft.client.multiplayer.ClientPacketListener;
import net.minecraft.network.protocol.game.ClientboundBlockChangedAckPacket;
import net.minecraft.network.protocol.game.ClientboundBlockEntityDataPacket;
import net.minecraft.network.protocol.game.ClientboundBlockEventPacket;
import net.minecraft.network.protocol.game.ClientboundBlockUpdatePacket;
import net.minecraft.network.protocol.game.ClientboundCooldownPacket;
import net.minecraft.network.protocol.game.ClientboundGameEventPacket;
import net.minecraft.network.protocol.game.ClientboundMapItemDataPacket;
import net.minecraft.network.protocol.game.ClientboundPlayerAbilitiesPacket;
import net.minecraft.network.protocol.game.ClientboundPlayerInfoRemovePacket;
import net.minecraft.network.protocol.game.ClientboundPlayerInfoUpdatePacket;
import net.minecraft.network.protocol.game.ClientboundPlayerPositionPacket;
import net.minecraft.network.protocol.game.ClientboundPlayerRotationPacket;
import net.minecraft.network.protocol.game.ClientboundRemoveMobEffectPacket;
import net.minecraft.network.protocol.game.ClientboundSectionBlocksUpdatePacket;
import net.minecraft.network.protocol.game.ClientboundRespawnPacket;
import net.minecraft.network.protocol.game.ClientboundSetExperiencePacket;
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

	@Inject(method = "handleRespawn", at = @At("HEAD"))
	private void makoOraclePlayRespawn(ClientboundRespawnPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("respawn", packet);
	}

	@Inject(method = "handlePlayerAbilities", at = @At("HEAD"))
	private void makoOraclePlayPlayerAbilities(ClientboundPlayerAbilitiesPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("player_abilities", packet);
	}

	@Inject(method = "handleSetHeldSlot", at = @At("HEAD"))
	private void makoOraclePlaySetHeldSlot(ClientboundSetHeldSlotPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("set_held_slot", packet);
	}

	@Inject(method = "handleSetExperience", at = @At("HEAD"))
	private void makoOraclePlaySetExperience(ClientboundSetExperiencePacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("set_experience", packet);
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

	@Inject(method = "handleBlockEvent", at = @At("HEAD"))
	private void makoOraclePlayBlockEvent(ClientboundBlockEventPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("block_event", packet);
	}

	@Inject(method = "handleBlockEntityData", at = @At("HEAD"))
	private void makoOraclePlayBlockEntityData(ClientboundBlockEntityDataPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("block_entity_data", packet);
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

	@Inject(method = "handleMapItemData", at = @At("HEAD"))
	private void makoOraclePlayMapItemData(ClientboundMapItemDataPacket packet, CallbackInfo ci) {
		Oracle.get().receivedPlay("map_item_data", packet);
	}
}
