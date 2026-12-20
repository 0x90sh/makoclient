package eu.makoclient.oracle.mixin;

import net.minecraft.client.player.LocalPlayer;
import net.minecraft.world.entity.player.Input;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.gen.Accessor;

@Mixin(LocalPlayer.class)
public interface LocalPlayerAccessor {
	@Accessor("xLast")
	double makoLastX();

	@Accessor("yLast")
	double makoLastY();

	@Accessor("zLast")
	double makoLastZ();

	@Accessor("yRotLast")
	float makoLastYaw();

	@Accessor("xRotLast")
	float makoLastPitch();

	@Accessor("positionReminder")
	int makoTicksSincePosition();

	@Accessor("wasSprinting")
	boolean makoLastSprinting();

	@Accessor("crouching")
	boolean makoLastSneaking();

	@Accessor("lastOnGround")
	boolean makoLastOnGround();

	@Accessor("lastHorizontalCollision")
	boolean makoLastHorizontalCollision();

	@Accessor("lastSentInput")
	Input makoLastInput();

	@Accessor("xBob")
	float makoXBob();

	@Accessor("yBob")
	float makoYBob();

	@Accessor("xBobO")
	float makoXBobO();

	@Accessor("yBobO")
	float makoYBobO();
}
