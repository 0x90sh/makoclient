"""What the scenes are made of, from the game's own block report (`blocks.json` of its data generator), which the
first argument of both scripts names. Nothing of the report is committed."""
import itertools, json, sys
REPORT = json.load(open(sys.argv[1], encoding='utf8'))
short = lambda n: n.removeprefix('minecraft:')
B = {short(n): b for n, b in REPORT.items()}
WOODS = 'acacia bamboo birch cherry crimson dark_oak jungle mangrove pale_oak spruce warped'.split()
COLOURS = 'orange magenta light_blue yellow lime pink gray light_gray cyan purple blue brown green red black'.split()

def default(name):
    return next(s for s in B[name]['states'] if s.get('default')).get('properties', {})

def text(name, props):
    return name + ('[' + ','.join(f'{k}={v}' for k, v in sorted(props.items())) + ']' if props else '')

def family(name):
    """The block that stands for this one and its like in other woods, colours, stones and ages."""
    for p in ('waxed_', 'exposed_', 'weathered_', 'oxidized_'):
        name = name.removeprefix(p)
    name = {'copper': 'copper_block', 'cut_copper': 'cut_copper'}.get(name, name)
    for w in WOODS:
        for mid in ('', 'stripped_'):
            if name.startswith(mid + w + '_'):
                new = mid + 'oak_' + name[len(mid + w) + 1:]
                new = {'oak_stem': 'oak_log', 'oak_hyphae': 'oak_wood', 'stripped_oak_stem': 'stripped_oak_log',
                       'stripped_oak_hyphae': 'stripped_oak_wood'}.get(new, new)
                if new in B: return new
    for c in COLOURS:
        if name.startswith(c + '_') and 'white_' + name[len(c) + 1:] in B:
            return 'white_' + name[len(c) + 1:]
    for end, rep in (('_stairs', 'oak_stairs'), ('_slab', 'oak_slab'), ('_wall', 'cobblestone_wall'), ('_bars', 'iron_bars'),
                     ('_trapdoor', 'oak_trapdoor'), ('_door', 'oak_door'), ('_carpet', 'white_carpet'), ('_coral', 'tube_coral'),
                     ('_coral_fan', 'tube_coral_fan'), ('_coral_wall_fan', 'tube_coral_wall_fan'), ('glass_pane', 'glass_pane'),
                     ('_shulker_box', 'shulker_box'), ('_chain', 'iron_chain'), ('_lantern', 'lantern')):
        if name.endswith(end) and rep in B and name not in ('jack_o_lantern', 'sea_lantern', 'pale_moss_carpet', 'moss_carpet'): return rep
    if name.startswith('potted_'): return 'potted_poppy'
    return name

# Water runs, and what moves or is made by a machine stands for itself in other scenes.
WET = {'water', 'lava', 'bubble_column', 'kelp', 'kelp_plant', 'seagrass', 'tall_seagrass'}
NEVER = WET | {'air', 'cave_air', 'void_air', 'moving_piston'}
FALL = {n for n in B if n.endswith('_concrete_powder') or n.endswith('anvil')} | {'sand', 'red_sand', 'gravel', 'suspicious_sand',
        'suspicious_gravel', 'dragon_egg', 'pointed_dripstone', 'scaffolding'}

SIDES = ('north', 'east', 'south', 'west')
def dry(p): return {k: ('false' if k == 'waterlogged' else v) for k, v in p.items()}

def variants(name, keep):
    d, props = dry(default(name)), B[name].get('properties', {})
    keys = [k for k in props if k in keep]
    for values in itertools.product(*(props[k] for k in keys)):
        yield {**d, **dict(zip(keys, values))}

TURN = {'facing', 'face', 'half', 'part', 'attachment', 'hanging', 'vertical_direction', 'orientation', 'attached', 'bottom', 'axis'}
def tested():
    """Every block, in every way it can be turned or held, and with one side at a time where it has sides."""
    out = []
    for name in B:
        if name in NEVER: continue
        props = B[name].get('properties', {})
        keep = set(TURN)
        if 'rail' in name or name.endswith('chest') or name.endswith('_shelf'): keep |= {'shape', 'type', 'side_chain'}
        if name in ('snow',): keep |= {'layers'}
        if name in ('pointed_dripstone',): keep |= {'thickness'}
        states = list(variants(name, keep))
        if all(s in props for s in SIDES):
            off, on = props['north'][-1] if props['north'][-1] in ('false', 'none') else 'none', None
            on = {'true': 'true', 'none': 'low', 'up': 'side'}[props['north'][0]]
            base = {**dry(default(name)), **{s: off for s in (*SIDES, 'up', 'down') if s in props and not (s == 'up' and on == 'low')}}
            states = [dry(default(name)), base]
            for s in (*SIDES, 'up', 'down'):
                if s in props and not (s == 'up' and on == 'low'): states.append({**base, s: on})
            states.append({**base, **{s: on for s in (*SIDES, 'up', 'down') if s in props}} if on != 'low' else {**base, **{s: on for s in SIDES}})
        seen = []
        for s in states:
            if s not in seen: seen.append(s)
        out += [(name, s) for s in seen]
    return out

SHAPE = TURN | {'shape', 'type', 'layers', 'bites', 'candles', 'eggs', 'pickles', 'tilt', 'open', 'hinge', 'eye', 'in_wall', 'leaves',
                'thickness', 'tip', 'side_chain', *SIDES, 'up', 'down'} - {'attached'}
PLAIN = {'redstone_wire', 'fire', 'chorus_plant', 'mushroom_stem', 'red_mushroom_block', 'brown_mushroom_block', 'tripwire', 'glow_lichen',
         'resin_clump', 'sculk_vein', 'pale_moss_carpet'}
def neighbours():
    """Every block once, and every shape of one block of each family."""
    out = []
    for name in B:
        if name in NEVER: continue
        keep = SHAPE if family(name) == name and name not in PLAIN else set()
        out += [(name, s) for s in variants(name, keep)]
    return out
