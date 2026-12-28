package eu.makoclient.oracle.mixin;

import net.minecraft.entity.ItemEntity;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Mutable;
import org.spongepowered.asm.mixin.gen.Accessor;

@Mixin(ItemEntity.class)
public interface ItemEntityAccessor {
	@Accessor("age")
	void makoSetAge(int age);

	@Mutable
	@Accessor("hoverHeight")
	void makoSetHoverHeight(float hover);
}
