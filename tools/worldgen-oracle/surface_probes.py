"""Data packs for the surface rules, one question each (used by oracle.py as extra stages).

Every pack pins one biome (SP_PILLARS_BIOME has two), switches aquifers, veins, carvers and features off, and replaces the
whole surface rule by one condition that places MARK, so the region files show the answer directly.
Only ids and field names of the jar's own JSON are used here; no game data is stored.
"""

MARK = "minecraft:white_wool"
NOISE = "data/minecraft/worldgen/noise/"


def block(name):
    return {"type": "minecraft:block", "result_state": {"Name": name}}


def when(condition, **fields):
    return {
        "type": "minecraft:condition",
        "if_true": {"type": f"minecraft:{condition}", **fields},
        "then_run": block(MARK),
    }


def line(zero, per_block=0.01, low=-64, high=320):
    """A density that falls by `per_block` and is 0 at height `zero`."""
    return {
        "type": "minecraft:y_clamped_gradient",
        "from_y": low,
        "to_y": high,
        "from_value": (zero - low) * per_block,
        "to_value": (zero - high) * per_block,
    }


def waves(noise, xz_scale, factor, base):
    return {
        "type": "minecraft:add",
        "argument1": base,
        "argument2": {
            "type": "minecraft:mul",
            "argument1": factor,
            "argument2": {
                "type": "minecraft:noise",
                "noise": noise,
                "xz_scale": xz_scale,
                "y_scale": 0.0,
            },
        },
    }


def top(density, upper, cell):
    return {
        "type": "minecraft:find_top_surface",
        "density": density,
        "upper_bound": upper,
        "lower_bound": -64,
        "cell_height": cell,
    }


SOLID = 1.0
VANILLA = None
PRELIMINARY = when("above_preliminary_surface")
FLOOR = {
    "surface_type": "floor",
    "offset": 0,
    "add_surface_depth": False,
    "secondary_depth_range": 0,
}


def rule(condition, **fields):
    return {"rule": when(condition, **fields)}


def level(value, density=SOLID):
    return {"density": density, "level": value, "rule": PRELIMINARY}


def bands(**noises):
    return {"density": SOLID, "rule": {"type": "minecraft:bandlands"}, "noises": noises}


def pillars(height, **noises):
    return {"density": line(height + 0.5), "biome": "minecraft:eroded_badlands", "noises": noises}


def two_floors(upper, lower, border):
    """Two biomes, one above the other, that meet near height `border`. The other climate values
    fit both, and the cells stay clear of the gap between the two, so there are no ties."""

    def entry(biome, depth):
        rest = ("temperature", "humidity", "continentalness", "erosion", "weirdness")
        parameters = {**dict.fromkeys(rest, [-2.0, 2.0]), "depth": depth, "offset": 0.0}
        return {"biome": f"minecraft:{biome}", "parameters": parameters}

    return {
        "depth": line(border, per_block=-0.01),
        "biomes": [entry(upper, [0.0, 2.0]), entry(lower, [-2.0, -0.01])],
    }


def noise(first, *amplitudes):
    return {"firstOctave": first, "amplitudes": list(amplitudes)}


OFF = noise(-3, 0.0)


def layers(*ranges):
    """Solid in each of the given height ranges (both ends included), empty elsewhere."""
    density = -1.0
    for low, high in ranges:
        density = {
            "type": "minecraft:range_choice",
            "input": line(0.0, per_block=-1.0),
            "min_inclusive": low - 0.5,
            "max_exclusive": high + 0.5,
            "when_in_range": 1.0,
            "when_out_of_range": density,
        }
    return density


PROBES = {
    # Preliminary surface: the margin, the rounding, the sample grid, the vanilla level itself.
    "SP_LEVEL_100": level(100.0),
    "SP_LEVEL_FRACTION": level(100.7),
    "SP_LEVEL_NEGATIVE": level(-10.3),
    "SP_LEVEL_WAVES": level(waves("minecraft:surface", 16.0, 60.0, 100.0)),
    "SP_LEVEL_VANILLA": level(VANILLA),
    # find_top_surface alone: the grid it steps on, the bounds, no surface, only surface.
    "SP_TOP_CELL8": level(top(line(100.3), 203.7, 8)),
    "SP_TOP_CELL5": level(top(line(100.3), 203.7, 5)),
    "SP_TOP_NONE": level(top(-1.0, 203.7, 8)),
    "SP_TOP_ALL": level(top(1.0, 203.7, 8)),
    # Column values.
    "SP_DEPTH": {
        "density": line(200.5),
        **rule("stone_depth", **{**FLOOR, "offset": 20, "add_surface_depth": True}),
    },
    "SP_SECONDARY": {
        "density": line(200.5),
        **rule("stone_depth", **{**FLOOR, "secondary_depth_range": 100}),
    },
    # The same with a noise three times as strong, for values below -1.
    "SP_SECONDARY_STRONG": {
        "density": line(200.5),
        "noises": {"surface_secondary": noise(-6, 3.0, 3.0, 3.0)},
        **rule("stone_depth", **{**FLOOR, "offset": 60, "secondary_depth_range": 100}),
    },
    "SP_HOLE": {"density": line(200.5), **rule("hole")},
    # The same with a surface noise three times as strong, for depths below 0.
    "SP_HOLE_STRONG": {
        "density": line(200.5),
        "noises": {"surface": noise(-6, 3.0, 3.0, 3.0)},
        **rule("hole"),
    },
    "SP_Y_ABOVE": {
        "density": line(200.5),
        **rule(
            "y_above",
            anchor={"absolute": 100},
            surface_depth_multiplier=0,
            add_stone_depth=False,
        ),
    },
    "SP_Y_ABOVE_MULTIPLIER": {
        "density": line(200.5),
        **rule(
            "y_above",
            anchor={"absolute": 100},
            surface_depth_multiplier=3,
            add_stone_depth=False,
        ),
    },
    # Conditions that read the terrain: vanilla shape.
    "SP_STEEP": rule("steep"),
    "SP_FLOOR": rule("stone_depth", **{**FLOOR, "offset": 2}),
    "SP_CEILING": rule("stone_depth", **{**FLOOR, "offset": 2, "surface_type": "ceiling"}),
    "SP_WATER": rule("water", offset=0, surface_depth_multiplier=0, add_stone_depth=False),
    "SP_WATER_DEPTH": rule("water", offset=-3, surface_depth_multiplier=0, add_stone_depth=True),
    "SP_WATER_MULTIPLIER": rule(
        "water", offset=-1, surface_depth_multiplier=-2, add_stone_depth=False
    ),
    "SP_Y_ABOVE_DEPTH": rule(
        "y_above", anchor={"absolute": 64}, surface_depth_multiplier=-2, add_stone_depth=True
    ),
    # Terracotta bands: as they are, without their offset noise, and with a slow and strong one.
    "SP_BANDS": bands(),
    "SP_BANDS_PLAIN": bands(clay_bands_offset=OFF),
    "SP_BANDS_SLOPE": bands(clay_bands_offset=noise(-8, 20.0)),
    # Pillars: as they are at four heights, then without one of the three noises.
    "SP_PILLARS_50": pillars(50),
    "SP_PILLARS_70": pillars(70),
    "SP_PILLARS_90": pillars(90),
    "SP_PILLARS_130": pillars(130),
    # Ground at sea level, then ground with a slab above it: with air and with water between.
    "SP_PILLARS_62": pillars(62),
    "SP_PILLARS_GAPS": {**pillars(0), "density": layers((-64, 66), (73, 76), (83, 86))},
    "SP_PILLARS_WET": {**pillars(0), "density": layers((-64, 40), (51, 60), (76, 80))},
    # Flat ground is steep only if the pillars are already there.
    "SP_PILLARS_STEEP": {**pillars(70), **rule("steep")},
    # Eroded badlands begin near the ground: which block's biome decides about the pillar?
    "SP_PILLARS_BIOME": {**pillars(71), **two_floors("eroded_badlands", "plains", 70)},
    "SP_PILLARS_NO_SURFACE": pillars(70, badlands_surface=OFF),
    "SP_PILLARS_NO_PILLAR": pillars(70, badlands_pillar=OFF),
    "SP_PILLARS_NO_ROOF": pillars(70, badlands_pillar_roof=OFF),
}


def apply(stage, settings, files):
    """Changes the noise settings for one probe and returns the biome source of its world."""
    probe = PROBES[stage]
    router = settings["noise_router"]
    for key, name in (("density", "final_density"), ("level", "preliminary_surface_level"), ("depth", "depth")):
        if probe.get(key) is not None:
            router[name] = probe[key]
    if "rule" in probe:
        settings["surface_rule"] = probe["rule"]
    for name, value in probe.get("noises", {}).items():
        files[f"{NOISE}{name}.json"] = value
    if "biomes" in probe:
        return {"type": "minecraft:multi_noise", "biomes": probe["biomes"]}
    return {"type": "minecraft:fixed", "biome": probe.get("biome", "minecraft:plains")}
