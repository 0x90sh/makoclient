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

	/** Sounds of far away events are queued for later and never pass through play() here: log them when queued. */
	@Inject(method = "playDelayed", at = @At("HEAD"), require = 0)
	private void makoOracleSoundQueued(SoundInstance sound, int ticks, org.spongepowered.asm.mixin.injection.callback.CallbackInfo ci) {
		Capture.soundQueued(sound, ticks);
	}

	@Inject(method = "queueTickingSound", at = @At("HEAD"), require = 0)
	private void makoOracleSoundTicking(net.minecraft.client.resources.sounds.TickableSoundInstance sound,
			org.spongepowered.asm.mixin.injection.callback.CallbackInfo ci) {
		Capture.soundTicking(sound);
	}

	@Inject(method = "play", at = @At("RETURN"))
	private void makoOracleSoundResolved(SoundInstance sound, CallbackInfoReturnable<?> ci) {
		Capture.soundResolved(sound);
	}
}
