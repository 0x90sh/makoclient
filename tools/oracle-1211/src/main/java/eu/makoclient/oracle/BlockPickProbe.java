package eu.makoclient.oracle;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Random;
import net.minecraft.client.Minecraft;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.level.ClipContext;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.HitResult;
import net.minecraft.world.phys.Vec3;
import net.minecraft.world.phys.shapes.CollisionContext;

/**
 * Asks the real client which face and point of a block the crosshair is on, with rays from around the block
 * into it. `odd` lists the states whose answer is not the one their outline alone gives, as
 * "state|rays that differ|ray:face". `hits` has every ray on the default state of every block:
 * "name|ray:face x y z". `rays` are the rays, relative to the block's cell.
 */
final class BlockPickProbe {
	private static final BlockPos AT = new BlockPos(0, 40, 4);
	private static final int RAYS = 48;
	private static final int HIT_RAYS = 6;

	private BlockPickProbe() {
	}

	static Map<String, Object> run(Minecraft mc) {
		ItemStack held = mc.player.getMainHandItem().copy();
		mc.player.setItemInHand(InteractionHand.MAIN_HAND, ItemStack.EMPTY);
		BlockState air = Blocks.AIR.defaultBlockState();
		Random random = new Random(1211);
		Vec3 corner = Vec3.atLowerCornerOf(AT);
		List<Vec3[]> rays = new ArrayList<>();
		List<String> described = new ArrayList<>();
		for (int i = 0; i < RAYS; i++) {
			Vec3 way = new Vec3(random.nextGaussian(), random.nextGaussian(), random.nextGaussian()).normalize().scale(1.8);
			Vec3 through = new Vec3(random.nextDouble(), random.nextDouble(), random.nextDouble());
			Vec3 from = through.add(way);
			Vec3 to = through.subtract(way);
			rays.add(new Vec3[] {corner.add(from), corner.add(to)});
			described.add(from.x + " " + from.y + " " + from.z + " " + to.x + " " + to.y + " " + to.z);
		}
		CollisionContext context = CollisionContext.of(mc.player);
		List<String> odd = new ArrayList<>();
		for (BlockState state : Block.BLOCK_STATE_REGISTRY) {
			mc.level.setBlock(AT, state, 18);
			if (mc.level.getBlockState(AT) != state) {
				odd.add(Block.getId(state) + "|unset|");
				continue;
			}
			int differ = 0;
			StringBuilder faces = new StringBuilder();
			for (int i = 0; i < RAYS; i++) {
				Vec3[] ray = rays.get(i);
				BlockHitResult hit = clip(mc, ray);
				BlockHitResult plain = state.getShape(mc.level, AT, context).clip(ray[0], ray[1], AT);
				boolean missed = hit.getType() == HitResult.Type.MISS;
				if (missed ? plain != null : plain == null || plain.getDirection() != hit.getDirection()
						|| !plain.getLocation().equals(hit.getLocation())) {
					differ++;
					faces.append(' ').append(i).append(':').append(missed ? "-" : hit.getDirection().getName())
							.append(plain == null ? "/-" : "/" + plain.getDirection().getName());
				}
			}
			if (differ > 0) {
				odd.add(Block.getId(state) + "|" + differ + "|" + faces.toString().trim());
			}
		}
		List<String> hits = new ArrayList<>();
		for (Block block : BuiltInRegistries.BLOCK) {
			mc.level.setBlock(AT, block.defaultBlockState(), 18);
			StringBuilder line = new StringBuilder(BuiltInRegistries.BLOCK.getKey(block).getPath());
			for (int i = 0; i < HIT_RAYS; i++) {
				BlockHitResult hit = clip(mc, rays.get(i));
				line.append('|');
				if (hit.getType() == HitResult.Type.MISS) {
					line.append('-');
				} else {
					Vec3 at = hit.getLocation().subtract(corner);
					line.append(hit.getDirection().getName()).append(' ').append(round(at.x)).append(' ').append(round(at.y))
							.append(' ').append(round(at.z));
				}
			}
			hits.add(line.toString());
		}
		mc.level.setBlock(AT, air, 18);
		mc.player.setItemInHand(InteractionHand.MAIN_HAND, held);
		Map<String, Object> out = new LinkedHashMap<>();
		out.put("rays", described);
		out.put("odd", odd);
		out.put("hits", hits);
		return out;
	}

	private static double round(double v) {
		return Math.round(v * 1.0e6) / 1.0e6;
	}

	private static BlockHitResult clip(Minecraft mc, Vec3[] ray) {
		return mc.level.clip(new ClipContext(ray[0], ray[1], ClipContext.Block.OUTLINE, ClipContext.Fluid.NONE, mc.player));
	}
}
