package eu.makoclient.oracle.mixin;

import net.minecraft.client.multiplayer.MultiPlayerGameMode;
import net.minecraft.core.BlockPos;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.gen.Accessor;

@Mixin(MultiPlayerGameMode.class)
public interface MultiPlayerGameModeAccessor {
	@Accessor("isDestroying")
	boolean makoBreaking();

	@Accessor("isDestroying")
	void makoSetBreaking(boolean value);

	@Accessor("destroyDelay")
	int makoCooldown();

	@Accessor("destroyDelay")
	void makoSetCooldown(int value);

	@Accessor("destroyProgress")
	float makoProgress();

	@Accessor("destroyProgress")
	void makoSetProgress(float value);

	@Accessor("destroyBlockPos")
	BlockPos makoBreakingPos();

	@Accessor("destroyBlockPos")
	void makoSetBreakingPos(BlockPos value);
}
