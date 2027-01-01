"""The parts of tools/server-probe/lanpvp.py that are no fights: waypoints, what others hear of a player, one chest for
several, and sleep."""

GROUPS = (
    "stone", "grass_block", "gravel", "oak_planks", "white_wool", "glass", "sand", "iron_block", "ladder", "torch",
    "oak_leaves", "cobblestone_stairs", "oak_slab", "oak_door", "red_bed", "chest", "rail", "scaffolding", "slime_block",
    "netherrack", "white_carpet", "oak_sapling", "cactus", "honey_block", "anvil", "amethyst_block", "cherry_planks",
    "bamboo", "mud", "moss_block", "snow", "water_bucket", "oak_sign", "redstone", "lever",
)


def parts(probe):
    floor = probe.FLOOR

    def three(room, *more):
        bots = room.join("Alice", "Bob", "Carol", *more)
        for number, bot in enumerate(bots):
            room.put(bot, 0.5 + 2 * number, floor, 0.5)
        room.wait(70)
        return bots

    def waypoints(room):
        alice, bob, carol = three(room)

        def case(name, *commands, wait=8):
            room.note(part="waypoint", name=name)
            room.run(*commands, wait=wait)

        case("nothing", wait=30)
        for far in (1, 3, 10, 30, 60, 100, 127, 130, 180, 250, 300, 331, 334, 500, 1000, 3000):
            room.note(part="waypoint", name="far", far=far)
            room.put(bob, 0.5, floor, 0.5 + far)
            room.wait(25)
            # Small ways at this distance: along the line, then across it.
            for way, step in (("along", 0.3), ("along", 1.0), ("along", 2.0), ("along", 16.0), ("across", 0.3), ("across", 1.0), ("across", 2.0), ("across", 4.0), ("across", 8.0), ("across", 16.0)):
                room.note(part="waypoint", name="step", far=far, way=way, step=step)
                x, y, z = bob.place
                if way == "along":
                    room.put(bob, x, y, z + step)
                else:
                    room.put(bob, x + step, y, z)
                room.wait(6)
        for far in (1000, 340, 335, 330, 200, 140, 132, 128, 120, 80, 40, 10):
            room.note(part="waypoint", name="back", far=far)
            room.put(bob, 0.5, floor, 0.5 + far)
            room.wait(12)
        # One block a tick, away and back: where each kind of packet begins and ends.
        room.put(bob, 0.5, floor, 10.5)
        room.wait(20)
        for way in (1, -1):
            room.note(part="waypoint", name="walk", way=way)
            for _ in range(440):
                bob.go(dz=way * 0.9)
                room.wait()
        for far in (20, 200, 600):
            room.put(bob, 0.5, floor, 0.5 + far)
            room.wait(20)
            at = {"far": far}
            room.note(part="waypoint", name="sneak", **at)
            bob.keys(probe.SNEAK)
            room.wait(10)
            room.note(part="waypoint", name="stand", **at)
            bob.keys(0)
            room.wait(10)
            case("invisible", "effect give Bob minecraft:invisibility 1 0 true", wait=60)
            for item in ("carved_pumpkin", "creeper_head", "player_head", "jack_o_lantern", "iron_helmet"):
                case("wears " + item, f"item replace entity Bob armor.head with {item}")
                case("wears nothing", "item replace entity Bob armor.head with air")
            case("spectator", "gamemode spectator Bob")
            case("both spectators", "gamemode spectator Carol")
            case("one spectator", "gamemode survival Bob")
            case("none", "gamemode survival Carol")
        room.put(bob, 0.5, floor, 20.5)
        room.wait(20)
        case("rule off", "gamerule locator_bar false")
        case("rule on", "gamerule locator_bar true")
        case("team", "team add blue", "team modify blue color blue", "team join blue Bob")
        case("no team", "team remove blue")
        case("colour", "waypoint modify Bob color red")
        case("colour again", "waypoint modify Bob color reset")
        case("receive less", "attribute Alice minecraft:waypoint_receive_range base set 10")
        case("receive all", "attribute Alice minecraft:waypoint_receive_range base reset")
        case("transmit less", "attribute Bob minecraft:waypoint_transmit_range base set 10")
        case("transmit all", "attribute Bob minecraft:waypoint_transmit_range base reset")
        for life in ("attribute Bob minecraft:waypoint_transmit_range get", "attribute Bob minecraft:waypoint_receive_range get"):
            room.server.send(life)
        case("dies", "kill Bob", wait=40)
        room.note(part="waypoint", name="respawns")
        bob.respawn()
        room.wait(10)
        case("nether", "execute in minecraft:the_nether run tp Bob 0 100 0", wait=40)
        case("back from the nether", "execute in minecraft:overworld run tp Bob 0.5 -60 20.5", wait=40)
        room.note(part="waypoint", name="Dan comes")
        dan, = room.join("Dan")
        room.wait(20)
        room.note(part="waypoint", name="Dan goes")
        dan.leave()
        room.wait(20)

    def noises(room):
        """Alice moves, places and breaks; Bob is near, Carol further off each time."""
        alice, bob, carol = three(room)
        room.put(bob, 3.5, floor, 0.5, 90)
        room.put(carol, -3.5, floor, 0.5, -90)
        room.run("fill -2 -61 2 2 -61 60 stone", "fill 10 -61 0 14 -61 60 grass_block", "fill 20 -61 0 24 -61 60 stone")
        room.run("fill 20 -60 0 24 -60 60 white_carpet", "fill 30 -64 0 34 -61 30 water", "setblock 40 -60 1 stone")
        room.run("fill 40 -60 0 40 -50 0 ladder[facing=south]", "fill 40 -60 -1 40 -50 -1 stone", "fill 40 -60 1 40 -60 1 air")
        room.run("fill 49 -61 -2 56 -61 30 stone", "fill 49 -60 -2 56 -60 30 glass hollow", "fill 50 -60 -1 55 -60 29 water", "fill 50 -59 -1 55 -59 29 air")
        room.run("fill 60 -60 0 64 -60 30 stone_slab", "fill 70 -61 0 74 -61 30 soul_sand", "fill 80 -61 0 84 -61 30 stone")

        def walk(name, x, step, ticks, z=0.5, before=None, after=None, y=floor, **more):
            room.put(alice, x, y, z)
            # Nobody hears a step from more than 16 blocks away.
            room.put(bob, x + 4, floor, z + 8, 90)
            room.wait(20)
            room.note(part="walk", name=name)
            if before:
                before()
            for number in range(ticks):
                alice.go(**(step(number) if callable(step) else step))
                room.wait()
            if after:
                after()
            room.wait(5)

        walk("stone", 0.5, {"dz": 0.2158}, 120, z=2.5)
        walk("stone, sprinting", 0.5, {"dz": 0.2806}, 100, z=2.5, before=lambda: alice.order(1), after=lambda: alice.order(2))
        walk("stone, sneaking", 0.5, {"dz": 0.0647}, 100, z=2.5, before=lambda: alice.keys(0x20), after=lambda: alice.keys(0))
        walk("grass", 12.5, {"dz": 0.2158}, 100)
        walk("carpet", 22.5, {"dz": 0.2158}, 100, y=floor + 0.0625)
        walk("ladder", 40.5, {"dy": 0.1176, "ground": False}, 60, z=0.8)
        walk("into water", 32.5, lambda n: {"dy": -0.15, "ground": False}, 12, y=floor + 0.5)
        walk("water to the knees", 52.5, {"dz": 0.12}, 60)
        walk("slab and stone", 62.5, {"dz": 0.2158}, 60, y=floor + 0.5)
        walk("soul sand", 72.5, {"dz": 0.1}, 100, y=floor - 0.125)
        walk("stairs of slabs", 82.5, lambda n: {"dz": 0.2158, "dy": 0.5 if n % 10 == 9 else 0.0}, 60)
        walk("backwards and forwards", 0.5, lambda n: {"dz": 0.2158 if n % 20 < 10 else -0.2158}, 80, z=2.5)
        walk("swim", 32.5, {"dz": 0.196, "ground": False}, 80, y=floor - 1.5, before=lambda: alice.order(1), after=lambda: alice.order(2))
        room.put(bob, 3.5, floor, 0.5, 90)
        room.run("effect give Alice minecraft:instant_health 1 5 true")
        # Falls of several heights onto stone.
        for height in (1, 2, 3, 3.5, 4, 5, 7, 9, 14):
            room.server.send("effect give Alice minecraft:instant_health 1 5 true")
            room.put(alice, 0.5, floor + height, 2.5)
            room.wait(25)
            room.note(part="fall", height=height)
            steps = int(height / 0.5)
            for _ in range(steps - 1):
                alice.go(dy=-0.5, ground=False)
                room.wait()
            alice.go(dy=floor - alice.place[1], ground=True)
            room.wait(12)
        room.run("effect give Alice minecraft:instant_health 1 5 true")
        # Placing and breaking, in both modes.
        for mode in ("survival", "creative"):
            room.run(f"gamemode {mode} Alice")
            room.put(alice, 0.5, floor, 4.5)
            room.run("fill 0 -60 6 0 -58 7 air", "setblock 0 -60 7 stone")
            for item in GROUPS:
                room.run("fill 0 -60 6 1 -58 6 air", "setblock 0 -61 6 grass_block", f"item replace entity Alice weapon.mainhand with {item} 2")
                room.note(part="place", item=item, mode=mode)
                if item in ("ladder", "lever"):
                    alice.use_on((0, -60, 7), face=2, point=(0.5, 0.5, 0.0))
                elif item == "water_bucket":
                    alice.turn(0, 60)
                    alice.use()
                else:
                    alice.use_on((0, -61, 6))
                room.wait(6)
                if mode == "creative":
                    room.note(part="break", item=item, mode=mode)
                    alice.dig(probe.START_DIG, (0, -60, 6))
                    room.wait(4)
        # A place that is refused: inside oneself, and inside Bob.
        room.run("gamemode survival Alice", "item replace entity Alice weapon.mainhand with stone 9")
        room.put(alice, 0.5, floor, 4.5)
        room.put(bob, 0.5, floor, 6.5)
        room.wait(5)
        for name, z in (("into oneself", 4), ("into Bob", 6), ("free", 8)):
            room.note(part="refused", name=name)
            alice.use_on((0, -61, z))
            room.wait(6)
        # How far off a step, a placed block and a broken one are heard and seen.
        for far in (15.5, 16.5, 31, 33, 47, 49, 63, 65):
            room.put(carol, 0.5 + far, floor, 6.5)
            room.run("fill 0 -60 6 0 -60 9 air", "item replace entity Alice weapon.mainhand with stone 9")
            room.wait(20)
            room.note(part="heard from", far=far)
            alice.use_on((0, -61, 6))
            room.wait(5)
            for _ in range(20):
                alice.go(dz=0.2158)
                room.wait()
            room.put(alice, 0.5, floor, 4.5)
            room.wait(4)

    def cracks(room):
        alice, bob, carol = three(room)
        room.put(alice, 0.5, floor, 0.5)
        room.put(bob, 3.5, floor, 0.5)
        room.put(carol, 0.5, floor, 20.5)
        room.wait(10)

        def dig(name, block, item, ticks, end, at=(0, -60, 2), during=None):
            room.run(f"setblock {at[0]} {at[1]} {at[2]} air", f"setblock {at[0]} {at[1]} {at[2]} {block}")
            room.run("item replace entity Alice weapon.mainhand with " + (item or "air"))
            room.wait(5)
            room.note(part="dig", name=name, block=block, item=item, ticks=ticks, end=end)
            alice.dig(probe.START_DIG, at)
            for number in range(ticks):
                room.wait()
                alice.swing()
                if during:
                    during(number)
            if end is not None:
                alice.dig(end, at)
            room.wait(30)

        dig("to the end", "stone", "wooden_pickaxe", 23, probe.STOP_DIG)
        dig("by hand", "stone", None, 150, probe.STOP_DIG)
        dig("given up", "stone", None, 60, probe.ABORT_DIG)
        dig("stopped too early", "stone", "wooden_pickaxe", 10, probe.STOP_DIG)
        dig("stopped at 0.6", "stone", "wooden_pickaxe", 14, probe.STOP_DIG)
        dig("stopped at 0.75", "stone", "wooden_pickaxe", 17, probe.STOP_DIG)
        dig("never ended", "stone", "wooden_pickaxe", 60, None)
        dig("dirt", "dirt", None, 15, probe.STOP_DIG)
        dig("bedrock", "bedrock", None, 40, probe.ABORT_DIG)
        dig("at once", "short_grass", None, 2, None)
        dig("another tool", "stone", "wooden_pickaxe", 30, probe.STOP_DIG, during=lambda n: n == 8 and alice.held(3))
        alice.held(0)
        dig("another block", "stone", "wooden_pickaxe", 10, None)
        room.run("setblock 1 -60 2 stone", "item replace entity Alice weapon.mainhand with wooden_pickaxe")
        room.note(part="dig", name="and the next one")
        alice.dig(probe.START_DIG, (0, -60, 2))
        room.wait(8)
        alice.dig(probe.START_DIG, (1, -60, 2))
        room.wait(40)
        alice.dig(probe.ABORT_DIG, (1, -60, 2))
        room.wait(10)
        dig("the block goes away", "stone", None, 40, probe.ABORT_DIG, during=lambda n: n == 20 and room.server.send("setblock 0 -60 2 air"))
        dig("walks away", "stone", None, 60, None, during=lambda n: n == 20 and room.put(alice, 0.5, floor, -20.5))
        room.put(alice, 0.5, floor, 0.5)
        room.wait(5)
        room.run("effect give Alice minecraft:mining_fatigue 1 0 true", wait=50)
        for far in (16, 24, 30, 31, 31.9, 32.1, 33, 34, 40, 60):
            room.put(carol, 0.5, floor, 2.5 + far)
            room.wait(20)
            dig("seen from", "dirt", None, 10, probe.ABORT_DIG)
            room.note(part="seen from", far=far)
        for mode in ("adventure", "spectator", "creative"):
            room.run(f"gamemode {mode} Alice")
            dig("in " + mode, "stone", None, 20, probe.ABORT_DIG)
        room.run("gamemode survival Alice")
        room.run("setblock 0 -60 2 obsidian", "item replace entity Alice weapon.mainhand with air")
        room.note(part="dig", name="leaves while digging")
        alice.dig(probe.START_DIG, (0, -60, 2))
        room.wait(500)
        alice.leave()
        room.wait(30)

    def chest(room):
        alice, bob, carol = three(room)
        room.put(alice, 0.5, floor, 0.5)
        room.put(bob, 1.5, floor, 0.5)
        room.put(carol, 2.5, floor, 0.5)
        room.run("setblock 0 -60 2 chest", "setblock 2 -60 2 barrel", "setblock 4 -60 2 chest[type=left]", "setblock 5 -60 2 chest[type=right]")
        room.run("setblock 1 -60 -2 furnace", "setblock 3 -60 -2 hopper", "setblock 5 -60 -2 dispenser", "setblock 0 -60 -2 crafting_table")
        for name, at, slot in (("chest", (0, -60, 2), 27), ("barrel", (2, -60, 2), 27), ("double chest", (5, -60, 2), 54), ("furnace", (1, -60, -2), 3), ("hopper", (3, -60, -2), 5), ("dispenser", (5, -60, -2), 9)):
            x, y, z = at
            room.run("clear @a", f"item replace block {x} {y} {z} container.0 with stone 32", f"item replace block {x} {y} {z} container.1 with coal 10", "item replace entity Alice hotbar.0 with iron_ingot 7")
            room.run("item replace entity Alice weapon.mainhand with air", "item replace entity Alice hotbar.3 with iron_ingot 7", "item replace entity Bob inventory.0 with dirt 5")
            hotbar = slot + 27 + 3

            def step(name, *doing, wait=6):
                room.note(part="window", name=name)
                for one in doing:
                    one()
                room.wait(wait)

            for bot in (alice, bob):
                room.note(part="window", name=f"{bot.name} opens the {name}")
                bot.use_on(at)
                room.wait(10)
            step("takes a stack", lambda: alice.click(0))
            step("puts one down", lambda: alice.click(2, button=1))
            step("puts one down again", lambda: alice.click(2, button=1))
            step("puts the rest back", lambda: alice.click(0))
            step("shift from the block", lambda: alice.click(0, mode=1))
            step("shift from the hand", lambda: alice.click(hotbar, mode=1))
            step("by number", lambda: alice.click(1, button=5, mode=2))
            step("drops one", lambda: alice.click(2, mode=4))
            step("both in one tick", lambda: alice.click(2), lambda: bob.click(2))
            step("the other puts it", lambda: bob.click(1), lambda: alice.click(1))
            step("only in the own rows", lambda: alice.click(slot))
            step("a hopper or a command", lambda: room.server.send(f"item replace block {x} {y} {z} container.0 with gold_ingot 3"))
            step("a stranger looks in", lambda: carol.use_on(at), wait=10)
            step("with an old number", lambda: bob.click(0, state=0))
            step("closes", alice.close)
            step("the last one closes", bob.close, carol.close)
            for bot in (alice, bob, carol):
                bot.click(-999)
        # The block goes while two look.
        alice.use_on((0, -60, 2))
        bob.use_on((0, -60, 2))
        room.wait(10)
        room.note(part="window", name="the chest goes")
        room.run("setblock 0 -60 2 air", wait=20)
        # What others hear of commands.
        room.run("gamerule send_command_feedback true", "op Alice", "op Carol", wait=10)
        for line in ("gamemode creative Bob", "gamemode creative", "time set 6000", "give Bob stone", "tp Bob 1 -60 1", "kill Carol", "gamemode survival Bob"):
            room.note(part="command", line=line)
            alice.act("command", (0x06, probe.lan.string(line)))
            room.wait(10)
        room.note(part="command", line="from the console")
        room.run("gamemode creative Bob", "time set 6000", wait=10)

    def sleep(room):
        bots = three(room, "Dan")
        alice, bob, carol, dan = bots
        beds = {}
        for number, bot in enumerate(bots):
            x = 4 * number
            room.run(f"setblock {x} -60 3 red_bed[facing=south,part=foot]", f"setblock {x} -60 4 red_bed[facing=south,part=head]")
            beds[bot.name] = (x, -60, 3)
        room.run("gamerule advance_time true")

        def night(name, time="midnight", weather="clear"):
            room.run(f"weather {weather}", f"time set {time}")
            for number, bot in enumerate(bots):
                if not bot.gone.is_set():
                    room.put(bot, 4 * number + 0.5, floor, 1.5)
            room.wait(20)
            room.note(part="sleep", name=name)

        def lie(bot, wait=10):
            room.note(part="lies down", name=bot.name)
            bot.use_on(beds[bot.name])
            room.wait(wait)

        def rise(bot, wait=10):
            room.note(part="gets up", name=bot.name)
            bot.order(probe.LEAVE_BED)
            room.wait(wait)

        night("one of four")
        lie(alice, 130)
        rise(alice)
        night("all four, one after another")
        for bot in bots:
            lie(bot, 20)
        room.wait(140)
        night("two of four, one gets up again")
        lie(alice, 30)
        lie(bob, 30)
        rise(alice, 30)
        rise(bob)
        night("day: nobody can")
        room.run("time set noon")
        lie(alice, 20)
        night("a spectator does not count")
        room.run("gamemode spectator Dan")
        for bot in (alice, bob, carol):
            lie(bot, 20)
        room.wait(140)
        room.run("gamemode survival Dan")
        night("becomes a spectator while they sleep")
        for bot in (alice, bob, carol):
            lie(bot, 20)
        room.run("gamemode spectator Dan", wait=140)
        room.run("gamemode survival Dan")
        night("one who just died")
        for bot in (alice, bob):
            lie(bot, 20)
        room.run("kill Dan")
        room.wait(1)
        lie(carol, 140)
        dan.respawn()
        room.wait(20)
        night("one dies while they sleep")
        for bot in (alice, bob, carol):
            lie(bot, 20)
        room.run("kill Dan", wait=140)
        dan.respawn()
        room.wait(20)
        night("one of them is hurt")
        for bot in (alice, bob):
            lie(bot, 20)
        room.run("damage Alice 1", wait=30)
        rise(bob)
        night("a dead one")
        room.run("kill Dan", wait=30)
        for bot in (alice, bob, carol):
            lie(bot, 20)
        room.wait(140)
        room.note(part="sleep", name="the dead one comes back")
        dan.respawn()
        room.wait(20)
        for bot in (alice, bob, carol):
            rise(bot)
        for share in (50, 51, 25, 0, 101):
            room.run(f"gamerule players_sleeping_percentage {share}")
            night(f"share {share}")
            lie(alice, 130)
            lie(bob, 130)
            rise(alice)
            rise(bob)
        room.run("gamerule players_sleeping_percentage 100")
        night("thunder in the day", "noon", "thunder")
        for bot in bots:
            lie(bot, 5)
        room.wait(140)
        night("rain at night", "midnight", "rain")
        for bot in bots:
            lie(bot, 5)
        room.wait(140)
        night("the last one leaves the game")
        for bot in (alice, bob, carol):
            lie(bot, 20)
        room.note(part="sleep", name="Dan leaves")
        dan.leave()
        room.wait(140)
        night("one comes while they sleep")
        lie(alice, 20)
        lie(bob, 20)
        room.note(part="sleep", name="Dan comes")
        dan, = room.join("Dan")
        bots[3] = dan
        room.wait(30)
        lie(carol, 40)
        room.put(dan, 12.5, floor, 1.5)
        room.wait(5)
        lie(dan, 140)
        for bot in (bob, carol, dan):
            bot.leave()
        room.wait(10)
        bots[:] = [alice]
        night("alone")
        lie(alice, 140)

    def shut(room):
        """What everybody gets when the server closes."""
        for bot in three(room):
            bot.quiet = True
        room.wait(5)
        room.note(part="closes")
        room.server.send("stop")
        for bot in list(room.bots.values()):
            bot.gone.wait(30)

    def edges(room):
        """Where a waypoint changes its kind, how far a direction turns before it is told again, and a receiver who moves."""
        alice, bob, carol = three(room)
        room.put(carol, 0.5, floor, -3.5)

        def put(bot, x, y, z, name, wait=8, **more):
            room.note(part="edge", name=name, who=bot.name, at=[x, y, z], **more)
            room.put(bot, x, y, z)
            room.wait(wait)

        put(alice, 0.5, floor, 0.5, "begin")
        for far in (328, 330, 331, 331.5, 331.9, 332.1, 332.5, 333, 334, 336):
            put(bob, 0.5, floor, 20.5, "near")
            put(bob, 0.5, floor, 0.5 + far, "from near", far=far)
            put(bob, 0.5, floor, 1000.5, "far")
            put(bob, 0.5, floor, 0.5 + far, "from far", far=far)
        put(bob, 0.5, floor, 1000.5, "far")
        put(bob, 0.5, floor + 200, 0.5 + 290, "from far, higher up")
        put(bob, 0.5, floor + 200, 0.5 + 250, "from far, higher up")
        # A direction that turns bit by bit.
        put(bob, 0.5, floor, 1000.5, "far")
        for number in range(1, 60):
            put(bob, 0.5 + number, floor, 1000.5, "turns", wait=3)
        # A long way at once among the directions, and one chunk or two.
        put(bob, 1000.5, floor, 0.5, "a quarter")
        put(bob, 0.5, floor, 200.5, "chunk")
        put(bob, 0.5, floor, 216.5, "one chunk on")
        put(bob, 0.5, floor, 248.5, "two chunks on")
        put(bob, 16.5, floor, 264.5, "one chunk across")
        put(bob, 0.5, floor + 200, 264.5, "only up")
        # Where a block becomes a chunk: the corner and the sides of what Alice sees.
        for x, z in [(0.5, 16 * n + 8.5) for n in range(6, 14)] + [(16 * n + 8.5, 16 * n + 8.5) for n in range(4, 12)] + [(16 * 8 + 8.5, 16 * n + 8.5) for n in range(1, 9)]:
            put(bob, 0.5, floor, 1000.5, "far")
            put(bob, x, floor, z, "view", wait=14)
        # Now Alice moves and Bob stands.
        put(bob, 0.5, floor, 20.5, "near")
        put(alice, 0.5, floor, -11.5, "receiver a little off")
        put(alice, 0.5, floor, -180.5, "receiver off")
        put(alice, 0.5, floor, -400.5, "receiver far off")
        for number in range(1, 20):
            put(alice, 0.5 + number, floor, -400.5, "receiver turns", wait=3)
        put(alice, 0.5, floor, -180.5, "receiver comes")
        put(alice, 0.5, floor, 0.5, "receiver is back", wait=20)
        put(bob, 0.5, floor, 60.5, "near")
        room.note(part="edge", name="both walk")
        for _ in range(30):
            alice.go(dx=0.2)
            bob.go(dx=-0.2)
            room.wait()
        room.note(part="edge", name="looks")
        alice.turn(90)
        room.wait(5)
        room.note(part="edge", name="jumps")
        for dy in (0.42, 0.33, 0.25, 0.16, 0.08, 0.0, -0.08, -0.15, -0.23, -0.3, -0.48):
            bob.go(dy=dy, ground=dy == -0.48)
            room.wait()
        room.wait(5)
        # Who is hidden when the other comes.
        room.run("item replace entity Bob armor.head with carved_pumpkin")
        room.note(part="edge", name="comes to somebody hidden")
        dan, = room.join("Dan")
        room.wait(20)
        room.note(part="edge", name="sneaks in a low place")
        room.run("item replace entity Bob armor.head with air")
        room.run("setblock 2 -59 30 stone_slab[type=top]")
        bob.order(1)
        room.wait(5)
        bob.order(2)
        room.run("gamemode spectator Alice", "gamemode spectator Bob", "gamemode spectator Carol", wait=10)
        room.note(part="edge", name="all look on but Dan")
        room.run("gamemode creative Alice", wait=10)

    waypoints.settings = edges.settings = {"view-distance": "12"}
    return {"edges": edges, "waypoints": waypoints, "noises": noises, "cracks": cracks, "chest": chest, "sleep": sleep, "shut": shut}
