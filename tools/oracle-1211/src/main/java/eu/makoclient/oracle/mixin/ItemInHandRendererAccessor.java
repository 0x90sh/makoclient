package eu.makoclient.oracle.mixin;

import net.minecraft.client.renderer.ItemInHandRenderer;
import net.minecraft.world.item.ItemStack;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.gen.Accessor;

@Mixin(ItemInHandRenderer.class)
public interface ItemInHandRendererAccessor {
	@Accessor("mainHandHeight")
	float makoMainHeight();

	@Accessor("oMainHandHeight")
	float makoMainHeightO();

	@Accessor("offHandHeight")
	float makoOffHeight();

	@Accessor("oOffHandHeight")
	float makoOffHeightO();

	@Accessor("mainHandItem")
	ItemStack makoMainItem();

	@Accessor("offHandItem")
	ItemStack makoOffItem();
}
