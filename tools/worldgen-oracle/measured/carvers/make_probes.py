#!/usr/bin/env python3
"""Writes the probe files in probes/. Field names are those of the carver definition format."""
import json, os

HERE = os.path.dirname(os.path.abspath(__file__))
# Vanilla-like numbers, each one only the base that a probe moves.
ALL_AIR = {"absolute": -200}


def uniform(low, high):
    return {"type": "minecraft:uniform", "min_inclusive": low, "max_exclusive": high}


def height(low, high):
    return {"type": "minecraft:uniform", "min_inclusive": {"absolute": low}, "max_inclusive": {"absolute": high}}


def canyon(p=1.0, y=None, ys=1.0, rot=0.0, df=1.0, th=2.0, hrf=1.0, vdf=1.0, vcf=0.0, ws=1, lava=None, rep="#minecraft:overworld_carver_replaceables", **more):
    config = {
        "probability": p,
        "y": y or {"absolute": 100},
        "yScale": ys,
        "lava_level": lava or ALL_AIR,
        "replaceable": rep,
        "vertical_rotation": rot,
        "shape": {
            "distance_factor": df,
            "thickness": th,
            "width_smoothness": ws,
            "horizontal_radius_factor": hrf,
            "vertical_radius_default_factor": vdf,
            "vertical_radius_center_factor": vcf,
        },
    }
    config.update(more)
    return {"type": "minecraft:canyon", "config": config}


def dim(*carvers, **more):
    return dict({"carvers": list(carvers)}, **more)


def save(name, dims):
    with open(os.path.join(HERE, "probes", name + ".json"), "w", newline="\n") as f:
        json.dump({"dims": dims}, f, indent=1)
        f.write("\n")


def first():
    """R0, C1 and the smallest sizes that leave a mark."""
    wide = dict(ys=3.0, rot=uniform(-0.125, 0.125), df=uniform(0.75, 1.0), hrf=uniform(0.75, 1.0), ws=3,
                th={"type": "minecraft:trapezoid", "min": 0.0, "max": 6.0, "plateau": 2.0}, y=height(10, 67))
    dims = {"r0a": dim(canyon(p=0.05, **wide)), "r0b": dim(canyon(p=0.05, **wide))}
    for i, df in enumerate((0.0, 0.02, 0.1)):
        for j, th in enumerate((0.0, 1.0, 2.0)):
            dims[f"tiny{i}{j}"] = dim(canyon(df=df, th=th))
    for i, p in enumerate((0.01, 0.03, 0.1, 0.3, 0.6, 0.9)):
        dims[f"p{i}"] = dim(canyon(p=p, df=0.02, th=1.0))
    save("first", dims)


def heights():
    """C3: the height drawn from ranges of different size, everything else fixed."""
    dims = {}
    for n in (384, 383, 379, 373, 256, 367):
        dims[f"a{n}"] = dim(canyon(df=0.02, th=1.0, y=height(-64, -65 + n)))
        dims[f"b{n}"] = dim(canyon(df=0.1, th=2.0, y=height(-64, -65 + n)))
    save("heights", dims)


def fields():
    """C5 and C6: long single paths, one field moved at a time."""
    base = dict(p=0.01)
    moves = {
        "th": (0.0, 1.0, 4.0, 8.0), "df": (0.25, 0.5, 2.0), "rot": (0.125, 0.5, 1.0, -0.5), "ys": (0.5, 2.0, 3.0, 6.0),
        "hrf": (0.5, 0.75, 2.0), "vdf": (0.5, 2.0), "vcf": (1.0, 4.0), "ws": (2, 3, 16, 100),
    }
    dims = {"base": dim(canyon(**base), radius=16)}
    for field, values in moves.items():
        for i, v in enumerate(values):
            dims[f"{field}{i}"] = dim(canyon(**dict(base, **{field: v})), radius=16)
    save("fields", dims)


# (entries of the list, heights in each): the numbers of entries share few factors, the heights none.
LISTS = ((19, 97), (17, 103), (16, 109), (13, 128), (11, 127), (9, 113), (7, 107), (5, 101))
LOW = -1000


def listed(k, m):
    """A weighted list of k equal entries, each a uniform height over m values, 6 blocks apart."""
    return {
        "type": "minecraft:weighted_list",
        "distribution": [
            {"data": height(LOW + i * (m + 6), LOW + i * (m + 6) + m - 1), "weight": 1} for i in range(k)
        ],
    }


def states(name, center=(0, 0)):
    """C3: two height draws in a row, to know the whole state of the generator."""
    save(name, {f"s{k}_{m}": dim(canyon(df=0.02, th=1.0, y=listed(k, m)), range=[-1024, 2048], center=list(center)) for k, m in LISTS})


def places():
    """C2: the place in the list. The other entries are canyons that never start, or always start at y 300."""
    never, always = canyon(p=0.0), canyon(df=0.02, th=1.0, y={"absolute": 300})
    dims = {}
    for n in (256, 211, 223, 227, 229, 233):
        a = canyon(df=0.02, th=1.0, y=height(-64, -65 + n))
        for name, before in (("one", []), ("two", [never]), ("three", [never, never]), ("after", [always]), ("four", [never, always, never])):
            dims[f"{name}{n}"] = dim(*before, a)
        dims[f"first{n}"] = dim(a, always)
    save("places", dims)


def providers():
    """C4: other kinds of height."""
    ends = {"min_inclusive": {"absolute": -64}, "max_inclusive": {"absolute": 319}}
    dims = {}
    for i, v in enumerate((0, 50, 101)):
        dims[f"trapezoid{i}"] = dim(canyon(df=0.02, th=1.0, y=dict(ends, type="minecraft:trapezoid", plateau=v)))
    for i, v in enumerate((1, 10, 100)):
        for kind in ("biased_to_bottom", "very_biased_to_bottom"):
            dims[f"{kind}{i}"] = dim(canyon(df=0.02, th=1.0, y=dict(ends, type="minecraft:" + kind, inner=v)))
    save("providers", dims)


def growth():
    """C5: the same paths, a little longer each time."""
    base = dict(p=0.1, th=1.0, ws=1000)
    save("growth", {f"df{i:02}": dim(canyon(**base, df=i / 100)) for i in range(1, 25)})


def discs():
    """C6: the shortest path, one size or shape field moved at a time."""
    base = dict(p=0.08, df=0.01, th=1.0, ws=1000, hrf=3.0, ys=1.0)
    moves = {
        "df": (0.02,), "th": (0.0, 0.5, 2.0, 4.0, 8.0), "hrf": (1.0, 2.0, 5.0, 8.0), "ys": (0.5, 2.0, 4.0, 8.0),
        "vdf": (0.5, 2.0, 4.0, 8.0), "vcf": (1.0, 2.0, 4.0), "ws": (1, 2, 3, 5), "rot": (0.5, 1.0, 1.5, -1.0),
    }
    dims = {"base": dim(canyon(**base), radius=12)}
    for field, values in moves.items():
        for i, v in enumerate(values):
            dims[f"{field}{i}"] = dim(canyon(**dict(base, **{field: v})), radius=12)
    save("discs", dims)


def single():
    """C6: many single sections, to compare their sizes with the draws."""
    base = dict(p=0.2, df=0.01, th=1.0, hrf=4.0)
    save("single", {
        "flat": dim(canyon(**base, ws=1000, ys=1.0), radius=24),
        "tall": dim(canyon(**base, ws=1000, ys=4.0), radius=24),
        "layers": dim(canyon(**base, ws=1, ys=8.0), radius=24),
        "layers3": dim(canyon(**base, ws=3, ys=8.0), radius=24),
    })


def sections():
    """C5: two to six sections; the starts whose other sections are left out show one section alone."""
    base = dict(p=0.3, hrf=4.0, ws=1000, ys=2.0)
    dims = {f"n{i}": dim(canyon(**base, df=i / 100, th=1.0), radius=24) for i in range(2, 7)}
    dims.update({f"rot{i}": dim(canyon(**base, df=i / 100, th=1.0, rot=0.5), radius=24) for i in range(1, 5)})
    dims.update({f"th{i}": dim(canyon(**base, df=i / 100, th=4.0, vcf=2.0), radius=24) for i in range(2, 5)})
    save("sections", dims)


def reach():
    """C5: a section far wider than the chunks that are cut for it."""
    dims = {}
    for i, df in enumerate((0.01, 0.03, 0.1, 0.25)):
        for th in (0, 4, 12):
            dims[f"r{i}_{th}"] = dim(canyon(p=0.004, df=df, th=float(th), hrf=40.0, ws=1000), radius=20)
    save("reach", dims)


def order():
    """Which field that draws a number draws it where."""
    base = dict(p=0.3, df=0.03, th=1.0, hrf=3.0, ys=2.0, ws=1000)
    thick = {"type": "minecraft:trapezoid", "min": 0.0, "max": 6.0, "plateau": 2.0}
    moves = {
        "none": {}, "rot": {"rot": uniform(-0.5, 0.5)}, "df": {"df": uniform(0.01, 0.06)}, "th": {"th": uniform(0.0, 6.0)},
        "trapezoid": {"th": thick}, "hrf": {"hrf": uniform(1.0, 6.0)}, "ys": {"ys": uniform(1.0, 5.0)},
    }
    everything = {k: v for move in moves.values() for k, v in move.items()}
    dims = {name: dim(canyon(**dict(base, **move)), radius=16) for name, move in moves.items()}
    dims["all"] = dim(canyon(**dict(base, **everything)), radius=16)
    save("order", dims)


def above(y, rule):
    return {"type": "minecraft:condition", "if_true": {"type": "minecraft:y_above", "anchor": {"absolute": y}, "surface_depth_multiplier": 0, "add_stone_depth": False}, "then_run": rule}


def block(name, **props):
    state = {"Name": "minecraft:" + name}
    if props:
        state["Properties"] = props
    return {"type": "minecraft:block", "result_state": state}


BANDS = (
    "stone", "deepslate", "dirt", "grass_block", "podzol", "mycelium", "coarse_dirt", "sand", "red_sand", "gravel", "sandstone", "red_sandstone",
    "terracotta", "white_terracotta", "granite", "tuff", "calcite", "packed_ice", "ice", "snow_block", "powder_snow", "iron_ore", "raw_iron_block",
    "deepslate_copper_ore", "obsidian", "bedrock", "oak_log", "moss_block", "clay", "blackstone", "netherrack", "end_stone", "smooth_basalt", "amethyst_block",
)


def contents():
    """C7: what is cut, what fills it, and the edges of the world."""
    wide = dict(p=0.02, df=0.3, th=4.0, hrf=1.0, ws=3)
    bands = {"type": "minecraft:sequence", "sequence": [above(60 + 2 * i, block(b)) for i, b in reversed(list(enumerate(BANDS)))]}
    dims = {"bands": dim(canyon(**dict(wide, p=0.03, ys=16.0), y={"absolute": 94}), radius=6, settings={"surface_rule": bands})}
    for name, level in (("lava95", {"absolute": 95}), ("lava100", {"absolute": 100}), ("lava101", {"absolute": 101}), ("lavabottom", {"above_bottom": 160}), ("lavatop", {"below_top": 220})):
        dims[name] = dim(canyon(**wide, ys=3.0, lava=level))
    for y in (-64, -63, -61, -56, 312, 317, 318, 319):
        dims[f"edge{y}".replace("-", "m")] = dim(canyon(**wide, ys=3.0, y={"absolute": y}))
    flat = {"type": "minecraft:y_clamped_gradient", "from_y": 0, "to_y": 200, "from_value": 1.0, "to_value": -1.0}
    top = {"type": "minecraft:sequence", "sequence": [
        {"type": "minecraft:condition", "if_true": {"type": "minecraft:stone_depth", "offset": 0, "add_surface_depth": False, "secondary_depth_range": 0, "surface_type": "floor"}, "then_run": block("grass_block")},
        {"type": "minecraft:condition", "if_true": {"type": "minecraft:stone_depth", "offset": 3, "add_surface_depth": False, "secondary_depth_range": 0, "surface_type": "floor"}, "then_run": block("dirt")},
    ]}
    for name, sea, aquifers, rule in (("land", -64, False, top), ("sea", 110, False, top), ("landaq", -64, True, top), ("seaaq", 110, True, top)):
        dims[name] = dim(canyon(**wide, ys=3.0, y={"absolute": 96}), density=flat, settings={"sea_level": sea, "aquifers_enabled": aquifers, "surface_rule": rule}, radius=6)
    for name, sea, aquifers in (("solidsea", 110, False), ("solidaq", 110, True), ("solidaqlow", -64, True)):
        dims[name] = dim(canyon(**wide, ys=3.0), settings={"sea_level": sea, "aquifers_enabled": aquifers})
    save("contents", dims)


def border():
    """C9: two biomes with a canyon at another height each."""
    low, high = canyon(p=0.1, df=0.1, th=2.0, y={"absolute": 50}), canyon(p=0.1, df=0.1, th=2.0, y={"absolute": 150})
    both = {"cool": [low], "warm": [high]}

    def climate(noise):
        zero = [0.0, 0.0]
        rest = {k: zero for k in ("humidity", "continentalness", "erosion", "weirdness", "depth")}
        return {
            "biomes": both, "radius": 16, "settings": {"noise_router_temperature": noise},
            "source": {"type": "minecraft:multi_noise", "biomes": [
                {"biome": "mako:cool", "parameters": dict(rest, temperature=[-2.0, 0.0], offset=0.0)},
                {"biome": "mako:warm", "parameters": dict(rest, temperature=[0.0, 2.0], offset=0.0)},
            ]},
        }

    dims = {
        "board": {"biomes": both, "radius": 16, "source": {"type": "minecraft:checkerboard", "biomes": ["mako:cool", "mako:warm"], "scale": 2}},
        "noise": climate({"type": "minecraft:noise", "noise": "minecraft:temperature", "xz_scale": 8.0, "y_scale": 0.0}),
    }
    for y in (-60, -40, 0, 40, 64, 120, 200, 300):
        dims[f"level{y}".replace("-", "m")] = climate({"type": "minecraft:y_clamped_gradient", "from_y": y - 8, "to_y": y + 8, "from_value": -1.0, "to_value": 1.0})
    save("border", dims)


def check():
    """The last check. Not to be opened before all rules are written down."""
    thick = {"type": "minecraft:trapezoid", "min": 0.0, "max": 6.0, "plateau": 2.0}
    vanilla = dict(ys=3.0, rot=uniform(-0.125, 0.125), df=uniform(0.75, 1.0), hrf=uniform(0.75, 1.0), th=thick, ws=3, y=height(10, 67), lava={"above_bottom": 8})
    strange = dict(ys=uniform(0.5, 5.0), rot=uniform(-0.9, 0.7), df=uniform(0.2, 1.3), hrf=uniform(0.3, 2.5), th=uniform(1.0, 9.0), vdf=1.4, vcf=1.7, ws=5, y=height(-50, 290), lava={"absolute": 31})
    save("check", {
        "vanilla": dim(canyon(p=0.01, **vanilla), radius=16),
        "often": dim(canyon(p=0.05, **vanilla), radius=12),
        "strange": dim(canyon(p=0.03, **strange), radius=12),
    })


def skin():
    """C7: the block under a cut top block, for tops, grounds and rules that differ."""
    thin = dict(p=0.08, df=0.25, th=0.5, hrf=2.0, ws=1, ys=0.6, rot=0.0)
    flat = {"type": "minecraft:y_clamped_gradient", "from_y": 0, "to_y": 200, "from_value": 1.0, "to_value": -1.0}

    def floor(offset, rule):
        return {"type": "minecraft:condition", "if_true": {"type": "minecraft:stone_depth", "offset": offset, "add_surface_depth": False, "secondary_depth_range": 0, "surface_type": "floor"}, "then_run": rule}

    def seq(*rules):
        return {"type": "minecraft:sequence", "sequence": list(rules)}

    def water(offset, rule):
        return {"type": "minecraft:condition", "if_true": {"type": "minecraft:water", "offset": offset, "surface_depth_multiplier": 0, "add_stone_depth": False}, "then_run": rule}

    grass, dirt = block("grass_block"), block("dirt")
    rules = {
        "marker": seq(floor(0, seq(above(99, grass), block("gold_block"))), floor(3, dirt)),
        "byheight": seq(floor(0, seq(above(99, grass), above(98, block("gold_block")), above(97, block("iron_block")), block("diamond_block"))), floor(3, dirt)),
        "mycelium": seq(floor(0, block("mycelium")), floor(3, dirt)),
        "podzol": seq(floor(0, block("podzol")), floor(3, dirt)),
        "coarse": seq(floor(0, grass), floor(3, block("coarse_dirt"))),
        "grass2": seq(floor(1, grass), floor(3, dirt)),
        "buried": seq(floor(0, block("stone")), floor(1, grass), floor(4, dirt)),
        "depth": seq(floor(0, seq(above(99, grass), block("gold_block"))), {"type": "minecraft:condition", "if_true": {"type": "minecraft:stone_depth", "offset": 0, "add_surface_depth": False, "secondary_depth_range": 0, "surface_type": "ceiling"}, "then_run": block("emerald_block")}, floor(3, dirt)),
        "nothing": seq(above(99, grass), floor(3, dirt)),
    }
    dims = {}
    for name, rule in rules.items():
        for i, y in enumerate((99, 97)):
            dims[f"{name}{i}"] = dim(canyon(**thin, y={"absolute": y}), density=flat, settings={"surface_rule": rule}, radius=8)
    wet = seq(floor(0, seq(above(99, grass), water(-1, block("gold_block")), water(0, block("iron_block")), block("diamond_block"))), floor(3, dirt))
    for name, sea in (("wet110", 110), ("wet99", 99), ("wet98", 98), ("dry", -64)):
        dims[name] = dim(canyon(**thin, y={"absolute": 98}), density=flat, settings={"surface_rule": wet, "sea_level": sea}, radius=8)
        dims[name + "lava"] = dim(canyon(**thin, y={"absolute": 98}, lava={"absolute": 98}), density=flat, settings={"surface_rule": wet, "sea_level": sea}, radius=8)
    save("skin", dims)


def skin2():
    """C7: what the surface rule is told about the block under a cut: water above it, and its distance to the floor and the ceiling."""
    thin = dict(p=0.08, df=0.25, th=0.5, hrf=2.0, ws=1, ys=0.6, rot=0.0)
    flat = {"type": "minecraft:y_clamped_gradient", "from_y": 0, "to_y": 200, "from_value": 1.0, "to_value": -1.0}

    def depth(side, offset, rule):
        return {"type": "minecraft:condition", "if_true": {"type": "minecraft:stone_depth", "offset": offset, "add_surface_depth": False, "secondary_depth_range": 0, "surface_type": side}, "then_run": rule}

    def water(offset, rule):
        return {"type": "minecraft:condition", "if_true": {"type": "minecraft:water", "offset": offset, "surface_depth_multiplier": 0, "add_stone_depth": False}, "then_run": rule}

    def seq(*rules):
        return {"type": "minecraft:sequence", "sequence": list(rules)}

    marks = [block(b) for b in ("gold_block", "iron_block", "diamond_block", "emerald_block", "lapis_block")]
    ground = lambda *under: seq(above(99, block("grass_block")), depth("floor", 0, seq(*under)), depth("floor", 3, block("dirt")))
    wet = ground(water(1, marks[4]), water(0, marks[0]), water(-1, marks[1]), water(-2, marks[2]), marks[3])
    ceiling = ground(depth("ceiling", 0, marks[0]), depth("ceiling", 1, marks[1]), depth("ceiling", 3, marks[2]), marks[3])
    dims = {"ceiling": dim(canyon(**thin, y={"absolute": 98}), density=flat, settings={"surface_rule": ceiling}, radius=8)}
    for name, sea in (("wet110", 110), ("wet99", 99), ("wet98", 98), ("dry", -64)):
        for more, lava in (("", -200), ("lava", 98)):
            dims[name + more] = dim(canyon(**thin, y={"absolute": 98}, lava={"absolute": lava}), density=flat, settings={"surface_rule": wet, "sea_level": sea}, radius=8)
    save("skin2", dims)


def edges():
    """C7: the edges of worlds of other heights, and the height at which the biome is asked."""
    wide = dict(p=0.02, df=0.3, th=4.0, hrf=1.0, ws=3, ys=6.0)
    dims = {}
    for name, low, size in (("flat", 0, 128), ("deep", -128, 256), ("high", 64, 512)):
        for end, y in (("low", low), ("top", low + size - 1)):
            dims[name + end] = dim(canyon(**wide, y={"absolute": y}), range=[low, size])
    low, high = canyon(p=0.1, df=0.1, th=2.0, y={"absolute": 50}), canyon(p=0.1, df=0.1, th=2.0, y={"absolute": 150})
    zero = [0.0, 0.0]
    rest = {k: zero for k in ("humidity", "continentalness", "erosion", "weirdness", "depth")}
    for y in (-14, -10, -6, -2, 2, 6, 10, 14):
        dims[f"biome{y}".replace("-", "m")] = {
            "biomes": {"cool": [low], "warm": [high]}, "radius": 8,
            "settings": {"noise_router_temperature": {"type": "minecraft:y_clamped_gradient", "from_y": y - 1, "to_y": y + 1, "from_value": -1.0, "to_value": 1.0}},
            "source": {"type": "minecraft:multi_noise", "biomes": [
                {"biome": "mako:cool", "parameters": dict(rest, temperature=[-2.0, -0.01], offset=0.0)},
                {"biome": "mako:warm", "parameters": dict(rest, temperature=[0.01, 2.0], offset=0.0)},
            ]},
        }
    save("edges", dims)


def cave(p=1.0, y=None, ys=0.5, hr=1.0, vr=1.0, fl=-1.0, lava=None, rep="#minecraft:overworld_carver_replaceables", kind="cave"):
    return {
        "type": "minecraft:" + kind,
        "config": {
            "probability": p, "y": y or {"absolute": 100}, "yScale": ys, "lava_level": lava or ALL_AIR, "replaceable": rep,
            "horizontal_radius_multiplier": hr, "vertical_radius_multiplier": vr, "floor_level": fl,
        },
    }


# A world of 1024 blocks: shapes of one chunk lie at heights of their own.
TALL = [-512, 1024]
CAVE_LOW = -500


def cave_first():
    """R0, C1 and C8 for caves."""
    spread = height(CAVE_LOW, CAVE_LOW + 999)
    dims = {"r0a": dim(cave(p=0.05, y=spread), range=TALL, radius=16), "r0b": dim(cave(p=0.05, y=spread), range=TALL, radius=16)}
    for i, p in enumerate((0.01, 0.03, 0.1, 0.3, 0.6)):
        dims[f"p{i}"] = dim(cave(p=p, y=spread), range=TALL, radius=8)
    dims["every"] = dim(cave(p=1.0, y=spread), range=TALL, radius=8)
    save("cave_first", dims)


def cave_states():
    """C3: the height of each shape drawn from ranges that share no factor."""
    save("cave_states", {f"m{n}": dim(cave(p=0.05, y=height(CAVE_LOW, CAVE_LOW + n - 1)), range=TALL, radius=16) for n in (512, 1000, 997, 991, 983, 977)})


def cave_fields():
    """C5 and C6: one field moved at a time."""
    base = dict(p=0.03, y=height(CAVE_LOW, CAVE_LOW + 999))
    moves = {"fl": (-0.7, -0.4, 0.0, 0.5), "ys": (0.1, 1.0, 2.0), "hr": (0.5, 2.0, 4.0), "vr": (0.5, 2.0, 4.0)}
    dims = {"base": dim(cave(**base), range=TALL, radius=16)}
    for field, values in moves.items():
        for i, v in enumerate(values):
            dims[f"{field}{i}"] = dim(cave(**dict(base, **{field: v})), range=TALL, radius=16)
    save("cave_fields", dims)


if __name__ == "__main__":
    os.makedirs(os.path.join(HERE, "probes"), exist_ok=True)
    first()
    heights()
    fields()
    states("states")
    states("states_far", (61234, -70311))
    places()
    providers()
    growth()
    discs()
    single()
    sections()
    reach()
    order()
    contents()
    border()
    check()
    skin()
    skin2()
    edges()
    cave_first()
    cave_states()
    cave_fields()
