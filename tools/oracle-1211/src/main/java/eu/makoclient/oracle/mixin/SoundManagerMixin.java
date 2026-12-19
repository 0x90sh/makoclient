package eu.makoclient.oracle.mixin;

import eu.makoclient.oracle.Capture;
import net.minecraft.client.resources.sounds.SoundInstance;
import net.minecraft.client.sounds.SoundManager;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

@Mixin(SoundManager.class)
public abstract class SoundManagerMixin {
	@Inject(method = "play", at = @At("HEAD"))
	private void makoOracleSound(SoundInstance sound, CallbackInfoReturnable<?> ci) {
		Capture.sound(sound);
	}

	@Inject(method = "play", at = @At("RETURN"))
	private void makoOracleSoundResolved(SoundInstance sound, CallbackInfoReturnable<?> ci) {
		Capture.soundResolved(sound);
	}
}
