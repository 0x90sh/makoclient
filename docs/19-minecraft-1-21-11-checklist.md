# Vanilla 1.21.11 checklist

The same list as [the 1.8.9 checklist](13-vanilla-checklist.md), item for item, so the two versions can be compared. Rows marked **1.9+** have no 1.8.9 counterpart. [17-minecraft-1-21-11.md](17-minecraft-1-21-11.md) is the technical plan behind it.

Status: ✅ done · 🟡 partly · ⬜ not started. Parity column: how we prove it matches Java (trace = recorded 1.21.11 client trace in `mako-difftest`, server = test server, visual = side-by-side screenshot). Score: ✅ counts 1, 🟡 counts ½.

Rules from the 1.21.11 plan apply: packet layouts from public documentation only, no Mojang code or assets in the repo, and behaviour a server can see needs a `mako-difftest` check against real Java before it is ticked.

First filled in on 2026-12-10 from main at #229.

## Score

| Area | 1.8.9 | 1.21.11 |
| --- | --- | --- |
| 1. Movement and physics | 96 % | 79 % |
| 2. Combat | 86 % | 75 % |
| 3. World and blocks | 73 % | 73 % |
| 4. Entities | 97 % | 61 % |
| 5. Inventory and items | 82 % | 70 % |
| 6. HUD | 85 % | 77 % |
| 7. Screens and menus | 76 % | 71 % |
| 8. Sound | 93 % | 71 % |
| 9. Network and protocol | 88 % | 77 % |
| 10. Client basics | 86 % | 79 % |
| **All** | **83 %** | **72 %** |

Update the score when a row changes.

## 1. Movement and physics

| Item | Status | Parity | Who |
| --- | --- | --- | --- |
| Walk, sprint, sneak, jump, strafe; poses: sneak in and out, forced crouch under a top slab and the stand-up after it, sneak from a sprint (the sprint keeps running), sneak in the air; not yet: crawling under a 0.6 block ceiling | 🟡 | trace (15 scenarios, plus 5 in `1.21.11-poses`; flying and sneaking in `1.21.11-creative-flight`) | |
| Water, lava, ladder, web, soul sand, slime, ice, honey, powder snow | 🟡 | | |
| Stairs, slabs, snow layers, fences and wall posts (step-up, collision: all stair shapes, bottom, top and double slabs, snow layers 1 to 8 up and down, fence posts and the arms of a fence line, wall posts; fence gates, wall arms and trapdoors not checked) | ✅ | trace (`1.21.11-stairs`, 8 scenarios; `1.21.11-terrain`, 15 scenarios; `slab_step`); Grim routes `stairs`, `stairs-jump`, `slabs`, `snow-steps`, `fence-walk` | |
| Knockback received (standing, sprinting, sneaking); explosions not yet | 🟡 | trace (`knockback_*`) | |
| Movement and Player Command packets (position, look, ground flags and Player Input bits tick for tick in every set; Player Command start and stop sprinting with their ids, byte for byte after the entity id, in the same order as vanilla: input, command, movement; the commands for elytra and riding jumps are checked in their own rows) | ✅ | trace (`1.21.11-commands`, 6 scenarios with the wire bytes: sprint toggles, sprint jump, sprint into a wall, sneak cycle, sneak out of a sprint, release and re-press); ids from the protocol wiki (Player Command: 1 start sprinting, 2 stop sprinting); Grim route `sprint-toggle` | |
| Potion effects on movement (speed, slowness, jump boost, levitation, slow falling, blindness); effect and attribute arrival delays | ✅ | trace (`1.21.11-effects`, 14 scenarios) | |
| Using an item while moving (eat, drink, bow, crossbow, shield, spyglass, trident): `use_effects` slowdown, no sprint start while using (a running sprint goes on) | ✅ | trace (`1.21.11-use`, 16 scenarios) | |
| Sprint-hit slowdown and sprint reset | ✅ | trace (`sprint_hit*`, `walk_hit`) | |
| Creative flying (double-jump toggle and its 7 tick window, flying speed and sprint, up and down keys, walls and ceilings, landing ends the flight on the tick it lands, fall distance, standing pose while sneaking, flying through water) | ✅ | trace (`1.21.11-creative-flight`, 20 scenarios); Grim route `creative-flight` | |
| Attributes from Update Attributes reach the physics (movement speed without the server's sprint modifier, gravity, jump strength, step height, attack speed, ranges, safe fall); `scale` does not resize the hitbox yet | 🟡 | trace (`speed_added_while_walking`) | |
| Fall distance and damage hand-off (the client's fall distance every tick; the server's side with the same packets: every downward step counts, landing included, damage is `floor((distance - 3) * scale)` with slime 0, hay and honey 0.2, so a drop of exactly 4 costs 1 hp and 9.5 onto a slab costs 6; water and cobweb end the fall, slime bounces; the server's motion packet after any damage stops the client's walk dead; the real server answers a landing one or two ticks later, both accepted; ladders, vines, powder snow, beds and the server's vertical motion value are not checked) | ✅ | trace (`1.21.11-fall`, 19 scenarios: drops of 3, 4, 5, 7, 10, 15, 20 blocks, fractional drops onto slabs and snow, sprint, water, cobweb, slime, honey, hay); Grim routes `fall-damage`, `fall-hay`, `fall-slime`, `fall-ground` | |
| Riding (boats, minecarts, horses): Set Passengers mounts and dismounts at any distance, the steered boat (paddles, water, land, ice, air, sinking, splashing down, walls), the rider's seat, look and packets, sneak asks the server, standing on the boat after getting off, minecart rider (done); horse, pig and strider control, horse jump, mount health and jump bar not yet | 🟡 | trace (`1.21.11-ride`, 18 scenarios) | |
| Entity pushing (players, mobs, boats, minecarts; team collision rules; spectators and riders are not pushed; baby and `scale` sizes not yet) | ✅ | trace (`1.21.11-push`) | |
| **1.9+** Swimming, crawling and the shrunken hitbox (swim start and stop, sprint-swim speed and steering, sneak dive, ledge hop, shallow water drops sprint, crawl under a one-block gap, forced crouch under 1.5, crawl slowdown; flowing water heights and currents (sloped flow, against the flow, falling water, jumping in a current), bubble columns up and down) | ✅ | trace (`1.21.11-swim`, 26 scenarios; `1.21.11-swim-more`, 8 bubble column scenarios; `1.21.11-flow`, 9 flowing water scenarios); Grim routes `bubble-column`, `water-current` | |
| **1.9+** Remote players' swim lean and the camera's eye height easing between poses (drawing, not physics; no trace yet) | ⬜ | | |
| **1.9+** Elytra gliding and firework boost (start, glide physics, rockets, water, ladder, walls, landing, creative flight glide and double-tap toggle, vines) | ✅ | trace (`1.21.11-elytra`, 11 scenarios; `1.21.11-elytra-more`, 7 scenarios) | |
| **1.9+** Riptide trident (launch in water, hop, spin attack pose and hit check; launch and start in the rain: the use rules take the wet flag the real client recorded, so the rain, the roof and the tick the rain starts are pinned; the game's own rain test, `Weather::rains_on`, is checked by its unit tests only) | ✅ | trace (`1.21.11-riptide`, 12 scenarios; `1.21.11-riptide-rain`, 14 scenarios: rain ramp, roof, start edge at ticks 19, 20 and 21, rain stopping) | |

## 2. Combat

| Item | Status | Parity | Who |
| --- | --- | --- | --- |
| Pick target under crosshair (entity interaction range attribute, creative +2, blocks in front) | ✅ | trace (`reach_*`) | |
| Attack packet and arm swing in vanilla order, miss swing, hold does not repeat | ✅ | trace (`cd_*`) | |
| **1.9+** Attack cooldown: charge, reset on attack, miss and held item change; attack indicator under the crosshair or next to the hotbar (`attackIndicator` option, full sprite on a living target); sweep damage, particle and sound come from the server | ✅ | trace (`cd_*`) | |
| Mobs and objects as targets with real hitbox sizes, including baby and `scale` sizes | ✅ | trace (`reach_mob_*`, `1.21.11-entity-use`) | |
| Block digging on left click | ✅ | trace (`1.21.11-digging`) | |
| Right click use in the air (use packet with sequence, release): main hand first, then the off hand when the main hand did not start (`offhand_sword`, `offhand_food`), empty hands send nothing, repeat every 4 ticks while held, release packet, double click | ✅ | trace, byte for byte: hand, sequence and the look in the Use Item packet (20 of the 21 scenarios in `1.21.11-use`, `trident_walk` keeps an older recording without bytes: eat, drink, bow with and without arrows, crossbow, shield, spyglass, trident, `eat_look`, `bow_look_up`, `offhand_food`, `empty_hand`, `click_twice`) | |
| Eat, drink, bow draw and release: hold, retry every 4 ticks, release packet, server ends a meal (first-person eat and draw animations not yet) | 🟡 | trace (`1.21.11-use`) | |
| **1.9+** Shield block: raise delay (5 ticks), block angle, lower on release, off hand, axe cooldown with retry every 4 ticks (done); raised shield pose in the hand not yet | 🟡 | trace (`1.21.11-shield`) | |
| **1.9+** Off hand: swap (F), use from the off hand (done, `offhand_sword`), off-hand item drawn | 🟡 | trace (`1.21.11-shield`) | |
| Block placement on a face (sequence, cursor, inside-player check) | ✅ | trace (`1.21.11-placement`) | |
| Directional placement states (stairs, slabs, logs, doors, beds, trapdoors, buttons, rails) | 🟡 | trace + final oracle-visible server replay (`1.21.11-placement`: `stairs_*`, `slabs_*`, `audit_slab_separated_merge`, `audit_slab_separated_merge_down`, `logs_*`, `doors_*`, `beds_*`, `trapdoors_*`, `buttons_*`, `rails_*`, `powered_rail_*`, `detector_rail_*`, `activator_rail_*`) | exact cursor-y 0.5 ties, side-click door-hinge aiming, top-half stair corners, waterlogged placement/support states, support requirements, unrecorded rail-network reorientation, post-placement reconfiguration of existing neighboring stairs, vanilla clientbound block-update ordering/packing/duplication relative to BlockChangedAck, and client-side optimistic predicted placement states remain unpinned |
| Right click on entities: Interact At then Interact for each hand, then the held item; armor stand takes Interact At, villagers and adult wandering traders take Interact and swing, and boats, minecarts, horse-family mounts, camels, saddled pigs/striders, harnessed happy ghasts and item frames use their traced sneak/saddle/tame/baby/item state. Nautilus use and item-specific feeding/lead/shearing interactions are not yet pinned | 🟡 | trace (`1.21.11-interact`, `1.21.11-entity-use`) | |
| Right click on blocks with an action (doors, trapdoors, buttons, levers, gates, beds) | ✅ | trace (`1.21.11-placement`) | |
| Hurt animation, red flash, damage tilt: the camera rolls for 10 ticks after damage (-sin(f^4 pi) x 14 degrees, turned to the side of the hit, scaled by the Damage Tilt option), the model flash and limb swing of others start on Hurt Animation and Damage Event and last 10 ticks. No screen-wide red flash (vanilla has none). Not yet: flash strength not compared with 1.21.11 (it is the 1.8.9 value), no own model in third person, dying roll | 🟡 | trace (`1.21.11-hurt`: `hurt_time` countdown and hit direction from four sides and three view angles); unit tests on the roll curve | |
| Critical and enchanted hit particles (Animate action 4 and 5 and the Particle packet; the burst numbers are from the 1.8.9 system, not checked against a 1.21.11 trace). The client spawns none on its own hits (`crit_particles`) | 🟡 | | |
| Projectiles: arrows (plain, spectral, tipped), tridents, snowballs, eggs, ender pearls, bottles o' enchanting and splash potions spawn, fly on the client between server updates (wiki gravity and drag, water drag, block trace; server positions blended in over 3 ticks), stick in blocks with the quiver (the server's `in ground` metadata wins), a loyalty trident returns through blocks (no-clip flag; the homing on the thrower is an estimate), drawn from `arrow.png`, `spectral_arrow.png`, `tipped_arrow.png`, `trident.png` and the item sprite from the player's jar. Bow and trident release are traced (`1.21.11-use`); thrown items send Use Item and repeat every 4 ticks while held. Not yet: the arm swing after a throw (not traced), flight not checked against a 1.21.11 recording, trident glint, tipped arrow colour particles and the crit trail, entity hits on the client (the server removes the projectile) | 🟡 | unit tests; release trace (`1.21.11-use`) | |

## 3. World and blocks

| Item | Status | Parity | Who |
| --- | --- | --- | --- |
| Chunk loading, block changes, explosions | ✅ | | |
| Block rendering (cubes, cutout, translucent) | ✅ | | |
| Non-cube block models from the player's blockstates and models | ✅ | | |
| Smooth lighting, ambient occlusion, sky and block light | 🟡 | measured through the biome scenes (run 50327943997 real, ours with lavapipe): grass tops, spruce leaves and the sky match within 2 to 5 of 255, so flat sunlit light is right, but our world reads about 4 % darker on grass. Oak and birch leaves are still about 15 % brighter than the real client's (corner shading next to leaves was added, it closed about half the gap). Block light, torches, caves and night are not compared | |
| Biome colours (grass, foliage, water) | ✅ | visual: 15 biomes (plains, swamp, jungle, desert, snowy plains, warm and cold ocean, forest, birch forest, dark forest, badlands, cherry grove, mangrove swamp, savanna, pale garden), real 1.21.11 oracle run 50327943997 against ours on lavapipe, per-region mean RGB, largest channel difference out of 255: grass 3.9 mean (worst 5.0), spruce leaves (fixed tint) 2.6 (4.6), water 6.6 (8.5, swamp 2.8, mangrove 3.8). Colours are read at run time from the player's jar (colour maps, biome JSON, 5x5 blend, dark forest and swamp modifiers, birch, spruce and lily pad fixed tints); Chunk Biomes updates the tint. Gaps: water differs most in blue (translucency, not tint); oak and birch leaf regions differ by about 9 because of leaf shading, see the lighting row; particles still use flat tints | |
| Sky colour and fog from the biome | ✅ | visual: same runs, sky near the horizon (sky low) 2.9 mean (worst 8.0) and the sky 9 degrees up (sky high) 2.7 mean (worst 9.4) over 15 biomes; looking up in six biomes (run 50327943997 u_ scenes) 2.2 mean (worst 6.0). The harness serves the real client's default view distance 12; at 8 the haze was 15 off, so the fog start follows render distance. Gaps: pale garden is off by 6 to 9 (blue too low in fog and sky), the plains frame of the real run is an outlier from the first-frame weather transient (the u_plains frame matches within 1), no clouds in these scenes, underwater fog colour is not biome based | |
| Weather: Game Event rain and thunder levels (ramp, sky, fog and cloud darkening), rain and snow streaks by biome name and height (temperature from a table of the 1.21.11 biome names, no noise), splashes, rain sounds, lightning bolt flash and thunder on the Add Entity packet, Weather Effect Radius and Hide Sky Flashes options. Bolt shape and flash are the 1.8.9 ones. Not done: no frozen-ocean temperature noise, modded biomes count as plains | 🟡 | | |
| Block breaking (progress, crack overlay, dig packets) | 🟡 | | |
| Block placing | 🟡 | | |
| Block outline (follows the block shape) | ✅ | | |
| Block entities: chests and beds as static quads (double chests, lids, signs, banners, skulls not yet) | 🟡 | | |
| Particles: break (also your own breaks), mining, and from the Particle packet crit, enchanted hit, sweep, damage indicator, smoke, explosion, cloud, flame, heart, block (walk, potion, item crack not yet) | 🟡 | | |
| Animated textures | 🟡 | visual: lava, water, magma, sea lantern, prismarine, warped and crimson stem animate from the jar's `.mcmeta` (frame time, order, interpolation). Real run 50328706229 against ours over eight frames 9 ticks apart: mean colour difference lava 11.5, water 8.9, magma 5.2, sea lantern 10.9 (the 4 to 7 % darker offset again), prismarine 9.5, stems 3.5 and 5.4; the amount of change between frames matches (lava 18.3 real, 19.1 ours; sea lantern frame difference 7060 to 10092 real, 8042 to 11097 ours). Not matching: fire and soul fire are about 28 off (ours brighter), and the soul campfire flame is drawn on a black square. Phase cannot be matched (the real client starts counting at its own start) | |

## 4. Entities

| Item | Status | Parity | Who |
| --- | --- | --- | --- |
| Track spawn, move, look, teleport, destroy | ✅ | | |
| Interpolated movement | 🟡 | | |
| Player model: classic and slim (slim is drawn on the wide model), outer layers | 🟡 | visual: oracle mannequin with the default Alex skin, standing, against our default-skin player (scenario 12 frame d, run 49911160568, lavapipe): 2.89 % mean diff, 6.38 % pixels off, mostly the missing ground shadow. Crouching (lean, lower body, 0.125 block drop) is drawn and compared with the same frames (5.25 % / 10.12 %). Swimming, outer layers on a downloaded skin and the classic model are not compared | |
| Skins and capes | 🟡 | | |
| Name tags (players, custom-named mobs, armour stands; team colour and visibility; below-name line; no crosshair-only mob names, ASCII glyphs only) | 🟡 | visual: oracle scenario 14 (`1.21.11-entity-shots`, run 50322252814, our side with lavapipe on LXC 110): husks, armour stands, a pig and a cow with custom names, teams `red` (colour red, rule `never`) and `blue` (prefix, suffix, colour aqua, rule `hideForOtherTeams`), three frames. Tag boxes sit on the same pixels as the real client's (hitbox height from the size table, so a husk tag is level with an armour stand's); which tags show matches in all three frames: a named mob on the crosshair shows nothing, a `never` team hides a mob's tag, an armour stand ignores the team rule, a far tag shrinks, team prefix, suffix and colour apply to mob names. Region diff against a 5.45 % mean / 0 % pixels-off bare-sky baseline (the sky differs): `Zed` 8.06 / 5.97 %, `Reddy` 7.03 / 4.64 %, `Farmer Cow` 1.70 / 4.55 %, `Far Pig` 8.15 / 27.00 % (our husk arm differs under it); `Stand` and `Bluey` stay at 20.72 / 97.98 % and 21.22 / 98.97 % because the real text is 75 to 93 % bright (white reads 192 to 241, aqua 66,197,197) and ours is full colour: the brightness changed between frames (200 then 219 on `Stand`) and differs per tag, which fits the light level at the entity while the oracle world was still lighting up, and ours ignores light (not confirmed). Not proven: below-name scores (vanilla only shows them on players, the oracle has one), tags of other real players, light-dimmed text | |
| Player list (add, remove, update, display name, listed) | 🟡 | unit tests (Player Info Update actions, tab list layout); not compared with the real client: the oracle world has one player, so add, remove, listed and latency cannot be recorded, and a team prefix or colour on the local entry is the only display-name case vanilla commands can make (scenario 03 `tab`) | |
| Held items and armour on players (equipment packet): main and off hand items on players and mobs with the arm raised (vanilla `ArmPose.ITEM`); helmet, chestplate, leggings and boots of every material (leather dyed by `dyed_color` with its overlay, turtle helmet, copper) on players and humanoid mobs, from `textures/entity/equipment/humanoid*/`; not yet: armour trims, enchantment glint, custom `equippable` textures, a left-handed main arm | ✅ | visual: oracle mannequins in iron, diamond, netherite, gold, chainmail and leather armour with sword, bow, axe, torch and apple in hand (scenario 13, run 49916711156, our side with lavapipe): region diff 5.54 % / 9.71 % and 5.25 % / 10.12 % pixels off against about 3.2 % / 3.3 % for the same view with no entity, so the armour and hand items add about 2 %. Shield in the off hand, trims and glint are not drawn (not in this row's scope) | |
| First person hand and held item | ✅ | | |
| Fire on burning entities (flame layers from the hitbox, lit model, alternating fire textures, immune types skipped; not yet: invisible or baby entities, third-person view) and the first-person fire overlay (burning flag from the server, fire resistance does not hide it, F1 does not hide it, animation timing from the pack) | 🟡 | unit tests (layer maths, overlay flag) | |
| View bobbing (walk phase, amount easing, hand and camera, option off); not yet: equip dip, eat and block poses, hand sway | 🟡 | unit tests (phase, amount, peak offsets) | |
| Mob models | 🟡 | visual: oracle scenario 12 (run 49911160568, our side with lavapipe on LXC 110), 19 entities across four frames (`mobs-a`..`mobs-d`): region diff 2.81 to 3.29 % mean, 2.70 to 3.39 % pixels off (down from 4.92 to 7.71 % / 7.23 to 13.24 %, vs ~3.2 % empty stone/sky baseline). Per-mob crops: `armour stand` 1.69 / 1.29 %, `villager` 1.89 / 2.42 %, `creeper` 2.15 / 3.37 %, `witch` 2.33 / 2.36 %, `pig` 2.59 / 3.95 %, `slime` 2.76 / 8.69 %, `iron golem` 2.85 / 2.34 %, `baby husk` 2.88 / 5.00 %, `wither skeleton` 3.07 / 2.63 %, `spider` 3.59 / 8.65 %, `sheep` 3.59 / 2.61 %, `husk` 3.72 / 4.79 %, `cow` 3.86 / 7.53 %, `chicken` 4.68 / 8.77 %, `enderman` 5.66 / 5.96 %. Implemented: `zombie`, `skeleton`, `wither_skeleton`, `husk`, `creeper`, `spider`, `enderman` (with inner jaw), `witch`, `pig`, `cow`, `sheep` (with wool overlay), `chicken` (NoCull entity pass shows legs/feet), `wolf`, `villager` (`VillagerData` type/profession/level layers), `iron_golem`, `slime` (opaque inner + translucent outer pass scaled by `Size`), `armor_stand` (base plate, sticks, optional arms, poses, armour, held items), `mannequin` (player model/skin, `ResolvableProfile`, crouch), `player`, baby scaling (`Biped`, `Quad`, `Chicken`, `Whole`), and round ground shadows (0.65 strength, radius by type and baby/slime size). Not yet: spider/enderman glowing eyes, remaining 1.21.11 mob types | |
| Objects: dropped items, XP orbs, arrows, item frames, paintings | 🟡 | visual: oracle scenario 15 (`1.21.11-entity-shots`, run 50322252814, lavapipe on LXC 110): four dropped stacks (diamond, 5 stone, diamond sword, 64 oak logs), two arrows, four item frames and one glow frame with items, two paintings, four XP orbs. Drawn and close: dropped items (stack copies, sprite and block forms), region diff 4.79 to 10.82 % mean, 9.43 to 35.31 % pixels off, limited by the bob and spin phase the real client picks at random per item. Not drawn at all: item frames and glow frames (frame row 5.81 / 24.11 %), paintings (big painting 20.73 / 75.51 %), XP orbs (the real client shows 8 small orbs, level 8 once picked up). Arrows with no motion: ours stand upright or at the wrong angle where the real client shows them at the spawn angle seen from the side (left 6.95 / 10.35 %, right 6.13 / 8.31 %). Needs: frame and painting geometry from the jar's `textures/painting/` and the frame model, orb sprite from `textures/entity/experience_orb.png`, zero-motion arrow angles | |
| Entity metadata parsed into per-entity state | 🟡 | | |
| Arm swing and hurt flash on others | 🟡 | | |

## 5. Inventory and items

| Item | Status | Parity | Who |
| --- | --- | --- | --- |
| Slot and data component decoding (37 stacks with 25+ component kinds and every slot packet of the inventory traces decode and re-encode byte for byte; click hashes for enchantments, damage, names, unbreakable) | ✅ | trace | |
| Hotbar selection and held item packet | ✅ | | |
| Item rendering in GUI (flat items from `layerN`, block/item models with `display.gui` and a depth buffer, and chests, beds and shulker boxes from their 64x64 entity textures; banners, shields, skulls and animated compass/clock still fall back to base textures or the first frame; `27_screen_items` compared side by side against oracle run 49925550104, rendered with lavapipe on LXC 110: inventory panel 6.65 % mean difference, 18.22 % of pixels differ, including the missing player preview box) | 🟡 | visual | |
| Player inventory screen (armour, off hand, 2x2 crafting; clicks settled by `1.21.11-inventory` traces, drawing compared side by side with `tools/oracle-compare.py` at 854x480, GUI scale 2: panel 2.85 % mean difference, 7.4 % of pixels differ, mostly the player model in the preview box, which is not drawn yet; armour and off hand slots with their empty-slot icons are drawn) | ✅ | trace | |
| Containers: chest, ender chest, hopper, furnace, anvil, enchanting, brewing, smithing (all 1.21.11 menu layouts drawn from the player's jar; villager and trader trading: trade list, scroll, select-trade and result clicks packet for packet with `1.21.11-trading`, drawn from the villager sheet (cropped to 276x166 in the atlas), trade buttons, arrows, scroller, "Trades" and "Farmer - Master" labels; compared side by side: 0.49 % mean difference, 0.96 % of pixels differ; with the level bar (Apprentice, 30 xp) and two discounted trades (struck-through old count, new count beside it) 0.47 % / 0.89 %; lectern: page and take-book buttons send the same container button packets as the real client (`1.21.11-lectern`), the book sheet, page buttons and Done / Take Book buttons are drawn, compared side by side: 0.91 % mean difference, 0.79 % of pixels differ; chest and furnace compared: 0.21 % / 0.68 % mean difference, 0.65 % / 1.59 % of pixels differ; loom patterns and map previews missing; singleplayer chests and barrels) | 🟡 | | |
| Click modes (pick up, place, shift-click, number keys, off hand key, drop, drag left and right, double click; player inventory, chest, hopper, dispenser, crafting table, anvil, furnace, enchanting table, brewing stand and smithing table, packet for packet with `1.21.11-inventory`; slot rules checked against what the real client's slots accept for every item; loom clicks wait for the server because its result banner is not predicted) | ✅ | trace | |
| Crafting (2x2 and table; shaped, mirrored, shapeless, transmute; result click, shift-click maximum, bucket remainders; special recipes and decorated pots missing) | 🟡 | unit test | |
| Recipe book (crafting book on the inventory and table screens: toggle, category tabs, craftable filter, search, pages, place and shift-place, ghost; vanilla sheet and sprites; no furnace books or unlock rules) | 🟡 | unit test | |
| Item tooltips (shown on hover in the inventory and container screens: name in rarity colour, enchantments in the server's `tooltip_order`, stored enchantments, lore, unbreakable; lines checked as an ordered subsequence of the real client's lines for 37 stacks in `1.21.11-components`; attributes, trims, fireworks, potions, books, banners, beehive and other component lines missing) | 🟡 | trace | |
| Creative inventory (the ten vanilla item tabs with the real client's item lists and order, from the `1.21.11-creative` oracle dump, plus search; drawn from the creative panel and tab sprites, geometry matches the real client to the pixel, compared side by side against oracle run 49925550104 (`23_screen_creative`, rendered with lavapipe on LXC 110): 5.49 % mean difference, 15.52 % of pixels differ, down from 7.6 % / 22 % now that carpets and chests render from their models; remaining differences are mostly the animated compass and minor edge shading; the saved hotbars and survival inventory tabs only draw, no operator tab; variants such as potions and enchanted books listed once without their components) | 🟡 | trace, visual | |

## 6. HUD (in game)

| Item | Status | Parity | Who |
| --- | --- | --- | --- |
| Crosshair | ✅ | | |
| Hotbar with selected slot and off-hand slot | ✅ | | |
| Hearts (absorption, poison, wither, frozen, hardcore, damage blink) and hunger effect food bar | 🟡 | unit tests; priorities from the wiki (poison over wither over absorption over freezing; freezing leaves absorption hearts alone), regeneration wave added 2026-12-16; blink timing and shake hearts and armour region against the real client (oracle run 49900477038, scenarios 01 and 11; our side rendered with lavapipe on LXC 110): after the damage and absorption command, 4.05 % mean diff / 8.59 % pixels off (poison and absorption rows); health after `damage`, 3.41 / 1.35; after `instant_damage`, 3.25 / 0.66; the hurt-flash frame two ticks later 4.74 / 5.43. Wither, frozen and hardcore hearts are not compared, so the row stays 🟡 | |
| Armour bar (from the armour attribute), air bubbles, effect icons (two rows, expiry blink, ambient without blink) | 🟡 | unit tests; neutral effects (glowing, omens) now sit in the lower row as on the wiki; expiry blink curve not documented on the wiki and effect icon order measured and matched on the real client (oracle scenario 04: 1.78 % mean diff, 0.01 % pixels off; ties 24.87 % because the world shows through the icon backgrounds); air bubbles and blink not yet matched, so the row stays 🟡 | |
| XP bar and level | ✅ | | |
| Chat (font, colours, fade, input, signed chat, chat types, Delete Chat) | 🟡 | colours, bold, italic, underline and strikethrough (JSON and `§` codes, colour code clears formats) have unit tests; text is drawn with the game font read from the player's files (stand-in TTF only when the files cannot be read; shadow, bold, italic, underline, strikethrough, obfuscated have unit tests); not yet checked in a live chat screenshot (the harness cannot type into the chat box); real-client frames (oracle run 49893138194, scenario 07): chat position (lowest line 40 px above the bottom, open or closed, #396) 2.76 % mean diff / 1.38 % pixels off with 1 line, 3.43 / 2.55 with 5, 4.17 / 3.81 with 10, 4.40 / 4.15 with 18 (open 5.72 / 8.15) on the laptop GPU; rerun with lavapipe (run 49900477038) 2.93 / 2.20, 3.57 / 3.38, 4.32 / 4.63, 4.54 / 4.97 (open 5.90 / 8.97), and the open chat input strip sits where the real one does. Input box, signed chat and fade timing not yet compared, so the row stays 🟡 | |
| Chat hover and click events (`hover_event` show_text, show_item, show_entity; `click_event` open_url with the confirm prompt, run_command, suggest_command, copy_to_clipboard; older camelCase spellings; change_page, show_dialog and custom ignored) | ✅ | unit tests | |
| Debug screen F3 | 🟡 | Text is in the game font (checked in a headless run on 2026-12-16) | |
| Held item name above the hotbar (rarity colours, custom and potion names; no italics) | ✅ | unit tests | |
| Titles and action bar | ✅ | visual: oracle frames, run 49886246646 (title) and 49893138194 (action bar, scenarios 02, 08, 09). Title 3.53 % mean diff, 1.68 % pixels off; action bar 4.02 % / 4.50 % at full strength, 3.32 % / 3.09 % in the fade, 3.19 % / 1.25 % when gone; with chat open 4.33 % / 8.92 %. Position (72 px above the bottom), 60 tick life and fade measured from the real frames (#397) | |
| Boss bars (Boss Event packet; colours, notches, 100 ms ease; darken/fog flags ignored) | 🟡 | visual, real 1.21.11 client at 854x480, GUI scale 2, our side lavapipe (oracle run 50311422227; scenarios `03`, `14_bossbar_all`, `17_bossbar_ease` in `1.21.11-shots`, commands `bossbar add/set` on the oracle's server, `tools/oracle-compare.py`): all seven colours, the solid style and notched 6, 10, 12 and 20, progress 0, 1, 25, 33, 50, 66, 75 and 100 %, two to four stacked bars with titles. Bar rectangles (364x10 px each) differ in 0 to 0.55 % of pixels (mean diff 0.01 to 0.15 %). Fixed from the measurement: the notch overlay sprites sat in the atlas rows the container sheets overwrite, so notched bars drew white or grey; they now sit in a second column above row 256 (test `atlas_sprites`). Not proven: the 100 ms ease (real frames one tick apart, 100 %, 100 %, 57 %, 15 %, 0 %, are consistent with a short linear ease but the frame times are not pinned, so the length is unmeasured), and the darken, fog and music flags (no vanilla command sets them; they stay ignored) | |
| Scoreboard sidebar and teams (number formats, team-colour slots, 15 rows) | ✅ | visual, real 1.21.11 client (oracle run 50311422227, scenario `15_sidebar_rows`, 20 scores, `tools/oracle-compare.py`): the sidebar region differs in 0.19 to 0.25 % of pixels, all of it the world behind the translucent panel; text, panel size and position match. Covered: 15 row cap (rows 18 down to 6 shown, 1 to 5 cut), tie order (Alpha, Row10, Zeta), default red numbers, `numberformat blank`, `fixed`, `styled` (green bold), a per-score `fixed` format, a per-score custom name, title colour and bold, team prefix, suffix and colour on a name (`[A] Row18 <`, blue `Row17`). Fixed from the measurement: a custom score name keeps the team prefix and suffix (`[A] Custom name <`). The tab frames use the same code for team names | |
| Tab list (list order, heads with hat, ping sprites, scores and hearts, header and footer, italic spectator names) | 🟡 | visual, real 1.21.11 client (oracle run 50311422227, scenario `16_tab_list`, one player): row background, name colour from a team, ping sprite, hearts objective after `damage` (7 hearts), integer score in yellow, spectator row (italic name, no score) differ in 1.2 to 3 % of pixels in the top rows, the rest being the world and the head. Fixed from the measurement: hearts sit 8 px apart (whole pixels, were 8.6), a spectator's head is drawn at full strength. Not proven: list order and several rows (the oracle has one player), heads with a hat and real skins (our default head is always Steve or Alex; the real client picks one of nine default skins by player id, so the head differs), header and footer (no vanilla command sets them), 80 row column layout | |
| Mako HUD mods: keystrokes, CPS, FPS, ping, direction, coordinates, compass, sprint and sneak status, playtime, clock, server, memory, speed (armour, potions, item counter, block info, inventory, paper doll not yet; no mod menu in 1.21.11) | 🟡 | | |
| F1, F2, F3 combos, F11 | ✅ | | |

## 7. Screens and menus

| Item | Status | Parity | Who |
| --- | --- | --- | --- |
| Pause menu | 🟡 | | |
| Title screen inside the client (today the launcher picks the version) | ✅ | server: vanilla 1.21.11 server, 8 rounds title → server → title → singleplayer world → title, 2026-12-16. No wgpu errors in the log; return to title 116-220 ms; RAM flat at 870-905 MB from the second return on (575 MB after the first, before the integrated server had run). Time to first title frame 352-365 ms, 1.8.9 353-363 ms (3 runs each) | |
| Singleplayer world list, create, delete, play | ✅ | | |
| Singleplayer survival loop (drops, pickup, death, respawn, day and night) | 🟡 | | |
| Singleplayer mobs and mob physics | ⬜ | | |
| Singleplayer terrain (own generator, one biome, no caves or structures) | 🟡 | | |
| Multiplayer server list (ping, MOTD, icons) | ✅ | server: vanilla 1.21.11 server, 2026-12-16: ping bars and `0ms` tooltip, 0/20 count, two-line coloured MOTD, 64x64 server icon. The out-of-date version text is only unit tested | |
| Direct connect | ✅ | server: vanilla 1.21.11 server, 2026-12-16: address entry, Join Server, joins and plays | |
| Connecting, disconnected and kicked screens | ✅ | server: vanilla 1.21.11 server, 2026-12-16: Connecting to the server..., kick reason with colour codes and wrapping, server stop (`Server closed`), connection refused, handshake timeout (`Timed out`), Reconnect and Back to Server List. Fixed in this pass: raw error text, untranslated key, lost colours, button label case | |
| Death screen | ✅ | | |
| Options: FOV, sensitivity, invert mouse, fullscreen | ✅ | | |
| Options: video settings list (every entry shown takes effect: max framerate, VSync, reduce FPS when, GUI scale, fullscreen, brightness, preset, render distance, smooth lighting, particles, mipmaps, see-through leaves, weather radius, attack indicator). Not shown until the renderer has them: biome blend, chunk builder, simulation distance, clouds, entity shadows, entity distance, cloud distance, texture filtering, anisotropic filtering, improved transparency, autosave indicator, vignette, chunk fade; their saved values stay in options.txt | 🟡 | unit tests (screen rows); each setting read in `v774_game.rs` | |
| Options: skin customization (parts and main hand sent in Client Information) | ✅ | | |
| Options: chat settings (visibility, opacity, background, width, heights, line spacing take effect; text size and delay are saved only) | 🟡 | | |
| Options: language (menus, chat and Client Information follow it; item and creative tab names stay English) | 🟡 | | |
| Options: controls (rebinding, toggle sneak and sprint, sprint window, invert X; debug binds are listed but F3 keys are fixed) | 🟡 | | |
| Options: sound volumes | ✅ | | |
| Resource packs | ⬜ | | |
| Settings saved to `options.txt` | ✅ | | |

## 8. Sound

| Item | Status | Parity | Who |
| --- | --- | --- | --- |
| Sound engine (shared `mako-audio`) | ✅ | | |
| Sounds from the 1.21.11 asset index and `sounds.json` | ✅ | | |
| Own player: steps, fall thuds, crystal chime, eating, drinking and own hurt grunt match vanilla traces; swim and splash are unit-tested only (not yet trace-compared); no jump sound | 🟡 | trace (`1.21.11-sound`: `footsteps_match_vanilla_1_21_11`, `landings_match_vanilla_1_21_11`, `eating_and_drinking_match_vanilla_1_21_11`, `hurt_sound_follows_damage_events_in_vanilla_1_21_11`) | |
| Block break and place sounds (per-block sound group table for all vanilla blocks; own break, mining tap every 4 ticks and place sounds) | ✅ | trace (`1.21.11-sound`: `every_block_sound_group_matches_vanilla_1_21_11`, `mining_taps_and_breaks_match_vanilla_1_21_11`, `placing_blocks_matches_vanilla_1_21_11`) | |
| Positional audio (server `Sound` packet event, category, volume, pitch and position match vanilla; per-entry attenuation distance is ignored) | 🟡 | trace (`1.21.11-sound`: `server_sound_packets_play_as_in_vanilla_1_21_11`) | |
| World events (level event sounds, dispenser and spawner smoke, portal, global events, delayed sounds, jukebox records with the now-playing text; doors are plain sound packets; not drawn yet: composter, bone meal, potion, eye of ender, sculk, trial spawner and vault particles; not yet compared with the real client) | 🟡 | | |
| Music (tick timers with the frequency option, fades, menu, game, creative, underwater, biome, End and dragon tracks, pale garden silence, toast; biome table is built in, not read from the registry; toast has no icon; not yet compared with the real client) | 🟡 | | |

## 9. Network and protocol

| Item | Status | Parity | Who |
| --- | --- | --- | --- |
| Offline login, compression, keep-alive, configuration state | ✅ | | |
| Online mode: Microsoft login, encryption, session join | ✅ | | |
| Every protocol 774 play packet id decodes (many are still skipped by id) | 🟡 | | |
| Signed chat: certificates, signed messages and commands, chat session | ✅ | | |
| Client brand and what the client sends in configuration and play: `minecraft:brand` is the string `vanilla` (was `mako`), sent right after Login Acknowledged and before Client Information, no `minecraft:register` or other custom payload from the client unless a Mako server asks for it; the server's brand is read | ✅ | server: `brand` route on the real Paper + Grim 1.21.11 server, Grim's `/grim profile` shows `Client Brand: vanilla` (CI `grim-1211`, `# expect-log:` line); order matches the real client's login/configuration traffic recorded by oracle-1211 (`join.json`, PR #473); unit test in `session.rs` for the wire bytes | |
| Server custom payloads: `minecraft:register`/`unregister` and unknown channels in configuration and play (vanilla ignores them; the Mako control channel answers) | 🟡 | | Gap: no real-client or real-server run sends the client a custom payload; unknown channels are ignored by unit tests and the wiki description only |
| Server resource packs (push and pop, consent prompt) | ⬜ | | |
| Mako server control channel (`mako:control`, `minecraft:register`; reset on a proxy server switch) | ✅ | unit test | |
| Respawn and dimension change on a real server: Respawn with the data-kept flags (`0x03` on `/execute in ... run tp` between overworld, Nether and End and back, `0x00` after death), world reset for the new dimension type, terrain of the new dimension shown 5 ticks after the Respawn, death respawn through Client Command (a death in the Nether respawns in the overworld) | ✅ | server: `dimension-travel` and `respawn-death` routes on the real Paper + Grim 1.21.11 server; the client log must contain each `respawn: dimension ...` line and `terrain loaded` (`# expect-log:`), Grim raises no flag across 5 dimension changes with a speed effect, sprinting and jumping after each | |
| Loading terrain screen and the data-kept flags in the windowed client (flags are logged but the local player state is reset on every Respawn; no loading screen is drawn) | 🟡 | | Gap: no real 1.21.11 client trace of a dimension change (the oracle server cannot send a Respawn yet), so the loading screen timing and what vanilla keeps client-side under `0x01`/`0x02` are not compared |
| Real client packet capture to check packet order (login, configuration, join, teleport echo, and play ticks; plus 22 vanilla codec fixtures) | ✅ | trace (`1.21.11-sound`: `net_1211`) | |

## 10. Client basics

| Item | Status | Parity | Who |
| --- | --- | --- | --- |
| Fullscreen | ✅ | | |
| Mouse: raw input, sensitivity, invert | ✅ | | |
| FPS limit and VSync from the options | ✅ | | |
| Inactivity FPS ("Reduce FPS when": minimized 10 FPS; AFK 30 FPS after a minute, 10 after ten) | ✅ | unit test | |
| Screenshots | ✅ | | |
| Crash handler and log file | 🟡 | | |
| Offered in release launcher builds (today Dev builds only) | ⬜ | | |
