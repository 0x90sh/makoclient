package eu.makoclient.oracle;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.client.Minecraft;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.protocol.game.ClientboundBlockEventPacket;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.piston.PistonBaseBlock;
import net.minecraft.world.level.block.piston.PistonHeadBlock;
import net.minecraft.world.level.block.piston.PistonMovingBlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.PistonType;

/**
 * Asks the real client what a piston does with every state of every block. The client gets the Block
 * Event packet a server sends and its own blocks are read afterwards. Four letters per state:
 * pushed (M moves, D is destroyed, N keeps the piston in), pulled by a sticky piston (M or L, stays),
 * at the side of a slime block that is pushed (M comes along, L stays, D is destroyed, N keeps the
 * piston in), and the same for a honey block.
 */
final class PistonProbe {
	private static final BlockPos PISTON = new BlockPos(3, 40, 3);
	private static final Direction WAY = Direction.EAST;
	private static final BlockPos FRONT = PISTON.relative(WAY);
	private static final BlockPos SECOND = PISTON.relative(WAY, 2);

	private PistonProbe() {
	}

	static Map<String, Object> run(Minecraft mc) {
		Map<String, Object> out = new LinkedHashMap<>();
		for (Block block : BuiltInRegistries.BLOCK) {
			Map<String, List<Integer>> codes = new LinkedHashMap<>();
			for (BlockState state : block.getStateDefinition().getPossibleStates()) {
				String code;
				try {
					code = "" + push(mc, state) + pull(mc, state) + beside(mc, state, Blocks.SLIME_BLOCK)
							+ beside(mc, state, Blocks.HONEY_BLOCK);
				} catch (RuntimeException e) {
					code = "E " + e;
				}
				codes.computeIfAbsent(code, k -> new ArrayList<>()).add(Block.getId(state));
			}
			out.put(BuiltInRegistries.BLOCK.getKey(block).getPath(), codes);
		}
		clear(mc);
		return out;
	}

	private static void clear(Minecraft mc) {
		for (BlockPos at : BlockPos.betweenClosed(PISTON.offset(-1, -1, -1), PISTON.offset(4, 2, 1))) {
			mc.level.setBlock(at, Blocks.AIR.defaultBlockState(), 18);
		}
	}

	private static void event(Minecraft mc, int id) {
		new ClientboundBlockEventPacket(PISTON, Blocks.STICKY_PISTON, id, WAY.get3DDataValue()).handle(mc.getConnection());
	}

	private static BlockState piston(boolean extended) {
		return Blocks.STICKY_PISTON.defaultBlockState().setValue(PistonBaseBlock.FACING, WAY)
				.setValue(PistonBaseBlock.EXTENDED, extended);
	}

	private static boolean moved(Minecraft mc, BlockPos at, BlockState state) {
		return mc.level.getBlockEntity(at) instanceof PistonMovingBlockEntity moving && moving.getMovedState() == state;
	}

	private static boolean extended(Minecraft mc) {
		return mc.level.getBlockEntity(FRONT) instanceof PistonMovingBlockEntity;
	}

	private static char push(Minecraft mc, BlockState state) {
		clear(mc);
		mc.level.setBlock(PISTON, piston(false), 18);
		mc.level.setBlock(FRONT, state, 18);
		event(mc, 0);
		return !extended(mc) ? 'N' : moved(mc, SECOND, state) ? 'M' : 'D';
	}

	private static char pull(Minecraft mc, BlockState state) {
		clear(mc);
		mc.level.setBlock(PISTON, piston(true), 18);
		mc.level.setBlock(FRONT, Blocks.PISTON_HEAD.defaultBlockState().setValue(PistonHeadBlock.FACING, WAY)
				.setValue(PistonHeadBlock.TYPE, PistonType.STICKY), 18);
		mc.level.setBlock(SECOND, state, 18);
		event(mc, 1);
		return moved(mc, FRONT, state) ? 'M' : mc.level.getBlockState(SECOND) == state ? 'L' : 'D';
	}

	private static char beside(Minecraft mc, BlockState state, Block sticky) {
		clear(mc);
		mc.level.setBlock(PISTON, piston(false), 18);
		mc.level.setBlock(FRONT, sticky.defaultBlockState(), 18);
		mc.level.setBlock(FRONT.above(), state, 18);
		event(mc, 0);
		if (!moved(mc, SECOND, sticky.defaultBlockState())) {
			return 'N';
		}
		return moved(mc, SECOND.above(), state) ? 'M' : mc.level.getBlockState(FRONT.above()) == state ? 'L' : 'D';
	}
}
