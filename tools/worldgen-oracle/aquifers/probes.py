"""The worlds of each measuring job. Every dimension starts with all router entries at 0."""

SEED = 20270101
MARK = {"default_fluid": {"Name": "minecraft:glass"}}
DEEP = (-2032, 4064)
INSTRUMENTS = (
    "harp basedrum snare hat bass flute bell guitar chime xylophone iron_xylophone cow_bell didgeridoo bit banjo pling"
).split()


def square(x0, z0, n):
    return [(x, z) for z in range(z0, z0 + n) for x in range(x0, x0 + n)]


def noise(name, factor=1.0, octave=-3, xz=1.0, y=1.0):
    """(density function, noise parameters) for one octave of ours, times `factor`."""
    f = {"type": "minecraft:noise", "noise": f"mako:{name}", "xz_scale": xz, "y_scale": y}
    if factor != 1.0:
        f = {"type": "minecraft:mul", "argument1": factor, "argument2": f}
    return f, {name: {"firstOctave": octave, "amplitudes": [1.0]}}


def note(j):
    """512 block states that never change by themselves; the marker for index j."""
    j %= 512
    return {
        "Name": "minecraft:note_block",
        "Properties": {"instrument": INSTRUMENTS[j // 50], "note": str(j % 25), "powered": "true" if j // 25 % 2 else "false"},
    }


def gradient_tree(name, lo, hi, width=256):
    """Marks a block with the smallest j in lo..hi whose vertical gradient (all true at j - width,
    all false at j) is true: the draw of the block in steps of 1 / width."""
    if lo == hi:
        return {"type": "minecraft:block", "result_state": note(lo)}
    mid = (lo + hi) // 2
    return {
        "type": "minecraft:sequence",
        "sequence": [
            {
                "type": "minecraft:condition",
                "if_true": {
                    "type": "minecraft:vertical_gradient",
                    "random_name": name,
                    "true_at_and_below": {"absolute": mid - width},
                    "false_at_and_above": {"absolute": mid},
                },
                "then_run": gradient_tree(name, lo, mid, width),
            },
            gradient_tree(name, mid + 1, hi, width),
        ],
    }


R1_CHUNKS = (
    [(0, 0), (1, 0), (0, 1), (-1, 0), (0, -1), (-1, -1), (1, 1), (2, 3)]
    + [(1 << k, 0) for k in range(3, 21, 2)]
    + [(0, 1 << k) for k in range(3, 21, 2)]
    + [(-(1 << 12), 0), (0, -(1 << 12)), (12345, -54321), (-99999, 77777)]
)


def r1(name, legacy, chunks=None):
    return {
        "chunks": chunks or R1_CHUNKS,
        "y": (-64, 256),
        "router": {"final_density": 1.0},
        "settings": {"aquifers_enabled": False, "legacy_random_source": legacy, "surface_rule": gradient_tree(name, -64, 447)},
    }


def a0(density, fluid=True):
    """The vanilla entries with a constant density."""
    return {
        "chunks": square(0, 0, 4),
        "zero": False,
        "router": {"final_density": density},
        "settings": {} if fluid else dict(MARK),
    }


def flat(chunks, sea=63, density=-1000.0, y=DEEP, noises=None, **router):
    return {
        "chunks": chunks,
        "y": y,
        "router": dict(router, final_density=density),
        "settings": dict(MARK, sea_level=sea),
        "noises": noises or {},
    }


def first():
    sweep = [round(-1.25 + 0.1 * i, 2) for i in range(26)]
    small, wide = square(0, 0, 2), square(0, 0, 4)
    dims = {}
    for i in range(12):
        dims[f"r1_legacy_{i}"] = r1(f"mako:r{i}", True)
    for i in range(12):
        dims[f"r1_modern_{i}"] = r1(f"mako:r{i}", False)
    for d in (1, 5):
        dims[f"a0_water_{d}"] = a0(-d / 10)
        dims[f"a0_glass_{d}"] = a0(-d / 10, False)
    for i in range(16):
        f, n = noise(f"c{i}", 1000.0)
        dims[f"c_flood_{i}"] = flat(wide, sea=2031, noises=n, floodedness=f, preliminary=2000.0)
    for i in range(8):
        f, n = noise(f"s{i}", 20.0)
        dims[f"c_spread_{i}"] = flat(wide, noises=n, floodedness=0.0, spread=f, preliminary=2000.0)
    for i in range(6):
        f, n = noise(f"l{i}", 1000.0)
        dims[f"c_lava_{i}"] = flat(wide, sea=2031, noises=n, floodedness=10.0, lava=f, preliminary=2000.0)
    for surface in (2000, 0, -2000):
        for i, v in enumerate(sweep):
            dims[f"flood_{surface + 2000}_{i}"] = flat(small, floodedness=v, preliminary=float(surface))
    for j, flood in enumerate((0.0, 0.5)):
        for i, v in enumerate(sweep):
            dims[f"spread_{j}_{i}"] = flat(small, floodedness=flood, spread=v, preliminary=2000.0)
    for i, v in enumerate(sweep):
        dims[f"lava_{i}"] = flat(small, floodedness=0.0, lava=v, preliminary=2000.0)
    again = ["r1_legacy_0", "r1_modern_0", "a0_water_1", "a0_glass_1", "a0_water_5", "a0_glass_5", "c_flood_0", "c_spread_0", "c_lava_0"]
    live = ["a0_water_1", "a0_glass_1", "a0_water_5", "a0_glass_5", "c_flood_0"]
    return {
        "w1": {"seed": SEED, "dims": dims, "batch": 10},
        "w2": {"seed": SEED, "dims": {k: dims[k] for k in again}, "batch": 10},
        "w3": {"seed": SEED, "dims": {k: dims[k] for k in live}, "batch": 10, "freeze": False, "linger": 20},
    }


def plus(c, f):
    return {"type": "minecraft:add", "argument1": c, "argument2": f}


LOW = (-64, 448)


def read():
    """Each entry as a smooth noise, one at a time: where is it read, and at which value does a centre change?"""
    big = square(0, 0, 12)
    dims = {}

    def add(name, sea=2031, noises=None, **router):
        found, entries = {}, {}
        for k, v in router.items():
            if isinstance(v, tuple):
                c, factor, octave, *rest = v
                f, n = noise(f"{name}_{k}", factor, octave, *rest)
                found.update(n)
                v = plus(c, f) if c else f
            entries[k] = v
        entries.setdefault("preliminary", 2000.0)
        dims[name] = flat(big, sea=sea, y=LOW, noises=found, **entries)

    add("rf1", floodedness=(0.6, 1.0, -5))
    add("rf2", floodedness=(0.6, 0.6, -7))
    add("rs1", floodedness=0.6, spread=(0, 1.5, -5))
    add("rs2", floodedness=0.6, spread=(0, 4.0, -6))
    add("rs3", floodedness=0.6, spread=(0, 1.0, -8))
    add("rl1", floodedness=0.6, lava=(0, 1.2, -6))
    add("rl2", floodedness=0.6, spread=(0, 1.5, -5), lava=(0, 1.0, -5))
    add("rl3", sea=63, floodedness=(0.6, 1.0, -5), spread=(0, 1.5, -5), lava=(0, 1.0, -7))
    add("cf1", floodedness=(0, 1.6, -5), preliminary=300.0)
    add("cf2", floodedness=(0, 1.6, -5), preliminary=100.0, sea=63)
    add("cf3", floodedness=(0, 1.6, -5), preliminary=200.0, sea=-20)
    add("ps1", floodedness=-10.0, preliminary=(150.0, 100.0, -6, 1.0, 0.0))
    add("ps2", floodedness=-10.0, preliminary=(150.0, 60.0, -4, 1.0, 0.0))
    add("ps3", floodedness=0.1, preliminary=(150.0, 100.0, -6, 1.0, 0.0), sea=120)
    add("cl1", floodedness=10.0, erosion=(0, 1.3, -6), depth=(0.5, 1.5, -5))
    add("cl2", floodedness=10.0, continents=(0, 1.5, -5), ridges=(0, 1.5, -5), temperature=(0, 1.5, -5), vegetation=(0, 1.5, -5))
    add("se1", floodedness=(0.6, 1.0, -5), sea=-10)
    add("se2", floodedness=(0.6, 1.0, -5), sea=-60)
    return {"w1": {"seed": SEED, "dims": dims, "batch": 4, "freeze": False}}


def slope(y0, y1, v0, v1):
    return {"type": "minecraft:y_clamped_gradient", "from_y": y0, "to_y": y1, "from_value": v0, "to_value": v1}


def builder(chunks):
    dims = {}

    def add(name, sea=2031, y=LOW, chunks=chunks, **router):
        found, entries = {}, {}
        for k, v in router.items():
            if isinstance(v, tuple):
                c, factor, octave, *rest = v
                f, n = noise(f"{name}_{k}", factor, octave, *rest)
                found.update(n)
                v = plus(c, f) if c else f
            entries[k] = v
        entries.setdefault("preliminary", 2000.0)
        dims[name] = flat(chunks, sea=sea, y=y, noises=found, **entries)

    return dims, add


def fine():
    dims, add = builder(square(0, 0, 12))
    deep = (-512, 640)
    low = slope(244, 308, 0.4, -0.8)
    high = slope(244, 308, 0.8, -0.3)

    def surface(c, f, octave):
        return (c, f, octave, 1.0, 0.0)

    for i in range(4):
        add(f"yw{i}", chunks=[(55, 58), (78, 36), (121, 22), (31, 47), (65, 54)], floodedness=(0, 1000.0, -3))
    add("lv1", sea=-1000, y=deep, floodedness=0.6, spread=(0, 1.5, -5), lava=(0, 1.0, -5))
    add("lv2", sea=-1000, y=deep, floodedness=0.6, spread=(0, 8.0, -5), lava=(0, 1.0, -6))
    add("lv3", sea=-20, floodedness=10.0, lava=(0, 1.5, -5))
    add("lv4", sea=-1000, y=deep, floodedness=0.6, spread=(0, 8.0, -5), lava=1.0)
    add("ln1", floodedness=(low, 0.03, -4), preliminary=300.0)
    add("ln2", floodedness=(high, 0.03, -4), preliminary=300.0)
    add("ln3", floodedness=(low, 0.15, -4), preliminary=surface(300.0, 8.0, -5))
    add("ln4", floodedness=(high, 0.15, -4), preliminary=surface(300.0, 8.0, -5))
    add("ln5", floodedness=(0, 1.6, -5), preliminary=surface(300.0, 60.0, -5))
    add("sw1", sea=100, floodedness=-10.0, preliminary=surface(100.0, 60.0, -6))
    add("sw2", sea=100, floodedness=-10.0, preliminary=surface(100.0, 20.0, -5))
    add("sw3", sea=100, floodedness=0.35, preliminary=surface(100.0, 60.0, -6))
    add("sw4", sea=100, floodedness=0.35, preliminary=surface(100.0, 20.0, -5))
    add("sw5", sea=100, floodedness=(0, 1.6, -5), preliminary=surface(100.0, 20.0, -5))
    add("lm1", sea=-1000, floodedness=0.6, preliminary=surface(200.0, 60.0, -5))
    add("lm2", sea=-1000, floodedness=0.6, spread=4.0, preliminary=surface(200.0, 60.0, -5))
    add("cm1", floodedness=-10.0, preliminary=surface(150.0, 60.0, -5), erosion=(0, 1.3, -6), depth=(0.5, 1.5, -5))
    add("cm2", floodedness=10.0, erosion=(-0.225, 0.02, -6), depth=(0.9, 0.05, -5))
    add("fl1", floodedness=(0.4, 0.02, -5))
    add("fl2", floodedness=(0.8, 0.02, -5))
    return {"w1": {"seed": SEED, "dims": dims, "batch": 5, "freeze": False}}


EXACT_LINES = [
    ("first", 10, -0.46250000000000013),
    ("first", 10, -0.4625000000000001),
    ("first", 10, -0.4625),
    ("first", 12, -0.42500000000000016),
    ("first", 12, -0.42500000000000004),
    ("first", 12, -0.425),
    ("first", 14, -0.38750000000000007),
    ("first", 14, -0.3875),
    ("first", 14, -0.38749999999999996),
    ("first", 15, -0.36875000000000013),
    ("first", 15, -0.36875),
    ("first", 15, -0.36874999999999997),
    ("first", 19, -0.29375000000000007),
    ("first", 19, -0.29375),
    ("first", 19, -0.29374999999999996),
    ("first", 23, -0.2187500000000001),
    ("first", 23, -0.21875000000000003),
    ("first", 23, -0.21875),
    ("first", 24, -0.20000000000000007),
    ("first", 24, -0.2),
    ("first", 24, -0.19999999999999996),
    ("second", 6, -0.05937500000000007),
    ("second", 6, -0.05937499999999998),
    ("second", 6, -0.059374999999999956),
    ("second", 9, -0.0078125),
    ("second", 9, -0.007812499999999972),
    ("second", 9, -0.0078124999999999445),
    ("second", 11, 0.026562499999999933),
    ("second", 11, 0.026562500000000017),
    ("second", 11, 0.026562500000000044),
    ("second", 13, 0.06093749999999998),
    ("second", 13, 0.060937500000000006),
    ("second", 13, 0.06093750000000003),
    ("second", 14, 0.078125),
    ("second", 14, 0.07812500000000003),
    ("second", 14, 0.07812500000000006),
    ("second", 17, 0.12968749999999996),
    ("second", 17, 0.1296875),
    ("second", 17, 0.12968750000000007),
    ("second", 18, 0.14687499999999998),
    ("second", 18, 0.146875),
    ("second", 18, 0.14687500000000003),
]
EXACT_LINES_2 = [
    ("first", 40, 0.10000000000000009),
    ("first", 40, 0.1000000000000001),
    ("first", 40, 0.10000000000000109),
    ("second", 40, 0.5250000000000001),
    ("second", 40, 0.5250000000000002),
    ("second", 40, 0.5250000000000011),
]
EXACT_SPREAD = [0.3, 0.6, 1.2, -2.1, 2.4, -2.7, 3.3, -4.2, 4.8, -5.4, 6.6, -6.9, 8.1, -8.4, -9.3, 9.6]


def exact():
    """Values that lie exactly on a border, or on it in one way of writing and not in another."""
    dims, add = builder(square(0, 0, 4))
    for i, (_, d, v) in enumerate(EXACT_LINES):
        add(f"xl{i}", floodedness=v, preliminary=float(20 + d))
    for i, v in enumerate(EXACT_SPREAD):
        add(f"xs{i}", floodedness=0.6, spread=v)
    for name, v in (("04", 0.4), ("04u", 0.4000000000000001), ("04f", 0.4000000059604645), ("08", 0.8), ("08u", 0.8000000000000002), ("08f", 0.800000011920929)):
        add(f"xf{name}", floodedness=v)
    for name, v in (("p", 0.3), ("pu", 0.30000000000000004), ("pf", 0.30000001192092896), ("m", -0.3), ("mu", -0.30000000000000004)):
        add(f"xa{name}", sea=-1000, y=(-512, 640), floodedness=0.6, lava=v)
    er, ef = -0.225, -0.22499999403953552
    de, df = 0.9, 0.8999999761581421
    for name, e, d in (("0", er, 1.0), ("1", -0.22500000000000003, 1.0), ("2", -0.224999997, 1.0), ("3", ef, 1.0), ("4", -1.0, de), ("5", -1.0, 0.9000000000000001), ("6", -1.0, 0.899999988), ("7", -1.0, df)):
        add(f"xc{name}", floodedness=10.0, erosion=e, depth=d)
    return {"w1": {"seed": SEED, "dims": dims, "batch": 16, "freeze": False}}


def exact2():
    """The ways of writing that were left: values from both sides."""
    dims, add = builder(square(0, 0, 4))
    for i, (_, d, v) in enumerate(EXACT_LINES_2):
        add(f"xm{i}", floodedness=v, preliminary=float(20 + d))
    for i, k in enumerate((-17, -14, -9, -7, -4, 1, 2, 4, 7, 8, 9, 11, 14)):
        add(f"xt{i}", sea=-1000, y=(-512, 640), floodedness=0.6, spread=round(0.3 * k, 10))
    return {"w1": {"seed": SEED, "dims": dims, "batch": 16, "freeze": False}}


def lava():
    row = [(x, 0) for x in range(-32, 32)]
    column = [(0, z) for z in range(-32, 32)]
    dims, add = builder(square(0, 0, 6))
    deep = (-512, 640)
    for name, chunks in (("la_x", row), ("la_z", column)):
        add(name, sea=-1000, y=deep, chunks=chunks, floodedness=0.6, lava=(0, 1.0, -2))
        add(name + "s", sea=-1000, y=deep, chunks=chunks, floodedness=0.6, spread=(0, 2.0, -2), lava=(0, 1.0, -1))
    for sign in (1, -1):
        add(f"la_edge{sign + 1}", sea=-1000, y=deep, chunks=row, floodedness=0.6, lava=(0.3 * sign, 0.02, -2))
    for sea in (-20, -11, -10, -9, -8):
        add(f"la_sea{-sea}", sea=sea, floodedness=10.0, lava=1.0)
    add("la_sea_noise", sea=-20, chunks=row, floodedness=10.0, lava=(0, 1.0, -2))
    for p in (-11, -10, -9, -8):
        add(f"la_top{-p}", sea=-1000, floodedness=0.6, lava=1.0, preliminary=float(p))
    return {"w1": {"seed": SEED, "dims": dims, "batch": 6, "freeze": False}}


def check2():
    """As check, on three more seeds, with a third setting around the lava level."""
    worlds = check()
    out = {}
    for seed, name in zip((987654321987, -31337, 20260606), list(worlds)):
        dims, add = builder(square(-9, 20, 12))
        add(
            "ck_c",
            sea=-20,
            y=(-128, 320),
            floodedness=(0.3, 1.5, -5),
            spread=(0, 5.0, -2),
            lava=(0, 1.0, -2),
            erosion=(0, 1.0, -5),
            depth=(0.8, 1.5, -5),
            preliminary=(-30.0, 50.0, -5, 1.0, 0.0),
        )
        add("ck_d", sea=-60, y=(-128, 320), floodedness=(0.5, 1.0, -4), spread=(0, 5.0, -2), lava=(0, 1.0, -2), preliminary=(-40.0, 50.0, -6, 1.0, 0.0))
        out[name] = dict(worlds[name], seed=seed, dims={**worlds[name]["dims"], **dims}, batch=4)
    return out


def densities(lo, hi, n):
    """n values from lo to hi, each the same factor over the one before."""
    return [float(f"{lo * (hi / lo) ** (i / (n - 1)):.4g}") for i in range(n)]


def scenes(add, name, density, barrier=0.0, only=None):
    """Worlds whose neighbouring centres differ in a known way; the same centres and states for every density."""

    def put(scene, **k):
        if only is None or scene in only:
            add(f"{name}_{scene}", density=density, barrier=barrier, stem=scene, **k)

    put("se", sea=100, floodedness=(0, 1000.0, -3))
    put("sehigh", sea=300, floodedness=(0, 1000.0, -3))
    put("ll", sea=2031, floodedness=0.6, spread=(0, 3.0, -1))
    put("ll0", sea=2031, floodedness=0.6)
    put("ls", sea=100, floodedness=(0.8, 1000.0, -3))
    put("lava", sea=-1000, y=(-256, 384), floodedness=0.6, spread=(0, 3.0, -1), lava=(0, 1.0, -1))


def stem_builder(chunks):
    """Like builder, but the noises are named after the scene, so that every density sees the same ones."""
    dims = {}

    def add(name, sea=2031, y=LOW, density=-1000.0, stem=None, **router):
        found, entries = {}, {}
        for k, v in router.items():
            if isinstance(v, tuple):
                c, factor, octave, *rest = v
                f, n = noise(f"{stem}_{k}", factor, octave, *rest)
                found.update(n)
                v = plus(c, f) if c else f
            entries[k] = v
        entries.setdefault("preliminary", 2000.0)
        dims[name] = flat(chunks, sea=sea, y=y, noises=found, density=density, **entries)

    return dims, add


BAR1 = densities(0.005, 3000.0, 40)


def bar1():
    """A5, coarse: at which density does a block between two centres stop being stone? Barrier entry 0."""
    dims, add = stem_builder(square(0, 0, 3))
    for i, d in enumerate(BAR1):
        scenes(add, f"b{i}", -d)
    return {"w1": {"seed": SEED, "dims": dims, "batch": 24, "freeze": False}}


BAR2 = [(s, k) for s in (0.5, 2.0, 8.0, 32.0, 128.0, 800.0) for k in range(5)]


def falling(scale, name):
    """-scale * |noise|, and the noise."""
    f, n = noise(name, 1.0, -1)
    return {"type": "minecraft:mul", "argument1": -scale, "argument2": {"type": "minecraft:abs", "argument": f}}, n


def bar2():
    """A5, fine: the density is a known noise, so blocks of the same kind are tried at many values."""
    dims, add = stem_builder(square(0, 0, 3))
    for i, (s, k) in enumerate(BAR2):
        density, n = falling(s, f"dens{k}")
        scenes(add, f"n{i}", density)
        for d in dims.values():
            d["noises"].update(n)
    return {"w1": {"seed": SEED, "dims": dims, "batch": 24, "freeze": False}}


ENTRIES = (-4.0, -2.5, -1.5, -0.7, -0.3, -0.1, 0.1, 0.3, 0.7, 1.2, 1.9, 2.5, 4.0, 10.0)
BENTRY = [(s, k) for s in (1.0, 8.0, 64.0) for k in range(2)]


def bentry():
    """A6: the barrier entry, constant and as a noise; densities on both sides of 0."""
    dims, add = stem_builder(square(0, 0, 3))
    for i, (s, k) in enumerate(BENTRY):
        density, n = falling(s, f"dens{k}")
        for j, entry in enumerate(ENTRIES):
            scenes(add, f"e{j}n{i}", density, entry, ("ll0", "ll", "se"))
        for name, factor in (("big", 2.0), ("small", 0.5)):
            for scene, rest in (("ll0", {}), ("ll", {"spread": (0, 3.0, -1)})):
                add(f"{name}n{i}_{scene}", density=density, stem=scene, floodedness=0.6, **rest)
                f, m = noise(f"entry_{name}", factor, -2)
                dims[f"{name}n{i}_{scene}"]["router"]["barrier"] = f
                dims[f"{name}n{i}_{scene}"]["noises"].update(m)
        for d in dims.values():
            d["noises"].update(n)
    for name, v in (("zero", 0.0), ("plus", 1e-6), ("minus", -1e-6)):
        scenes(add, f"d{name}", v, 0.0, ("ll", "se"))
    return {"w1": {"seed": SEED, "dims": dims, "batch": 24, "freeze": False}}


WATER = {"Name": "minecraft:water", "Properties": {"level": "0"}}


def bwater():
    """The worlds of bar2 (some densities) with real water, frozen, next to the same with the marker."""
    dims, add = stem_builder(square(0, 0, 3))
    for i in (0, 5, 10, 15, 16, 20):
        s, k = BAR2[i]
        density, n = falling(s, f"dens{k}")
        for kind in ("water", "glass"):
            names = set(dims)
            scenes(add, f"{kind}{i}", density, 0.0, ("lava", "ll", "ls", "se"))
            for name in set(dims) - names:
                dims[name]["noises"].update(n)
                if kind == "water":
                    dims[name]["settings"]["default_fluid"] = WATER
    return {"w1": {"seed": SEED, "dims": dims, "batch": 8}}


def order():
    """Steep surfaces around the lava level: which of two columns is asked first?"""
    dims, add = builder(square(0, 0, 14))
    for octave in (-4, -3, -2):
        add(f"or{-octave}", sea=-20, y=(-128, 256), floodedness=-10.0, preliminary=(-25.0, 70.0, octave, 1.0, 0.0))
    return {"w1": {"seed": SEED, "dims": dims, "batch": 3, "freeze": False}}


def check3():
    """The four settings of check2 and one more, on seeds that no search has used."""
    worlds = check2()
    out = {}
    for seed, name in zip((5577006791947779410, -8674665223082153551, 31), list(worlds)):
        dims, add = builder(square(-9, 20, 12))
        add(
            "ck_e",
            sea=-54,
            y=(-160, 320),
            floodedness=(0.2, 2.0, -5),
            spread=(0, 12.0, -1),
            lava=(0, 1.0, -1),
            erosion=(-0.2, 1.0, -4),
            depth=(0.9, 1.5, -4),
            preliminary=(-70.0, 60.0, -4, 1.0, 0.0),
        )
        add(
            "ck_f",
            sea=230,
            y=(-64, 448),
            floodedness=(0.0, 1.5, -5),
            spread=(0, 12.0, -1),
            lava=(0, 1.0, -1),
            erosion=(-0.2, 1.0, -4),
            depth=(0.9, 1.5, -4),
            preliminary=(220.0, 120.0, -5, 1.0, 0.0),
        )
        out[name] = dict(worlds[name], seed=seed, dims={**worlds[name]["dims"], **dims}, batch=6)
    return out


def check():
    """Everything at once, on seeds that no search has used. Looked at only when the rules are written down."""
    out = {}
    for i, seed in enumerate((424242424242, -5, 777777777777777)):
        dims, add = builder(square(-9, 20, 12))
        add(
            "ck_a",
            sea=63,
            floodedness=(0.3, 1.0, -5),
            spread=(0, 2.0, -5),
            lava=(0, 1.0, -6),
            erosion=(0, 1.3, -6),
            depth=(0.5, 1.5, -5),
            preliminary=(80.0, 60.0, -6, 1.0, 0.0),
        )
        add(
            "ck_b",
            sea=150,
            floodedness=(0.0, 1.5, -4),
            spread=(0, 9.0, -5),
            lava=(0, 1.0, -5),
            erosion=(-0.2, 0.5, -5),
            depth=(0.9, 1.5, -5),
            preliminary=(150.0, 80.0, -5, 1.0, 0.0),
        )
        out[f"check{i}"] = {"seed": seed, "dims": dims, "batch": 2, "freeze": False}
    return out


def steps():
    """Spread and lava as constants."""
    dims = {}
    for i in range(26):
        v = round(-1.25 + 0.1 * i, 2)
        dims[f"spread_{i}"] = flat(square(0, 0, 4), sea=2031, y=LOW, floodedness=0.6, spread=v, preliminary=2000.0)
        dims[f"lava_{i}"] = flat(square(0, 0, 4), sea=2031, y=LOW, floodedness=0.6, lava=v, preliminary=2000.0)
    return {"w1": {"seed": SEED, "dims": dims, "batch": 13, "freeze": False}}


def part(*prefixes):
    """The worlds of `first`, with only the dimensions whose name starts with one of the prefixes."""

    def worlds():
        out = {}
        for name, world in first().items():
            dims = {k: v for k, v in world["dims"].items() if k.startswith(prefixes)}
            if dims:
                out[name] = dict(world, dims=dims)
        return out

    return worlds


def r1_modern():
    """Xoroshiro names at few places, then a seed that no search has used."""
    few = [(0, 0), (-3, 2), (4097, -260), (-99999, 77777)]
    dims = {f"r1_modern_{i}": r1(f"mako:r{i}", False, few) for i in range(12)}
    check = {f"r1_{kind}_{i}": r1(f"mako:check_{i}", kind == "legacy", [(-5, 7), (54321, 1234)]) for kind in ("legacy", "modern") for i in range(2)}
    return {"w1": {"seed": SEED, "dims": dims, "batch": 4}, "check": {"seed": -987654321012345, "dims": check, "batch": 4}}


JOBS = {"bentry": bentry, "bwater": bwater, "bar2": bar2, "bar1": bar1, "order": order, "check3": check3, "exact2": exact2, "exact": exact, "check2": check2, "lava": lava, "fine": fine, "check": check, "read": read, "steps": steps, "r1m": r1_modern, "first": first, "r1": part("r1_"), "a0": part("a0_", "c_flood", "c_spread"), "flood": part("flood_"), "rest": part("spread_", "lava_", "c_lava")}
