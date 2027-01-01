package eu.makoclient.oracle;

import eu.makoclient.oracle.mixin.MultiPlayerGameModeAccessor;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.client.Minecraft;
import net.minecraft.client.player.LocalPlayer;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.entity.player.Input;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.AttachFace;
import net.minecraft.world.level.block.state.properties.BlockStateProperties;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;

/**
 * Asks the real client what it predicts when each block item is placed: next to every block and
 * every block state, on every face, and with many view angles and hit points. The call is the one
 * MultiPlayerGameMode makes after it has sent Use Item On. An answer is S (the client swings), SS
 * (the server swings), C, F or P, then the changed cells: "t" is the target, "d u n s w e" its
 * neighbours. The item's own block is written "*" and its wall form "*wall".
 */
final class BlockPlaceProbe {
	private static final BlockPos T = new BlockPos(0, 6, 4);
	private static final BlockPos[] CELLS = {T, T.below(), T.above(), T.north(), T.south(), T.west(), T.east()};
	private static final String NAMES = "tdunswe";
	private static final int LIMIT = 400;

	private final Minecraft mc;
	private final LocalPlayer player;
	private final Map<String, Integer> codes = new LinkedHashMap<>();
	private final BlockState air = Blocks.AIR.defaultBlockState();
	private final BlockState[] scene = new BlockState[CELLS.length];
	private final BlockState[] live = new BlockState[CELLS.length];

	private BlockPlaceProbe(Minecraft mc) {
		this.mc = mc;
		this.player = mc.player;
		java.util.Arrays.fill(scene, air);
	}

	/** Where the block under test goes (7 is the cell below the northern one, "x") and what stands around. */
	private record Setup(String name, int cell, Direction face, float yaw, float pitch, boolean sneak, String... around) {
	}

	private static final Setup[] SETUPS = {
			new Setup("below", 1, Direction.UP, 0.0F, 60.0F, false),
			new Setup("above", 2, Direction.DOWN, 0.0F, -60.0F, false),
			new Setup("north", 3, Direction.SOUTH, 180.0F, 10.0F, false),
			new Setup("north_floor", 3, Direction.UP, 180.0F, 60.0F, false, "d", "stone"),
			new Setup("above_grass", 2, Direction.UP, 0.0F, 60.0F, false, "d", "grass_block"),
			new Setup("north_sand", 3, Direction.UP, 0.0F, 60.0F, false, "d", "sand"),
			new Setup("beside_sand", 7, Direction.UP, 0.0F, 60.0F, false, "d", "sand"),
			new Setup("below_beside_water", 1, Direction.UP, 0.0F, 60.0F, false, "x", "water"),
			new Setup("beside_plant", 7, Direction.UP, 0.0F, 60.0F, false, "n", "chorus_plant"),
			new Setup("below_beside_plant", 1, Direction.UP, 0.0F, 60.0F, false, "n", "chorus_plant"),
			new Setup("south_of_plant", 4, Direction.UP, 0.0F, 60.0F, false, "n", "chorus_plant"),
			new Setup("below_in_water", 1, Direction.UP, 0.0F, 60.0F, false, "t", "water"),
			new Setup("above_sand", 2, Direction.UP, 0.0F, 60.0F, false, "d", "sand"),
			new Setup("above_sneak", 2, Direction.DOWN, 0.0F, -60.0F, true),
			new Setup("north_sneak", 3, Direction.SOUTH, 180.0F, 10.0F, true),
			new Setup("inside_up", 0, Direction.UP, 0.0F, 60.0F, false, "d", "stone"),
			new Setup("inside_south", 0, Direction.SOUTH, 180.0F, 10.0F, false, "d", "stone"),
	};

	static Map<String, Object> run(Minecraft mc, List<String> only) {
		return new BlockPlaceProbe(mc).probe(only);
	}

	private Map<String, Object> probe(List<String> only) {
		ItemStack held = player.getMainHandItem().copy();
		ItemStack off = player.getOffhandItem().copy();
		float yaw = player.getYRot();
		float pitch = player.getXRot();
		player.setItemInHand(InteractionHand.OFF_HAND, ItemStack.EMPTY);
		List<Item> items = new ArrayList<>();
		for (Item item : BuiltInRegistries.ITEM) {
			if (Block.byItem(item) != Blocks.AIR && (only.isEmpty() || only.contains(name(item)))) {
				items.add(item);
			}
		}
		List<BlockState> defaults = new ArrayList<>();
		for (Block block : BuiltInRegistries.BLOCK) {
			defaults.add(block.defaultBlockState());
		}
		List<BlockState> all = new ArrayList<>();
		for (BlockState state : Block.BLOCK_STATE_REGISTRY) {
			all.add(state);
		}
		Map<String, Object> out = new LinkedHashMap<>();
		Map<String, String> placed = new LinkedHashMap<>();
		for (Item item : items) {
			placed.put(name(item), name(Block.byItem(item)));
		}
		out.put("items", placed);
		List<String> states = new ArrayList<>();
		for (BlockState state : all) {
			states.add(text(state));
		}
		out.put("states", states);
		List<Integer> defaultIds = new ArrayList<>();
		for (BlockState state : defaults) {
			defaultIds.add(Block.getId(state));
		}
		out.put("defaults", defaultIds);

		Map<String, List<Item>> groups = new LinkedHashMap<>();
		Map<String, List<Item>> families = new LinkedHashMap<>();
		for (Item item : items) {
			StringBuilder lines = new StringBuilder();
			StringBuilder family = new StringBuilder();
			for (Setup setup : SETUPS) {
				String line = beside(item, setup, defaults);
				lines.append(setup.name).append('|').append(line).append('\n');
				if (setup.cell != 0) {
					family.append(line).append('\n');
				}
			}
			groups.computeIfAbsent(lines.toString(), k -> new ArrayList<>()).add(item);
			families.computeIfAbsent(family.toString(), k -> new ArrayList<>()).add(item);
		}
		out.put("blocks", grouped(groups));
		log("blocks", groups.size());
		log("families", families.size());

		Map<String, Object> full = new LinkedHashMap<>();
		for (List<Item> group : families.values()) {
			if (full.size() >= LIMIT) {
				break;
			}
			Map<String, String> lines = new LinkedHashMap<>();
			for (Setup setup : SETUPS) {
				lines.put(setup.name, beside(group.get(0), setup, all));
			}
			full.put(name(group.get(0)), lines);
		}
		out.put("all_states", full);
		log("all states", full.size());

		out.put("own", own(items, "d", "stone"));
		out.put("own_on_grass", own(items, "d", "grass_block"));
		out.put("own_in_stone", own(items, "d", "stone", "u", "stone", "n", "stone", "s", "stone", "w", "stone", "e", "stone"));
		log("own", items.size());
		out.put("looks", looks(items));
		if (items.contains(Items.REDSTONE)) {
			out.put("wire", wire(all));
		}
		if (items.contains(Items.CHORUS_PLANT)) {
			out.put("chorus", chorus());
		}
		out.put("mixes", mixes(items, all));
		out.put("sides", sides(items, all));
		log("done", codes.size());
		out.put("codes", new ArrayList<>(codes.keySet()));

		clear();
		player.setItemInHand(InteractionHand.MAIN_HAND, held);
		player.setItemInHand(InteractionHand.OFF_HAND, off);
		look(yaw, pitch);
		return out;
	}

	/** A block that takes its state from what stands around it, and the cell that takes every block state. */
	private void sweep(Map<String, String> out, String name, Item item, Direction face, boolean sneak, BlockPos vary,
			List<BlockState> all, Object... around) {
		preset(around);
		sneak(sneak);
		look(name.startsWith("chest") ? 180.0F : 0.0F, 20.0F);
		ItemStack stack = new ItemStack(item);
		int cell = java.util.Arrays.asList(CELLS).indexOf(vary);
		int[] answers = new int[all.size()];
		for (int i = 0; i < answers.length; i++) {
			if (cell >= 0) {
				scene[cell] = all.get(i);
			} else {
				mc.level.setBlock(vary, all.get(i), 18);
			}
			answers[i] = code(click(stack, Block.byItem(item), face, 0.5, 0.5, 0.5));
		}
		if (cell < 0) {
			mc.level.setBlock(vary, air, 18);
		}
		sneak(false);
		out.put(name, packed(answers));
	}

	/** Pairs of a cell letter and the state in it. */
	private void preset(Object... around) {
		java.util.Arrays.fill(scene, air);
		for (int i = 0; i < around.length; i += 2) {
			scene[NAMES.indexOf((String) around[i])] = (BlockState) around[i + 1];
		}
	}

	static Map<String, Object> around(Minecraft mc) {
		return new BlockPlaceProbe(mc).probeAround();
	}

	private Map<String, Object> probeAround() {
		ItemStack held = player.getMainHandItem().copy();
		ItemStack off = player.getOffhandItem().copy();
		float yaw = player.getYRot();
		float pitch = player.getXRot();
		player.setItemInHand(InteractionHand.OFF_HAND, ItemStack.EMPTY);
		List<BlockState> all = new ArrayList<>();
		for (BlockState state : Block.BLOCK_STATE_REGISTRY) {
			all.add(state);
		}
		BlockState stone = Blocks.STONE.defaultBlockState();
		Map<String, String> sweeps = new LinkedHashMap<>();

		String[] arms = {"", "ns", "n", "nsew", "ne"};
		for (String sides : arms) {
			List<Object> around = new ArrayList<>(List.of("d", stone));
			for (char side : sides.toCharArray()) {
				around.add(String.valueOf(side));
				around.add(stone);
			}
			sweep(sweeps, "wall_under_" + sides, Items.COBBLESTONE_WALL, Direction.UP, false, T.above(), all,
					around.toArray());
		}
		sweep(sweeps, "wall_north", Items.COBBLESTONE_WALL, Direction.UP, false, T.north(), all, "d", stone);
		for (Direction side : Direction.Plane.HORIZONTAL) {
			for (boolean sneak : new boolean[] {false, true}) {
				sweep(sweeps, "chest_" + side.getName() + (sneak ? "_sneak" : ""), Items.CHEST, side.getOpposite(), sneak,
						T.relative(side), all);
			}
		}
		sweep(sweeps, "note_block_above", Items.NOTE_BLOCK, Direction.UP, false, T.above(), all, "d", stone);
		sweep(sweeps, "note_block_below", Items.NOTE_BLOCK, Direction.UP, false, T.below(), all);
		sweep(sweeps, "grass_block_above", Items.GRASS_BLOCK, Direction.UP, false, T.above(), all, "d", stone);
		for (Direction side : Direction.values()) {
			sweep(sweeps, "lamp_" + side.getName(), Items.REDSTONE_LAMP, Direction.UP, false, T.relative(side), all);
			for (Direction beyond : Direction.values()) {
				if (beyond == side.getOpposite()) {
					continue;
				}
				sweep(sweeps, "lamp_through_" + side.getName() + "_" + beyond.getName(), Items.REDSTONE_LAMP, Direction.UP,
						false, T.relative(side).relative(beyond), all, cellName(side), stone);
			}
		}
		BlockPos over = T.north().above();
		mc.level.setBlock(over, Blocks.LEVER.defaultBlockState()
				.setValue(BlockStateProperties.ATTACH_FACE, AttachFace.FLOOR)
				.setValue(BlockStateProperties.POWERED, true), 18);
		sweep(sweeps, "lamp_conductor", Items.REDSTONE_LAMP, Direction.UP, false, T.north(), all);
		mc.level.setBlock(over, air, 18);
		Item[] powered = {Items.OAK_DOOR, Items.OAK_TRAPDOOR, Items.OAK_FENCE_GATE, Items.NOTE_BLOCK, Items.HOPPER};
		for (Item item : powered) {
			sweep(sweeps, "powered_" + name(item), item, Direction.UP, false, T.north(), all, "d", stone);
		}
		for (Item item : new Item[] {Items.STRING, Items.PALE_MOSS_CARPET}) {
			for (Direction side : new Direction[] {Direction.NORTH, Direction.EAST, Direction.UP}) {
				sweep(sweeps, name(item) + "_" + side.getName(), item, Direction.UP, false, T.relative(side), all, "d",
						stone);
			}
		}

		List<Item> items = new ArrayList<>();
		for (Item item : BuiltInRegistries.ITEM) {
			if (Block.byItem(item) != Blocks.AIR) {
				items.add(item);
			}
		}
		BlockState wall = Blocks.COBBLESTONE_WALL.defaultBlockState();
		Object[][] kept = {
				{"wall_beside", "n", wall},
				{"wall_under", "d", wall},
				{"tripwire_beside", "n", Blocks.TRIPWIRE.defaultBlockState()},
				{"pale_moss_carpet_beside", "n", Blocks.PALE_MOSS_CARPET.defaultBlockState()},
				{"note_block_under", "d", Blocks.NOTE_BLOCK.defaultBlockState()},
				{"grass_block_under", "d", Blocks.GRASS_BLOCK.defaultBlockState()},
				{"podzol_under", "d", Blocks.PODZOL.defaultBlockState()},
				{"mycelium_under", "d", Blocks.MYCELIUM.defaultBlockState()},
		};
		Map<String, String> beside = new LinkedHashMap<>();
		for (Object[] setup : kept) {
			preset(setup[1], setup[2]);
			look(0.0F, 20.0F);
			int[] answers = new int[items.size()];
			for (int i = 0; i < answers.length; i++) {
				Item item = items.get(i);
				answers[i] = code(click(new ItemStack(item), Block.byItem(item), Direction.UP, 0.5, 0.5, 0.5));
			}
			beside.put((String) setup[0], packed(answers));
		}

		Map<String, Object> out = new LinkedHashMap<>();
		List<String> names = new ArrayList<>();
		for (Item item : items) {
			names.add(name(item) + " " + name(Block.byItem(item)));
		}
		out.put("items", names);
		List<String> states = new ArrayList<>();
		for (BlockState state : all) {
			states.add(text(state));
		}
		out.put("states", states);
		out.put("sweeps", sweeps);
		out.put("kept", beside);
		out.put("codes", new ArrayList<>(codes.keySet()));

		clear();
		player.setItemInHand(InteractionHand.MAIN_HAND, held);
		player.setItemInHand(InteractionHand.OFF_HAND, off);
		look(yaw, pitch);
		return out;
	}

	/**
	 * One line for each case: the answer of the click, then every cell up to two blocks away that is
	 * another one afterwards, with its place from the target cell.
	 */
	static List<String> cases(Minecraft mc, List<Scenario.PlaceCase> cases) {
		return new BlockPlaceProbe(mc).probeCases(cases);
	}

	private List<String> probeCases(List<Scenario.PlaceCase> cases) {
		ItemStack held = player.getMainHandItem().copy();
		ItemStack off = player.getOffhandItem().copy();
		float yaw = player.getYRot();
		float pitch = player.getXRot();
		int food = player.getFoodData().getFoodLevel();
		player.setItemInHand(InteractionHand.OFF_HAND, ItemStack.EMPTY);
		Map<String, BlockState> states = new LinkedHashMap<>();
		for (BlockState state : Block.BLOCK_STATE_REGISTRY) {
			states.put(text(state), state);
		}
		Map<String, BlockPos> cells = new LinkedHashMap<>();
		for (int y = -2; y <= 2; y++) {
			for (int z = -2; z <= 2; z++) {
				for (int x = -2; x <= 2; x++) {
					cells.put(x + " " + y + " " + z, new BlockPos(T.getX() + x, T.getY() + y, T.getZ() + z));
				}
			}
		}
		List<String> out = new ArrayList<>();
		for (Scenario.PlaceCase one : cases) {
			if (!cells.keySet().containsAll(one.blocks.keySet()) || !states.keySet().containsAll(one.blocks.values())) {
				throw new IllegalStateException("unknown cell or state in " + one.blocks);
			}
			cells.forEach((cell, at) -> mc.level.setBlock(at, states.getOrDefault(one.blocks.get(cell), air), 18));
			look(one.yaw, one.pitch);
			Item item = BuiltInRegistries.ITEM.getValue(Identifier.parse("minecraft:" + one.item));
			sneak(one.sneak);
			player.getFoodData().setFoodLevel(one.food);
			StringBuilder line = new StringBuilder(
					use(new ItemStack(item), side(one.face), T, 0.5, one.height, 0.5));
			sneak(false);
			cells.forEach((cell, at) -> {
				String now = text(mc.level.getBlockState(at));
				if (!now.equals(one.blocks.getOrDefault(cell, "air"))) {
					line.append('|').append(cell).append(' ').append(now);
				}
			});
			out.add(line.toString());
		}
		player.getFoodData().setFoodLevel(food);
		cells.values().forEach(at -> mc.level.setBlock(at, air, 18));
		player.setItemInHand(InteractionHand.MAIN_HAND, held);
		player.setItemInHand(InteractionHand.OFF_HAND, off);
		look(yaw, pitch);
		log("cases", out.size());
		return out;
	}

	private static Direction side(String name) {
		for (Direction side : Direction.values()) {
			if (side.getName().equals(name)) {
				return side;
			}
		}
		throw new IllegalStateException("unknown side " + name);
	}

	private static void log(String what, int count) {
		System.out.println("[mako-oracle] block place probe: " + what + " " + count);
	}

	private static List<Map<String, Object>> grouped(Map<String, List<Item>> groups) {
		List<Map<String, Object>> out = new ArrayList<>();
		for (Map.Entry<String, List<Item>> group : groups.entrySet()) {
			Map<String, Object> entry = new LinkedHashMap<>();
			List<String> names = new ArrayList<>();
			for (Item item : group.getValue()) {
				names.add(name(item));
			}
			entry.put("items", String.join(" ", names));
			entry.put("lines", List.of(group.getKey().trim().split("\n")));
			out.add(entry);
		}
		return out;
	}

	/** The answers with each of `others` in the setup's cell. */
	private String beside(Item item, Setup setup, List<BlockState> others) {
		surroundings(setup.around);
		look(setup.yaw, setup.pitch);
		sneak(setup.sneak);
		ItemStack stack = new ItemStack(item);
		Block own = Block.byItem(item);
		int[] answers = new int[others.size()];
		BlockPos extra = T.below().north();
		mc.level.setBlock(extra, extra(setup.around), 18);
		for (int i = 0; i < answers.length; i++) {
			BlockState other = others.get(i);
			if (setup.cell < CELLS.length) {
				scene[setup.cell] = other;
			} else {
				mc.level.setBlock(extra, other, 18);
			}
			answers[i] = code(click(stack, own, setup.face, 0.5, 0.5, 0.5));
		}
		mc.level.setBlock(extra, air, 18);
		sneak(false);
		return packed(answers);
	}

	/** These blocks start at a random age. */
	private static boolean randomAge(Block block) {
		String name = name(block);
		return name.equals("kelp") || name.endsWith("_vines");
	}

	/** Each item on every state of its own block, on every face, standing and sneaking. */
	private Map<String, Object> own(List<Item> items, String... around) {
		Map<String, List<Item>> groups = new LinkedHashMap<>();
		for (Item item : items) {
			Block own = Block.byItem(item);
			surroundings(around);
			look(30.0F, 20.0F);
			ItemStack stack = new ItemStack(item);
			StringBuilder lines = new StringBuilder();
			for (BlockState state : own.getStateDefinition().getPossibleStates()) {
				scene[0] = state;
				lines.append(Block.getId(state) - Block.getId(own.getStateDefinition().getPossibleStates().get(0)));
				for (int sneak = 0; sneak < 2; sneak++) {
					sneak(sneak == 1);
					for (Direction face : Direction.values()) {
						for (double y : new double[] {0.25, 0.75}) {
							lines.append(' ').append(code(click(stack, own, face, 0.3, y, 0.3)));
						}
					}
				}
				lines.append('\n');
			}
			sneak(false);
			groups.computeIfAbsent(lines.toString(), k -> new ArrayList<>()).add(item);
		}
		Map<String, Object> out = new LinkedHashMap<>();
		out.put("groups", grouped(groups));
		return out;
	}

	/** A wire placed on stone with each state to the north, east, south and west of it. */
	private Map<String, String> wire(List<BlockState> all) {
		ItemStack stack = new ItemStack(Items.REDSTONE);
		Map<String, String> lines = new LinkedHashMap<>();
		for (Direction side : Direction.Plane.HORIZONTAL) {
			surroundings("d", "stone");
			int[] answers = new int[all.size()];
			for (int i = 0; i < answers.length; i++) {
				scene[NAMES.indexOf(cellName(side))] = all.get(i);
				answers[i] = code(click(stack, Blocks.REDSTONE_WIRE, Direction.UP, 0.5, 0.0, 0.5));
			}
			lines.put(side.getName(), packed(answers));
		}
		return lines;
	}

	/** A chorus plant with every mix of blocks below, above, north, below the northern one and east. */
	private List<String> chorus() {
		ItemStack stack = new ItemStack(Items.CHORUS_PLANT);
		String[] under = {"air", "stone", "end_stone", "chorus_plant"};
		String[] beside = {"air", "stone", "chorus_plant"};
		BlockPos extra = T.below().north();
		List<String> out = new ArrayList<>();
		for (String below : under) {
			for (String above : beside) {
				for (String north : beside) {
					for (String belowNorth : under) {
						for (String east : beside) {
							surroundings("d", below, "u", above, "n", north, "e", east);
							mc.level.setBlock(extra, named(belowNorth), 18);
							out.add(String.join(" ", below, above, north, belowNorth, east) + "|"
									+ click(stack, Blocks.CHORUS_PLANT, Direction.UP, 0.5, 0.5, 0.5));
						}
					}
				}
			}
		}
		mc.level.setBlock(extra, air, 18);
		return out;
	}

	/** A wall and a hanging carpet on stone with every mix of stone beside them and every state above. */
	private Map<String, Object> mixes(List<Item> items, List<BlockState> all) {
		Map<String, Object> out = new LinkedHashMap<>();
		for (Item item : items) {
			if (!List.of("cobblestone_wall", "pale_moss_carpet", "iron_bars").contains(name(item))) {
				continue;
			}
			ItemStack stack = new ItemStack(item);
			Map<String, String> lines = new LinkedHashMap<>();
			for (int mask = 0; mask < 16; mask++) {
				StringBuilder around = new StringBuilder();
				surroundings("d", "stone");
				for (int side = 0; side < 4; side++) {
					if ((mask >> side & 1) != 0) {
						scene[NAMES.indexOf("nswe".charAt(side))] = named("stone");
						around.append("nswe".charAt(side));
					}
				}
				look(0.0F, 60.0F);
				int[] answers = new int[all.size()];
				for (int i = 0; i < answers.length; i++) {
					scene[NAMES.indexOf('u')] = all.get(i);
					answers[i] = code(click(stack, Block.byItem(item), Direction.UP, 0.5, 0.0, 0.5));
				}
				lines.put(around.toString(), packed(answers));
			}
			out.put(name(item), lines);
		}
		log("mixes", out.size());
		return out;
	}

	/** Chests and string beside each state of their own kind, on every side, from every direction. */
	private Map<String, Object> sides(List<Item> items, List<BlockState> all) {
		Map<String, Object> out = new LinkedHashMap<>();
		for (Item item : items) {
			String kind = name(item).endsWith("chest") ? "chest" : name(item).equals("string") ? "tripwire" : null;
			if (kind == null) {
				continue;
			}
			List<BlockState> others = new ArrayList<>();
			List<Integer> ids = new ArrayList<>();
			for (int i = 0; i < all.size(); i++) {
				if (name(all.get(i).getBlock()).contains(kind)) {
					others.add(all.get(i));
					ids.add(i);
				}
			}
			ItemStack stack = new ItemStack(item);
			Map<String, Object> lines = new LinkedHashMap<>();
			lines.put("states", ids);
			for (Direction side : Direction.Plane.HORIZONTAL) {
				for (int turn = 0; turn < 360; turn += 90) {
					for (Direction face : Direction.values()) {
						for (int sneak = 0; sneak < 2; sneak++) {
							surroundings("d", "stone");
							look(turn + 5.0F, 40.0F);
							sneak(sneak == 1);
							int[] answers = new int[others.size()];
							for (int i = 0; i < answers.length; i++) {
								scene[NAMES.indexOf(cellName(side))] = others.get(i);
								answers[i] = code(click(stack, Block.byItem(item), face, 0.5, 0.5, 0.5));
							}
							sneak(false);
							lines.put(side.getName() + " " + turn + " " + face.getName() + " " + sneak,
									packed(answers));
						}
					}
				}
			}
			out.put(name(item), lines);
		}
		log("sides", out.size());
		return out;
	}

	private Map<String, Object> looks(List<Item> items) {
		float[] yaws = new float[16];
		for (int i = 0; i < yaws.length; i++) {
			yaws[i] = i * 22.5F + 5.0F;
		}
		float[] pitches = {-80.0F, -30.0F, 0.0F, 30.0F, 80.0F};
		double[] quarter = {0.25, 0.75};
		double[] middle = {0.5};
		Map<String, List<Item>> groups = new LinkedHashMap<>();
		for (Item item : items) {
			StringBuilder lines = new StringBuilder();
			for (Direction face : Direction.values()) {
				surroundings(cellName(face.getOpposite()), "stone");
				lines.append("one_").append(face.getName()).append('|')
						.append(views(item, face, yaws, pitches, quarter)).append('\n');
				lines.append("click_one_").append(face.getName()).append('|')
						.append(views(item, face, T.relative(face.getOpposite()), yaws, pitches, quarter)).append('\n');
				surroundings("d", "stone", "u", "stone", "n", "stone", "s", "stone", "w", "stone", "e", "stone");
				lines.append("all_").append(face.getName()).append('|')
						.append(views(item, face, yaws, pitches, middle)).append('\n');
				lines.append("click_all_").append(face.getName()).append('|')
						.append(views(item, face, T.relative(face.getOpposite()), yaws, pitches, middle)).append('\n');
				for (Direction wall : Direction.values()) {
					if (wall != face.getOpposite()) {
						surroundings(cellName(wall), "stone");
						lines.append("only_").append(wall.getName()).append('_').append(face.getName()).append('|')
								.append(views(item, face, yaws, pitches, middle)).append('\n');
					}
				}
				surroundings("t", "water", "d", "grass_block", "u", "stone", "n", "stone", "s", "stone", "w", "stone",
						"e", "stone");
				lines.append("water_").append(face.getName()).append('|')
						.append(views(item, face, yaws, pitches, middle)).append('\n');
				surroundings("d", "grass_block");
				lines.append("grass_").append(face.getName()).append('|')
						.append(views(item, face, yaws, pitches, middle)).append('\n');
			}
			groups.computeIfAbsent(lines.toString(), k -> new ArrayList<>()).add(item);
		}
		log("looks", groups.size());
		float[] fineYaws = new float[128];
		for (int i = 0; i < fineYaws.length; i++) {
			fineYaws[i] = i * 2.8125F - 180.0F;
		}
		float[] finePitches = new float[33];
		for (int i = 0; i < finePitches.length; i++) {
			finePitches[i] = i * 5.625F - 90.0F;
		}
		float[] fourYaws = {10.0F, 100.0F, 190.0F, 280.0F};
		double[] ties = {0.0, 0.25, Math.nextDown(6.5) - 6.0, 0.5, Math.nextUp(6.5) - 6.0, 0.75, 1.0};
		Map<String, Object> fine = new LinkedHashMap<>();
		for (List<Item> group : groups.values()) {
			if (fine.size() >= LIMIT) {
				break;
			}
			Map<String, String> lines = new LinkedHashMap<>();
			for (Direction face : Direction.values()) {
				surroundings("d", "stone", "u", "stone", "n", "stone", "s", "stone", "w", "stone", "e", "stone");
				lines.put("angles_" + face.getName(), views(group.get(0), face, fineYaws, finePitches, middle));
				surroundings(cellName(face.getOpposite()), "stone");
				lines.put("ties_" + face.getName(), views(group.get(0), face, fourYaws, new float[] {20.0F}, ties));
				lines.put("click_ties_" + face.getName(), views(group.get(0), face, T.relative(face.getOpposite()),
						fourYaws, new float[] {20.0F}, ties));
			}
			fine.put(name(group.get(0)), lines);
		}
		Map<String, Object> out = new LinkedHashMap<>();
		out.put("yaws", yaws);
		out.put("pitches", pitches);
		out.put("groups", grouped(groups));
		out.put("fine_yaws", fineYaws);
		out.put("fine_pitches", finePitches);
		out.put("tie_yaws", fourYaws);
		out.put("ties", ties);
		out.put("fine", fine);
		return out;
	}

	/** Yaw turns slowest, then pitch, then the two hit coordinates across the face. */
	private String views(Item item, Direction face, float[] yaws, float[] pitches, double[] cursor) {
		return views(item, face, T, yaws, pitches, cursor);
	}

	/** `at` is the target cell itself, or the block behind it whose `face` is clicked. */
	private String views(Item item, Direction face, BlockPos at, float[] yaws, float[] pitches, double[] cursor) {
		int side = at == T ? 1 : -1;
		ItemStack stack = new ItemStack(item);
		Block own = Block.byItem(item);
		int[] answers = new int[yaws.length * pitches.length * cursor.length * cursor.length];
		int next = 0;
		for (float yaw : yaws) {
			for (float pitch : pitches) {
				look(yaw, pitch);
				for (double a : cursor) {
					for (double b : cursor) {
						double x = face.getStepX() != 0 ? (side * face.getStepX() + 1) * 0.5 : a;
						double y = face.getStepY() != 0 ? (side * face.getStepY() + 1) * 0.5 : face.getStepX() != 0 ? a : b;
						double z = face.getStepZ() != 0 ? (side * face.getStepZ() + 1) * 0.5 : b;
						answers[next++] = code(click(stack, own, face, at, x, y, z));
					}
				}
			}
		}
		return packed(answers);
	}

	private static String cellName(Direction direction) {
		return switch (direction) {
			case DOWN -> "d";
			case UP -> "u";
			case NORTH -> "n";
			case SOUTH -> "s";
			case WEST -> "w";
			case EAST -> "e";
		};
	}

	private BlockState extra(String... around) {
		return around.length == 2 && around[0].equals("x") ? named(around[1]) : air;
	}

	private static BlockState named(String block) {
		return BuiltInRegistries.BLOCK.getValue(Identifier.parse("minecraft:" + block)).defaultBlockState();
	}

	private void surroundings(String... around) {
		java.util.Arrays.fill(scene, air);
		for (int i = 0; i < around.length; i += 2) {
			if (around[i].equals("x")) {
				continue;
			}
			scene[NAMES.indexOf(around[i])] = named(around[i + 1]);
		}
	}

	private void look(float yaw, float pitch) {
		player.setYRot(yaw);
		player.setXRot(pitch);
		player.yRotO = yaw;
		player.xRotO = pitch;
	}

	private void sneak(boolean sneak) {
		player.setShiftKeyDown(sneak);
		player.input.keyPresses = new Input(false, false, false, false, false, sneak, false);
		if (player.isSecondaryUseActive() != sneak) {
			throw new IllegalStateException("cannot set the sneak key");
		}
	}

	private int code(String answer) {
		return codes.computeIfAbsent(answer, k -> codes.size());
	}

	/** "the most common answer|answer index-index,index;answer index": the entries by their answer. */
	private static String packed(int[] answers) {
		Map<Integer, StringBuilder> ranges = new LinkedHashMap<>();
		Map<Integer, Integer> counts = new LinkedHashMap<>();
		for (int from = 0; from < answers.length;) {
			int to = from;
			while (to + 1 < answers.length && answers[to + 1] == answers[from]) {
				to++;
			}
			StringBuilder line = ranges.computeIfAbsent(answers[from], k -> new StringBuilder());
			line.append(line.isEmpty() ? "" : ",").append(from);
			if (to > from) {
				line.append('-').append(to);
			}
			counts.merge(answers[from], to - from + 1, Integer::sum);
			from = to + 1;
		}
		int common = -1;
		for (Map.Entry<Integer, Integer> count : counts.entrySet()) {
			if (common < 0 || count.getValue() > counts.get(common)) {
				common = count.getKey();
			}
		}
		StringBuilder out = new StringBuilder().append(common).append('|');
		for (Map.Entry<Integer, StringBuilder> range : ranges.entrySet()) {
			if (range.getKey() != common) {
				out.append(range.getKey()).append(' ').append(range.getValue()).append(';');
			}
		}
		return out.toString();
	}

	private void clear() {
		java.util.Arrays.fill(scene, air);
		restore();
	}

	private void restore() {
		for (int i = 0; i < CELLS.length; i++) {
			if (live[i] != scene[i]) {
				mc.level.setBlock(CELLS[i], scene[i], 18);
				live[i] = scene[i];
			}
		}
	}

	private String click(ItemStack stack, Block own, Direction face, double x, double y, double z) {
		return click(stack, own, face, T, x, y, z);
	}

	private String click(ItemStack stack, Block own, Direction face, BlockPos at, double x, double y, double z) {
		restore();
		StringBuilder out = new StringBuilder(use(stack, face, at, x, y, z));
		for (int i = 0; i < CELLS.length; i++) {
			BlockState now = mc.level.getBlockState(CELLS[i]);
			if (now != scene[i]) {
				out.append(' ').append(NAMES.charAt(i)).append(':');
				if (now.getBlock() != scene[i].getBlock()) {
					out.append(own(now.getBlock(), own));
				}
				String text = text(now);
				int bracket = text.indexOf('[');
				if (bracket >= 0) {
					String properties = text.substring(bracket);
					out.append(randomAge(now.getBlock()) ? properties.replaceAll("age=\\d+", "age=?") : properties);
				}
			}
			live[i] = now;
		}
		return out.toString();
	}

	/** The click itself, answered with S, SS, C, F, P or E. */
	private String use(ItemStack stack, Direction face, BlockPos at, double x, double y, double z) {
		player.setItemInHand(InteractionHand.MAIN_HAND, stack.copy());
		StringBuilder out = new StringBuilder();
		try {
			InteractionResult result = ((MultiPlayerGameModeAccessor) mc.gameMode).makoUseOn(player,
					InteractionHand.MAIN_HAND,
					new BlockHitResult(new Vec3(T.getX() + x, T.getY() + y, T.getZ() + z), face, at, false));
			if (result instanceof InteractionResult.Success success) {
				out.append(switch (success.swingSource()) {
					case CLIENT -> "S";
					case SERVER -> "SS";
					case NONE -> "C";
				});
			} else {
				out.append(result instanceof InteractionResult.Fail ? "F" : "P");
			}
		} catch (RuntimeException e) {
			out.append("E");
		}
		if (player.hasContainerOpen() || mc.screen != null) {
			mc.setScreen(null);
		}
		return out.toString();
	}

	private static String own(Block block, Block own) {
		if (block == own) {
			return "*";
		}
		String name = name(block);
		return name.contains("wall_") && name.replace("wall_", "").equals(name(own)) ? "*wall" : name;
	}

	private static String text(BlockState state) {
		String text = state.toString();
		int bracket = text.indexOf('[');
		return name(state.getBlock()) + (bracket < 0 ? "" : text.substring(bracket));
	}

	private static String name(Block block) {
		return BuiltInRegistries.BLOCK.getKey(block).getPath();
	}

	private static String name(Item item) {
		return BuiltInRegistries.ITEM.getKey(item).getPath();
	}
}
