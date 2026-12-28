"""The world of the recorded server stream: what is built, where the camera stands and when a picture is taken.

A view is a name, the commands that build it, the camera, and what happens once the camera is there. Every view has
its own place, 32 blocks from the next, in front of a wall. The player is moved by the server, so the views are part
of the stream.
"""

GROUND = -60
WALL = 7
STAY = 3.5

SKIN = (
    "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUvM2I2MGEx"
    "ZjZkNTYyZjUyYWFlYmJmMTQzNGYxZGUxNDc5MzNhM2FmZmUwZTc2NGZhNDllYTA1NzUzNjYyM2NkMyIsIm1ldGFkYXRhIjp7"
    "Im1vZGVsIjoic2xpbSJ9fX19"
)
STILL = "NoAI:1b,Silent:1b,Invulnerable:1b,PersistenceRequired:1b,Rotation:[180f,0f]"
DYES = "white orange magenta light_blue yellow lime pink gray light_gray cyan purple blue brown green red black".split()


class View:
    """`keys` are held while the picture is taken, `click` is a right click while recording,
    `acts` are (seconds, "keydown", "keyup" or "key", name) and happen in every client."""

    def __init__(self, name, build, *, eye=(0.5, 0, -2.5), look=(0, 0), then=(), at=(3.0,), stay=STAY, world="minecraft:overworld", wall=True, before=(), keys=None, click=None, acts=()):
        self.name, self.build, self.eye, self.look, self.then = name, build, eye, look, then
        self.at, self.stay, self.world, self.wall, self.before = at, stay, world, wall, before
        self.keys, self.click, self.acts = keys, click, acts


def row(kinds, step=2.0, z=4.0, y=0, extra=""):
    """Mobs side by side, facing the camera: (type, nbt) each."""
    left = -step * (len(kinds) - 1) / 2
    return [
        f"summon {kind} ~{left + i * step + 0.5} ~{y} ~{z + 0.5} {{{STILL}{',' if nbt else ''}{nbt}{extra}}}"
        for i, (kind, nbt) in enumerate(kinds)
    ]


def frames():
    out = []
    items = ["diamond_sword", "stone", "clock", "player_head", "shield", "filled_map", "oak_stairs", "bow"]
    for i, item in enumerate(items):
        kind = "glow_item_frame" if i % 2 else "item_frame"
        out.append(f'summon {kind} ~{i * 2 - 7} ~2 ~{WALL - 1} {{Facing:2b,Item:{{id:"{item}"}},ItemRotation:{i}b}}')
    out.append(f"summon item_frame ~-5 ~4 ~{WALL - 1} {{Facing:2b}}")
    out.append(f'summon item_frame ~-3 ~4 ~{WALL - 1} {{Facing:2b,Invisible:1b,Item:{{id:"apple"}}}}')
    out.append('summon item_frame ~-2 ~ ~3 {Facing:1b,Item:{id:"compass"}}')
    out.append("setblock ~2 ~3 ~4 stone")
    out.append('summon glow_item_frame ~2 ~2 ~4 {Facing:0b,Item:{id:"emerald"}}')
    out.append('summon item_frame ~1 ~3 ~4 {Facing:4b,Item:{id:"ender_pearl"}}')
    out.append('summon item_frame ~3 ~3 ~4 {Facing:5b,Item:{id:"egg"}}')
    return out


def paintings(names, start, y, gap):
    out, x = [], start
    for name, width in names:
        # A painting hangs on the block left of its middle, seen by the one who looks at it.
        out.append(f'summon painting ~{x} ~{y} ~{WALL - 1} {{variant:"{name}",facing:2b}}')
        x += width + gap
    return out


def text(value, **more):
    parts = [f'text:"{value}"'] + [f"{key}:{more[key]}" for key in more]
    return "{" + ",".join(parts) + "}"


def signs():
    line = lambda *lines: "[" + ",".join(text(l) for l in lines) + "]"
    w = WALL - 1
    return [
        f'setblock ~-6 ~1 ~{w} oak_wall_sign[facing=north]{{front_text:{{messages:{line("One", "two", "three", "four")}}}}}',
        f'setblock ~-4 ~1 ~{w} cherry_wall_sign[facing=north]{{front_text:{{color:"red",has_glowing_text:1b,messages:{line("", "glowing", "red", "")}}}}}',
        f'setblock ~-2 ~ ~3 birch_sign[rotation=8]{{front_text:{{messages:[{text("bold", bold="1b")},{text("blue", color=chr(34) + "blue" + chr(34))},"",""]}}}}',
        f'setblock ~0 ~ ~3 spruce_sign[rotation=1]{{back_text:{{messages:{line("", "the back", "", "")}}}}}',
        "setblock ~2 ~3 ~4 stone",
        f'setblock ~2 ~2 ~4 bamboo_hanging_sign[rotation=8]{{front_text:{{messages:{line("hangs", "free", "", "")}}}}}',
        f'setblock ~5 ~2 ~{w} crimson_wall_hanging_sign[facing=west]{{front_text:{{messages:{line("wall", "", "", "")}}}}}',
        f'setblock ~-7 ~3 ~{w} red_wall_banner[facing=north]{{patterns:[{{pattern:"creeper",color:"white"}},{{pattern:"border",color:"black"}}]}}',
        'setblock ~4 ~ ~4 lime_banner[rotation=8]{patterns:[{pattern:"stripe_top",color:"blue"},{pattern:"mako:face",color:"yellow"}]}',
        "setblock ~6 ~ ~4 black_banner[rotation=10]",
        f"setblock ~-3 ~3 ~{w} cyan_wall_banner[facing=north]",
    ]


def heads():
    kinds = ["skeleton_skull", "wither_skeleton_skull", "zombie_head", "player_head", "creeper_head", "dragon_head", "piglin_head"]
    out = [f"setblock ~{i * 2 - 7} ~ ~4 {kind}[rotation={8 + i % 3}]" for i, kind in enumerate(kinds)]
    out.append(f'setblock ~7 ~ ~4 player_head[rotation=8]{{profile:{{properties:[{{name:"textures",value:"{SKIN}"}}]}}}}')
    walls = [kind.replace("_skull", "_wall_skull").replace("_head", "_wall_head") for kind in kinds]
    out += [f"setblock ~{i * 2 - 7} ~3 ~{WALL - 1} {kind}[facing=north]" for i, kind in enumerate(walls)]
    out.append(f'setblock ~7 ~3 ~{WALL - 1} player_wall_head[facing=north]{{profile:{{id:[I;1,2,3,4]}}}}')
    return out


def chests():
    w = 4
    return [
        f"setblock ~-8 ~ ~{w} chest[facing=north]",
        f"setblock ~-6 ~ ~{w} chest[facing=north,type=left]",
        f"setblock ~-7 ~ ~{w} chest[facing=north,type=right]",
        f"setblock ~-5 ~ ~{w} trapped_chest[facing=north]",
        f"setblock ~-4 ~ ~{w} ender_chest[facing=north]",
        f"setblock ~-3 ~ ~{w} oxidized_copper_chest[facing=north]",
        f"setblock ~-2 ~ ~{w} shulker_box[facing=up]",
        f"setblock ~-1 ~ ~{w} lime_shulker_box[facing=north]",
        f'setblock ~0 ~ ~{w} decorated_pot{{sherds:["angler_pottery_sherd","brick","heart_pottery_sherd","skull_pottery_sherd"]}}',
        f'setblock ~1 ~ ~{w} decorated_pot[facing=south]{{sherds:["angler_pottery_sherd","brick","heart_pottery_sherd","skull_pottery_sherd"]}}',
        f"setblock ~3 ~ ~{w} red_bed[facing=south,part=foot]",
        f"setblock ~3 ~ ~{w + 1} red_bed[facing=south,part=head]",
        f"setblock ~5 ~ ~{w} blue_bed[facing=east,part=foot]",
        f"setblock ~6 ~ ~{w} blue_bed[facing=east,part=head]",
        f"setblock ~8 ~ ~{w} bell[attachment=floor,facing=north]",
        f'setblock ~-7 ~2 ~{WALL - 1} oak_shelf[facing=north]{{Items:[{{Slot:0b,id:"apple"}},{{Slot:1b,id:"diamond_pickaxe"}},{{Slot:2b,id:"stone"}}]}}',
        f"setblock ~-4 ~2 ~{WALL - 1} chiseled_bookshelf[facing=north,slot_0_occupied=true,slot_4_occupied=true]",
    ]


def workshop():
    w = 4
    return [
        f'setblock ~-7 ~ ~{w} lectern[facing=north,has_book=true]{{Book:{{id:"written_book",components:{{written_book_content:{{title:"A",author:"B",pages:["page"]}}}}}}}}',
        f"setblock ~-5 ~ ~{w} enchanting_table",
        f'setblock ~-3 ~ ~{w} campfire[facing=north]{{Items:[{{Slot:0b,id:"beef",count:1}},{{Slot:2b,id:"potato",count:1}}]}}',
        f"setblock ~-1 ~ ~{w} soul_campfire[facing=west]",
        f'setblock ~1 ~ ~{w} spawner{{SpawnData:{{entity:{{id:"pig"}}}},Delay:2000}}',
        f'setblock ~3 ~ ~{w} copper_golem_statue[facing=north,copper_golem_pose=running]',
        f"setblock ~5 ~ ~{w} brewing_stand[has_bottle_0=true]",
        f'setblock ~7 ~ ~{w} vault[facing=north]',
        f"setblock ~-8 ~ ~2 conduit[waterlogged=false]",
        f'setblock ~8 ~ ~2 suspicious_sand{{item:{{id:"emerald"}}}}',
        "fill ~-3 ~2 ~5 ~-1 ~2 ~6 iron_block",
        f"setblock ~4 ~2 ~{WALL - 1} jukebox",
        f"setblock ~6 ~2 ~{WALL - 1} sculk_shrieker",
    ]


def leads():
    fence = lambda x, z: f"setblock ~{x} ~ ~{z} oak_fence"
    # The knots are where the leash of a mob says: absolute places, filled in for each view.
    return [
        fence(-5, 4), fence(0, 5), fence(5, 4),
        f"summon pig ~-2.5 ~ ~3.5 {{{STILL},leash:[I;{{x-5}},{GROUND},{{z4}}]}}",
        f"summon cow ~2.5 ~ ~4.5 {{{STILL},leash:[I;{{x0}},{GROUND},{{z5}}]}}",
        f"summon horse ~7.5 ~ ~4.5 {{{STILL},leash:[I;{{x5}},{GROUND},{{z4}}]}}",
        f"summon chicken ~-7.5 ~ ~3.5 {{{STILL},UUID:[I;7,7,7,1]}}",
        f"summon llama ~-9.5 ~ ~4.5 {{{STILL},leash:{{UUID:[I;7,7,7,1]}}}}",
    ]


def armour():
    piece = lambda slot, material, trim: f'{slot}:{{id:"{material}_{ {"head": "helmet", "chest": "chestplate", "legs": "leggings", "feet": "boots"}[slot]}",components:{{{trim}}}}}'
    def suit(material, trim=""):
        return "equipment:{" + ",".join(piece(slot, material, trim) for slot in ("head", "chest", "legs", "feet")) + "}"
    trim = lambda material, pattern: f'trim:{{material:"{material}",pattern:"{pattern}"}}'
    who = [
        ("mannequin", suit("diamond")),
        ("mannequin", suit("iron", trim("redstone", "coast"))),
        ("mannequin", suit("golden", trim("mako:sun", "mako:lines"))),
        ("mannequin", suit("netherite", trim("mako:sun", "minecraft:spire"))),
        ("mannequin", suit("leather", 'dyed_color:3368703')),
        ("mannequin", 'equipment:{chest:{id:"elytra"},mainhand:{id:"trident"},offhand:{id:"shield"}}'),
        ("zombie", suit("copper", trim("emerald", "silence"))),
        ("armor_stand", suit("chainmail") + ",ShowArms:1b,NoBasePlate:1b,Pose:{LeftArm:[-90f,0f,0f],Head:[0f,30f,0f]}"),
    ]
    return row(who)


def displays():
    move = "transformation:{{left_rotation:[0f,{0}f,0f,{1}f],right_rotation:[0f,0f,0f,1f],translation:[0f,0f,0f],scale:[{2}f,{2}f,{2}f]}}"
    out = [
        "summon block_display ~-8 ~1 ~4 {block_state:{Name:\"oak_stairs\",Properties:{facing:\"east\"}}}",
        "summon block_display ~-6 ~1 ~4 {block_state:{Name:\"glass\"}," + move.format(0.383, 0.924, 1.5) + "}",
        'summon block_display ~-3 ~1 ~4 {block_state:{Name:"chest"},brightness:{sky:0,block:4}}',
    ]
    for i, context in enumerate(["none", "head", "gui", "ground", "fixed", "firstperson_righthand", "thirdperson_lefthand"]):
        out.append(f'summon item_display ~{i * 1.5 - 1} ~1.5 ~4.5 {{item:{{id:"trident"}},item_display:"{context}"}}')
        out.append(f'summon item_display ~{i * 1.5 - 1} ~3.5 ~4.5 {{item:{{id:"stone_axe"}},item_display:"{context}"}}')
    out += [
        'summon text_display ~-7 ~4 ~4 {text:"plain",billboard:"center"}',
        'summon text_display ~-4 ~4 ~4 {text:{text:"wide text that wraps over lines",color:"gold"},line_width:60,alignment:"left",Rotation:[180f,0f],background:-2147418368}',
        'summon text_display ~-7 ~5.2 ~4 {text:"seen through",see_through:1b,billboard:"vertical",text_opacity:120b}',
        'summon text_display ~-3.5 ~5.5 ~4 {text:"shadow",shadow:1b,default_background:1b,billboard:"center",glow_color_override:255,Glowing:1b}',
    ]
    return out


VIEWS = [
    View("paintings_small", paintings([("kebab", 1), ("graham", 1), ("creebet", 2), ("match", 2), ("prairie_ride", 1), ("humble", 2)], -7, 1, 1)
         + paintings([("bouquet", 3), ("backyard", 3), ("skull_and_roses", 2), ("meditative", 1)], -6, 4, 1)),
    View("paintings_large", paintings([("fighters", 4), ("skeleton", 4), ("pointer", 4)], -6, 2, 2)
         + paintings([("changing", 4), ("finding", 4)], -5, 6, 3), eye=(0.5, 0, -4.5), look=(0, -12)),
    View("paintings_pack", paintings([("mako:odd", 1), ("mako:bones", 4), ("mako:stretched", 5), ("mako:tiny", 1)], -7, 2, 1)
         + paintings([("mako:long", 7), ("mako:lost", 2)], -4, 5, 1), eye=(0.5, 0, -4.5), look=(0, -8)),
    View("frames", frames()),
    View("signs", signs()),
    View("heads", heads()),
    View("chests", chests(), look=(0, 12)),
    View("workshop", workshop(), look=(0, 10)),
    View("leads", leads()),
    View("cats", row([("cat", f'variant:"{v}"') for v in "tabby black red siamese british_shorthair calico persian ragdoll white jellie all_black mako:night".split()], 1.4)
         + row([("frog", f'variant:"{v}"') for v in ("temperate", "warm", "cold", "mako:ice")], 1.6, 1.5), look=(0, 14)),
    View("wolves", row([("wolf", f'variant:"{v}",Owner:[I;1,1,1,1],Sitting:{i % 2}b,CollarColor:{i}b') for i, v in enumerate("pale spotted snowy black ashen rusty woods chestnut striped mako:grey".split())], 1.6)
         + row([("wolf", 'variant:"mako:grey",equipment:{body:{id:"wolf_armor"}},Owner:[I;1,1,1,1]'), ("fox", 'Type:"snow"'), ("fox", 'Type:"red",Sitting:1b')], 2, 1.5), look=(0, 14)),
    View("farm", row([("pig", f'variant:"{v}"') for v in ("temperate", "cold", "warm", "mako:snow")] + [("cow", f'variant:"{v}"') for v in ("temperate", "cold", "warm", "mako:sand")], 2.0)
         + row([("chicken", f'variant:"{v}"') for v in ("temperate", "cold", "warm", "mako:frost")] + [("sheep", 'Color:14b'), ("sheep", 'Color:3b,Sheared:1b'), ("mooshroom", 'Type:"brown"')], 1.8, 1.0), look=(0, 14), eye=(0.5, 0, -4.5)),
    View("horses", row([("horse", f"Variant:{v}") for v in (0, 257, 514, 771, 1028, 5, 6)], 2.0, 5) + row([("donkey", "ChestedHorse:1b"), ("mule", ""), ("llama", 'Variant:1,equipment:{body:{id:"red_carpet"}}'), ("trader_llama", "Variant:2"), ("skeleton_horse", ""), ("horse", 'Variant:1,equipment:{saddle:{id:"saddle"},body:{id:"diamond_horse_armor"}}')], 2.2, 1.5), eye=(0.5, 0, -4.5), look=(0, 10)),
    View("small", row([("axolotl", f"Variant:{v}") for v in range(5)] + [("rabbit", f"RabbitType:{v}") for v in (0, 1, 2, 3, 4, 5)], 1.4)
         + row([("parrot", f"Variant:{v}") for v in range(5)] + [("bee", "HasNectar:1b,NoGravity:1b"), ("bee", "AngerTime:400,NoGravity:1b"), ("allay", "NoGravity:1b")], 1.4, 1.5), look=(0, 14)),
    View("villagers", row([("villager", f'VillagerData:{{profession:"{p}",type:"{t}",level:{l}}}') for p, t, l in (("farmer", "plains", 1), ("librarian", "desert", 2), ("cleric", "jungle", 3), ("armorer", "savanna", 4), ("butcher", "snow", 5), ("none", "swamp", 1), ("nitwit", "taiga", 1))], 1.6)
         + row([("zombie_villager", 'VillagerData:{profession:"mason",type:"desert",level:3}'), ("wandering_trader", ""), ("witch", ""), ("villager", "Age:-24000")], 1.8, 1.5), look=(0, 8)),
    View("water_mobs", row([("tropical_fish", f"Variant:{v},NoGravity:1b") for v in (0, 65536, 459008, 117506305, 50660352, 101253888)] + [("salmon", 'type:"small",NoGravity:1b'), ("salmon", 'type:"large",NoGravity:1b')], 1.5, 3, 1)
         + row([("pufferfish", "PuffState:2,NoGravity:1b"), ("cod", "NoGravity:1b"), ("squid", "NoGravity:1b"), ("glow_squid", "NoGravity:1b"), ("turtle", ""), ("nautilus", "NoGravity:1b"), ("zombie_nautilus", 'variant:"warm",NoGravity:1b')], 2.0, 5, 3), look=(0, -4)),
    View("monsters", row([("creeper", "powered:1b"), ("zombie", "IsBaby:1b"), ("husk", ""), ("drowned", ""), ("skeleton", ""), ("stray", ""), ("bogged", ""), ("wither_skeleton", ""), ("spider", "")], 1.8)
         + row([("slime", "Size:0"), ("slime", "Size:1"), ("magma_cube", "Size:1"), ("shulker", "Color:4b"), ("shulker", ""), ("piglin", "IsImmuneToZombification:1b"), ("piglin_brute", "IsImmuneToZombification:1b")], 1.8, 1.0), look=(0, 8), eye=(0.5, 0, -4.5)),
    View("armour", armour()),
    View("displays", displays(), look=(0, -8)),
    View("stacks", [
        f'summon spider ~-5 ~ ~4 {{{STILL},Passengers:[{{id:"skeleton",{STILL}}}]}}',
        f'summon chicken ~-2 ~ ~4 {{{STILL},Passengers:[{{id:"zombie",IsBaby:1b,{STILL}}}]}}',
        f'summon oak_boat ~2 ~ ~4 {{Rotation:[180f,0f],Passengers:[{{id:"pig",{STILL}}},{{id:"cow",{STILL}}}]}}',
        f'summon camel ~6 ~ ~4 {{{STILL},Passengers:[{{id:"mannequin"}},{{id:"villager",{STILL}}}]}}',
        "setblock ~0 ~ ~5 rail", 'summon chest_minecart ~0.5 ~ ~5.5 {CustomDisplayTile:1}', 'summon tnt_minecart ~-7.5 ~ ~4.5',
    ]),
    View("moving", ["setblock ~-6 ~ ~5 stone", "fill ~-9 ~ ~2 ~9 ~ ~2 powered_rail[powered=true,shape=east_west]", "fill ~-9 ~-1 ~2 ~9 ~-1 ~2 redstone_block"], at=(1.0, 3.0), then=[
        (0.7, 'summon item ~-3 ~3 ~4 {Item:{id:"diamond",count:3},Motion:[0.15,0.3,0.0],PickupDelay:200}'),
        (0.7, "summon tnt ~3 ~3 ~4 {fuse:200,Motion:[-0.05,0.4,0.0]}"),
        (0.7, 'summon falling_block ~0 ~8 ~5 {BlockState:{Name:"red_sand"},Time:1}'),
        (0.7, "summon arrow ~-8 ~2 ~5 {Motion:[1.0,0.3,0.0]}"),
        (0.7, "summon snowball ~8 ~2 ~5 {Motion:[-0.5,0.5,0.0]}"),
        (0.7, "summon minecart ~-8.5 ~0.1 ~2.5 {Motion:[0.3,0.0,0.0]}"),
        (0.7, "summon cow ~5 ~ ~4 {Silent:1b,Motion:[0.0,0.5,0.0]}"),
    ]),
    View("riding_boat", ["fill ~-4 ~-1 ~-3 ~4 ~-1 ~5 water", f'summon cherry_boat ~0.5 ~ ~0.5 {{Tags:["ride0"],Rotation:[0f,0f]}}'], then=[(0.4, "ride {player} mount @e[tag=ride0,limit=1]")], at=(3.0,)),
    View("riding_horse", [f'summon horse ~0.5 ~ ~0.5 {{{STILL.replace("180f", "0f")},Tags:["ride1"],Tame:1b,equipment:{{saddle:{{id:"saddle"}}}}}}'], before=["ride {player} dismount"], then=[(0.4, "ride {player} mount @e[tag=ride1,limit=1]")]),
    View("shown", ["setblock ~-3 ~ ~4 torch", "setblock ~3 ~ ~4 redstone_lamp[lit=true]"], before=["ride {player} dismount"], then=[
        (0.3, 'bossbar add mako:bar {text:"A boss",color:"red"}'), (0.3, "bossbar set mako:bar players {player}"), (0.3, "bossbar set mako:bar value 60"), (0.3, "bossbar set mako:bar color purple"), (0.3, "bossbar set mako:bar style notched_6"),
        (0.3, 'scoreboard objectives add side dummy {text:"Side"}'), (0.3, "scoreboard players set first side 3"), (0.3, "scoreboard players set second side 1"), (0.3, "scoreboard objectives setdisplay sidebar side"),
        (0.3, "give {player} diamond_sword[custom_name={text:\"Named\",color:\"aqua\"},enchantments={sharpness:3}]"), (0.3, "give {player} golden_apple 5"),
        (0.3, "title {player} times 0 100 0"), (0.3, 'title {player} subtitle {text:"below"}'), (0.3, 'title {player} title {text:"Title",bold:1b}'),
        (0.4, 'tellraw {player} [{text:"plain "},{text:"red",color:"red"},{keybind:"key.jump"},{translate:"item.minecraft.apple"}]'),
    ]),
    View("rain", ["setblock ~-4 ~ ~4 cauldron", "fill ~2 ~3 ~3 ~5 ~3 ~5 glass"], before=["title {player} clear", "weather rain 100000"], stay=8.0, at=(7.5,), look=(0, -5)),
    View("snow", ["fillbiome ~-14 ~ ~-14 ~14 ~20 ~14 snowy_plains", "setblock ~0 ~ ~4 snow[layers=4]"], look=(0, -5)),
    View("night", ["setblock ~-3 ~ ~4 lantern", "setblock ~3 ~ ~4 soul_lantern", "setblock ~5 ~ ~4 glowstone"], before=["weather clear 100000", "time set 18000"], stay=8.0, at=(7.5,), look=(0, -20)),
    View("strange", ["setblock ~-4 ~ ~4 oak_leaves[persistent=true]", "fill ~2 ~-1 ~2 ~5 ~-1 ~5 water", "setblock ~0 ~ ~4 torch", "setblock ~-2 ~ ~4 short_grass"] + row([("sheep", "")], 2, 5), before=["time set 6000"], world="mako:strange", stay=6.0, at=(5.5,)),
    View("strange_sky", [], world="mako:strange", look=(40, -25), wall=False),
    View("cave", ["setblock ~-4 ~ ~4 oak_leaves[persistent=true]", "setblock ~0 ~ ~4 torch"] + row([("sheep", "")], 2, 5), world="mako:cave", stay=6.0, at=(5.5,)),
    View("nether", ["setblock ~0 ~ ~4 shroomlight", "setblock ~-3 ~ ~4 crying_obsidian"] + row([("strider", ""), ("hoglin", "IsImmuneToZombification:1b")], 3, 4), world="minecraft:the_nether", stay=6.0, at=(5.5,)),
    View("end", ["setblock ~-2 ~ ~4 end_rod", "setblock ~2 ~ ~4 dragon_egg"] + row([("enderman", 'carriedBlockState:{Name:"grass_block"}')], 3, 4), world="minecraft:the_end", stay=6.0, at=(5.5,)),
    View("back", ["setblock ~0 ~ ~4 sunflower[half=lower]", "setblock ~0 ~1 ~4 sunflower[half=upper]"], stay=6.0, at=(5.5,)),
]

# The same skin with a cape.
CAPE = (
    "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUvM2I2MGEx"
    "ZjZkNTYyZjUyYWFlYmJmMTQzNGYxZGUxNDc5MzNhM2FmZmUwZTc2NGZhNDllYTA1NzUzNjYyM2NkMyIsIm1ldGFkYXRhIjp7"
    "Im1vZGVsIjoic2xpbSJ9fSwiQ0FQRSI6eyJ1cmwiOiJodHRwOi8vdGV4dHVyZXMubWluZWNyYWZ0Lm5ldC90ZXh0dXJlLzIz"
    "NDBjMGUwM2RkMjRhMTFiMTVhOGIzM2MyYTdlOWUzMmFiYjIwNTFiMjQ4MWQwYmE3ZGVmZDYzNWNhN2E5MzMifX19"
)

# Other players: headless clients of ours with a route each. They do the same thing all the time.
BOTS = {
    "Walker": "repeat 20000\n4 forward turn=9\nend",
    "Runner": "repeat 20000\n4 forward sprint turn=7\nend",
    "Sneaker": "80000 sneak",
    "Swimmer": "repeat 20000\n4 forward sprint turn=6\nend",
    "Blocker": "80000 rhold slot=0",
    "Archer": "80000 rhold slot=0",
    "Fighter": "80000 aim=player lclick=12",
    "Rival": "80000 aim=player lclick=15",
}


def dress(name, material, **slots):
    pieces = {"head": "helmet", "chest": "chestplate", "legs": "leggings", "feet": "boots"}
    out = [f"item replace entity {name} armor.{slot} with {material}_{piece}" for slot, piece in pieces.items() if slot not in slots]
    return out + [f"item replace entity {name} {'weapon.mainhand' if slot == 'hand' else 'weapon.offhand' if slot == 'off' else 'armor.' + slot} with {item}" for slot, item in slots.items()]


def crowd():
    """Two hundred mobs of forty kinds in twenty rows."""
    kinds = ("pig cow sheep chicken wolf cat fox rabbit goat frog horse donkey mule llama camel parrot turtle panda polar_bear armadillo "
             "villager wandering_trader iron_golem snow_golem copper_golem zombie husk skeleton stray creeper spider cave_spider witch "
             "pillager vindicator evoker piglin_brute blaze slime enderman").split()
    out = []
    for i in range(200):
        kind = kinds[(i * 7) % len(kinds)]
        out.append(f"summon {kind} ~{(i % 20) * 1.4 - 13.0:.1f} ~ ~{4 + i // 20 * 1.6:.1f} {{{STILL}}}")
    return out


def named(slot, item, name, color, count=1, more=""):
    return f'{{Slot:{slot}b,id:"{item}",count:{count},components:{{custom_name:{{text:"{name}",color:"{color}",italic:0b}}{more}}}}}'


MENU = ",".join([
    named(0, "diamond_sword", "SkyWars", "aqua", more=',lore:[{text:"1234 players",color:"gray",italic:0b}],enchantments:{sharpness:5}'),
    named(2, "red_bed", "BedWars", "red", 16), named(4, "nether_star", "Lobby", "yellow"), named(6, "player_head", "Profile", "green"),
    named(13, "lime_dye", "On", "green", 64), named(22, "barrier", "Close", "dark_red"), named(26, "arrow", "Next", "white"),
])


def lines(*parts):
    return [f"summon armor_stand ~{x} ~{y} ~{z} {{Marker:1b,Invisible:1b,NoGravity:1b,CustomNameVisible:1b,CustomName:{text}}}" for x, y, z, text in parts]


PLAYERS = [
    View("players_walk", [], before=["tp Walker 0.5 -60 3.5", "tp Runner 5.5 -60 3.5", *dress("Walker", "iron", hand="iron_sword"), *dress("Runner", "diamond", off="shield")], stay=4.5, at=(3.0, 4.0)),
    View("players_still", [], before=[*dress("Sneaker", "golden", chest="elytra", hand="torch"), *dress("Blocker", "netherite", hand="shield"), *dress("Archer", "chainmail", hand="bow"), "give Archer arrow 64",
                                      "tp Sneaker 28.5 -60 3.5 180 0", "tp Blocker 32.5 -60 3.5 180 0", "tp Archer 36.5 -60 3.5 180 0"]),
    View("players_swim", ["fill ~-7 ~ ~1 ~7 ~4 ~6 glass", "fill ~-6 ~ ~2 ~6 ~4 ~6 water"], before=["tp Swimmer 64.5 -59 4.5 90 0", *dress("Swimmer", "leather")], stay=6.0, at=(5.0,)),
    View("players_fight", [], before=["gamemode survival Fighter", "gamemode survival Rival", "effect give Fighter regeneration infinite 4", "effect give Rival regeneration infinite 4", "effect give Fighter resistance infinite 2", "effect give Rival resistance infinite 2",
                                      *dress("Fighter", "diamond", hand="diamond_sword"), *dress("Rival", "iron", hand="stone_axe"), "tp Fighter 94.5 -60 3.5 270 0", "tp Rival 97.5 -60 3.5 90 0"], stay=4.5, at=(3.0, 4.0)),
    View("skins", [
        f'summon mannequin ~-4 ~ ~4 {{Rotation:[180f,0f],profile:{{properties:[{{name:"textures",value:"{{skin}}"}}]}},CustomName:"Skin"}}',
        f'summon mannequin ~-1 ~ ~4 {{Rotation:[0f,0f],profile:{{properties:[{{name:"textures",value:"{{cape}}"}}]}}}}',
        f'summon mannequin ~2 ~ ~4 {{Rotation:[0f,0f],profile:{{properties:[{{name:"textures",value:"{{cape}}"}}]}},equipment:{{chest:{{id:"elytra"}}}}}}',
        f'summon mannequin ~5 ~ ~4 {{Rotation:[150f,0f],pose:"crouching",main_hand:"left",profile:{{properties:[{{name:"textures",value:"{{cape}}"}}]}},equipment:{{mainhand:{{id:"bow"}}}}}}',
    ], stay=5.0, at=(4.5,)),
    View("tab_list", [], before=['team add red {text:"Red"}', "team modify red color red", 'team modify red prefix {text:"[Admin] ",color:"dark_red"}', "team join red Walker", "team join red Runner",
                                 'team add blue {text:"Blue"}', "team modify blue color blue", 'team modify blue suffix {text:" *",color:"gold"}', "team join blue Sneaker", "team join blue Archer",
                                 "scoreboard objectives add kills dummy", "scoreboard players set Walker kills 12", "scoreboard players set Sneaker kills 3", "scoreboard objectives setdisplay list kills"], keys="Tab"),
    View("maps", [f'summon item_frame ~{2 - i % 3 * 1 - 1} ~{3 - i // 3} ~{WALL - 1} {{Facing:2b,Fixed:1b,Item:{{id:"filled_map",components:{{map_id:{i}}}}}}}' for i in range(6)]
         + [f'summon glow_item_frame ~-4 ~2 ~{WALL - 1} {{Facing:2b,ItemRotation:1b,Item:{{id:"filled_map",components:{{map_id:0}}}}}}'], stay=5.0, at=(4.5,)),
    View("coloured_bars", [], before=['bossbar add mako:one {text:"Next game in 10",color:"gold",bold:1b}', "bossbar set mako:one players {player}", "bossbar set mako:one color yellow", "bossbar set mako:one value 70",
                                      'bossbar add mako:two [{text:"Red ",color:"red"},{text:"against"},{text:" Blue",color:"blue"}]', "bossbar set mako:two players {player}", "bossbar set mako:two color blue", "bossbar set mako:two style notched_10", "bossbar set mako:two value 35",
                                      'scoreboard objectives add board dummy {text:"MY SERVER",color:"yellow",bold:1b}', "scoreboard objectives setdisplay sidebar board", "scoreboard objectives modify board numberformat blank",
                                      *(f'scoreboard players set line{i} board {9 - i}' for i in range(6)),
                                      'scoreboard players display name line0 board {text:"28.12.2026",color:"gray"}', 'scoreboard players display name line1 board {text:""}', 'scoreboard players display name line2 board [{text:"Kills: "},{text:"12",color:"green"}]',
                                      'scoreboard players display name line3 board [{text:"Team: "},{text:"Red",color:"red",bold:1b}]', 'scoreboard players display name line4 board {text:""}', 'scoreboard players display name line5 board {text:"play.example.org",color:"yellow"}',
                                      'title {player} times 0 100 0', 'title {player} actionbar {text:"+5 coins",color:"gold"}']),
    View("menu", [f'setblock ~0 ~ ~2 chest[facing=north]{{CustomName:{{text:"Choose a game",color:"dark_blue"}},Items:[{MENU}]}}'], eye=(0.5, 0, 0.5), look=(0, 45), click=1.0, stay=4.0),
    View("holograms", lines((0, 2.6, 4, '{text:"Welcome",color:"gold",bold:1b}'), (0, 2.3, 4, '{text:"to the lobby",color:"gray"}'), (0, 2.0, 4, '[{text:"Click ",color:"white"},{text:"here",color:"green",underlined:1b}]'))
         + ['summon villager ~0 ~ ~4 {' + STILL + '}',
            'summon text_display ~-5 ~2 ~4 {billboard:"center",text:[{text:"Top 3\\n",color:"yellow",bold:1b},{text:"1. Anna 120\\n2. Ben 98\\n3. Cem 77"}]}',
            'summon text_display ~5 ~2 ~4 {billboard:"vertical",background:0,shadow:1b,alignment:"center",text:{text:"no background",color:"aqua"}}',
            'summon item_display ~5 ~1 ~4 {billboard:"vertical",item:{id:"diamond"}}', 'summon interaction ~5 ~ ~4 {width:1f,height:2f}']),
    View("crowd", ["setblock ~0 ~4 ~-6 barrier", *crowd()], eye=(0.5, 5, -5.5), look=(0, 28), wall=False, stay=6.0, at=(5.0,)),
    View("thunder", [], before=["weather thunder 100000"], stay=9.0, at=(8.0,), look=(0, -5)),
    View("strange_night", ["setblock ~-4 ~ ~4 oak_leaves[persistent=true]", "setblock ~0 ~ ~4 torch"], before=["weather clear 100000", "time set 18000"], world="mako:strange", stay=8.0, at=(7.5,), look=(30, -15)),
    View("bare", ["setblock ~0 ~ ~4 torch", "setblock ~-3 ~ ~4 oak_leaves[persistent=true]"] + row([("sheep", "")], 2, 5), before=["time set 6000"], world="mako:bare", stay=6.0, at=(5.5,)),
    View("bare_sky", [], world="mako:bare", look=(40, -25), wall=False),
    View("bare_night", [], before=["time set 18000"], world="mako:bare", look=(40, -15), wall=False, stay=6.0, at=(5.5,)),
]

# The way out of the End. Both clients wear a pack with words of our own (text_pack.py). The block is set where the
# player stands. A new server's player sees the credits once.
PORTAL = (3.0, "setblock ~0 ~ ~-3 end_portal")
HOLD = lambda at, seconds, *keys: [(at, "keydown", key) for key in keys] + [(at + seconds, "keyup", key) for key in keys]
END = [
    View("end_first", [], world="minecraft:the_end", then=[PORTAL], at=(3.4, 4.0, 6.0, 8.0, 9.5, 10.5, 12.0, 13.5, 14.5, 16.0, 17.5, 18.5, 20.3, 21.5), stay=26.0,
         acts=[*HOLD(9.0, 2.0, "space"), *HOLD(13.0, 2.0, "Control_L", "space"), *HOLD(17.0, 2.0, "Up"), (20.0, "key", "Escape")]),
    View("end_again", [], world="minecraft:the_end", then=[PORTAL], at=(3.2, 4.0, 6.0), stay=8.0),
    View("end_bed", [], world="minecraft:the_end", before=["execute in minecraft:overworld run spawnpoint {player} 40 -60 40"], then=[PORTAL], at=(4.0, 6.0), stay=8.0),
]
END_ROLL = [View("end_roll", [], world="minecraft:the_end", then=[PORTAL], at=tuple(range(4, 160, 6)), stay=162.0)]

SETS = {"world": VIEWS, "players": PLAYERS, "end": END, "end_roll": END_ROLL}

FLOOR = {"minecraft:overworld": -60, "mako:strange": -28, "mako:cave": 4, "mako:bare": 4, "minecraft:the_nether": 40, "minecraft:the_end": 70}
SETUP = [
    "gamerule advance_time false", "gamerule advance_weather false", "gamerule spawn_mobs false", "gamerule spawn_monsters false",
    "gamerule random_tick_speed 0", "gamerule send_command_feedback false", "gamerule show_advancement_messages false", "gamerule respawn_radius 0",
    "time set 6000", "weather clear 100000", "setworldspawn 0 -60 -40",
]


def place(number, view):
    return number * 32, FLOOR[view.world], 0


def build(number, view):
    """The commands that build a view, before the player joins."""
    x, y, z = place(number, view)
    inside = f"execute in {view.world} positioned {x} {y} {z} run "
    out = [f"execute in {view.world} run forceload add {x - 16} {z - 16} {x + 16} {z + 16}"]
    if y >= 40:
        out.append(inside + "fill ~-15 ~ ~-8 ~15 ~12 ~12 air")
        out.append(inside + "fill ~-15 ~-1 ~-8 ~15 ~-1 ~12 smooth_stone")
    if view.wall:
        out.append(inside + f"fill ~-11 ~ ~{WALL} ~11 ~9 ~{WALL} white_concrete")
    for command in view.build:
        command = command.replace("{skin}", SKIN).replace("{cape}", CAPE)
        for dx in (-5, 0, 5):
            command = command.replace(f"{{x{dx}}}", str(x + dx))
        for dz in (4, 5):
            command = command.replace(f"{{z{dz}}}", str(z + dz))
        out.append(inside + command)
    return out


def camera(number, view, player):
    x, y, z = place(number, view)
    ex, ey, ez = view.eye
    return f"execute in {view.world} run tp {player} {x + ex} {y + ey} {z + ez} {view.look[0]} {view.look[1]}"


def during(number, view, player):
    x, y, z = place(number, view)
    inside = f"execute in {view.world} positioned {x} {y} {z} run "
    return [(at, (command if command.startswith(("ride", "title", "bossbar", "scoreboard", "give", "tellraw")) else inside + command).replace("{player}", player)) for at, command in view.then]


def before(view, player):
    return [command.replace("{player}", player) for command in view.before]
