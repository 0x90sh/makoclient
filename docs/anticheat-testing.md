# Anticheat testing

Goal: zero Grim flags in every scenario before anyone plays on a real network.

## Setup

The setup already exists. Full description: `docs/04-compatibility-and-performance.md`, section "Anticheat test server".

- `tools/grim-server.ps1` / `.sh`: downloads Paper 1.8.8 (PaperMC API, SHA-256 checked) and GrimAC (Modrinth, SHA-512 checked) into `.local/grim-server/` (git-ignored). Offline mode, port 25571, flat world, Grim logs every flag and never kicks.
- `tools/anticheat-test.ps1` / `.sh`: runs every `--bot` scenario and prints a table.
- `tools/grim-report.ps1` / `.sh`: counts flags per check in a log range.

Automated runs: the `Anticheat` workflow (`.github/workflows/anticheat.yml`) runs every scenario plus 10 extra `hit-stand` runs on the self-hosted runner `mako-runner` (LXC 110 on the Proxmox host, labels `mako` and `grim`). It runs nightly at 02:30 UTC (both versions, everything), by hand (Actions > Anticheat > Run workflow: `versions` = both, 1.8.9 or 1.21.11, plus scenarios and the number of extra `hit-stand` runs), and on pull requests only by label (see "When it runs"). The result table goes to the job summary and as a comment on the PR; any flag fails the job. The runner has `MAKO_ACCEPT_EULA=1` in `/home/runner/actions-runner/.env`: the founder accepted the Minecraft EULA for this runner on 2026-11-18. The runner reads `.env` only when its service starts.

Why Paper 1.8.8: most big 1.8 PvP networks run a 1.8.8 server fork, and the 1.8.9 client joins it natively, with no ViaVersion between. A newer Paper with ViaVersion changes the packets the server sees. Use `-McVersion latest` for that second setup.

Java: Paper 1.8.8 runs on Java 25 (installed here) with `java.nio` and `java.lang` opened. No Java 8 needed.

### When it runs

- 1.8.9 (live, real players): once before merge and every night. On a pull request, add the label `anticheat`. A push while the label is present runs it again. Adding any other label starts nothing and cancels nothing.
- 1.21.11 (not released to everyone yet): every night and before a release. On a pull request only with the label `anticheat-1211`. When 1.21.11 is released to everyone, it gets the 1.8.9 rule.
- Code shared by both versions counts as 1.8.9. Only `crates/mako-client-v774/src`, `crates/mako-physics-v774`, `crates/mako-world-v774` and `tools/anticheat-1211` count as 1.21.11 only. The list is in `tools/anticheat-guard.sh` and must match the `paths` of the workflow.
- The job `grim-189-before-merge` (a few seconds, no build) fails when a pull request changes a 1.8.9 or shared path and has no passing 1.8.9 Grim run for its latest commit. It turns green by itself after the labelled run passes. Docs-only and 1.21.11-only pull requests do not get this failure. It is not a required check: merge only when it is green.
- The quick CI (`ci.yml`) is unchanged and runs on every pull request. Pull requests from forks use only the `pull_request` event: no secrets, no PR comment, read-only token.

EULA: the founder accepts the Minecraft EULA by running `grim-server` with `-AcceptEula` (or `MAKO_ACCEPT_EULA=1`). Agents must not accept it for the founder.

Run with an existing build, no cargo:

```
tools\grim-server.ps1 -Background -McVersion 1.8.8
$m = @(Get-Content .local\grim-server\logs\latest.log).Count
& "$env:LOCALAPPDATA\Mako Launcher Dev\mako-client.exe" --connect localhost:25571 --name Bot --headless --bot sprint-jump --seconds 20
tools\grim-report.ps1 -FromLine $m -Player Bot
tools\grim-server.ps1 -Stop
```

Do not start the Dev client with `--help`: it ignores the flag and opens a window.

## Scenarios

| Scenario | What the bot does | Needs |
| --- | --- | --- |
| idle | stands still | |
| walk | holds forward | |
| sprint | forward + sprint | |
| sprint-jump | forward + sprint + jump | |
| strafe-circle | sprints and turns 4.5 degrees per tick | |
| sneak-edge | sneaks forward | an edge (flat world has none) |
| stairs | sprints forward | stairs (flat world has none) |
| jump-spam | forward + jump | |
| swing | swings the arm every 10 ticks | a target for real combat checks |

## Sonar (anti-bot)

`tools/sonar-test.sh` starts Velocity with the official Sonar release on `127.0.0.1` (every check on, offline mode), joins it with the headless client several times per version and fails unless Sonar logs each join as verified. It downloads both jars into `.local/sonar-server/` (git-ignored, SHA-256 checked); no jar is in the repository. Run it by hand, not in CI. 1.21.11 needs `MAKO_MINECRAFT_DIR` with `versions/1.21.11/reports`; `MAKO_CLIENT_BIN` uses an existing build.

The public release is not what every network runs. Some run a newer or changed Sonar that also pushes a resource pack and asks for cookies; a pass here does not prove a pass there.

## Results

Run on 2026-11-17: Paper 1.8.8 build 445, GrimAC 2.3.74, Dev client, 20 seconds per scenario, one player named Bot.

| Scenario | Flags | Grim check |
| --- | --- | --- |
| idle | 0 | none |
| walk | 0 | none |
| sprint | 0 | none |
| sprint-jump | 0 | none |
| strafe-circle | 0 | none |
| sneak-edge | 0 | none |
| stairs | 0 | none |
| jump-spam | 0 | none |
| swing | 0 | none |

"Clean" here means clean on a flat world. Stairs, slabs, edges, water, ladders and combat are not really exercised yet.

## Missing for full coverage

The bot only sends movement input and arm swings. These are missing, in order of value:

1. Terrain scenarios need a world with features: stairs, slabs, a ledge, water, a ladder, ice, soul sand, cobweb. Server side: a small prebuilt flat world, or a bot command that asks the server to build it. Client side: the bot needs to walk a route (a list of inputs per tick) instead of one fixed input.
2. Combat: a second bot or a server-spawned target, then the bot attacks it (use entity packet with the correct look direction). Grim checks Reach, hitbox, aim and combat packet order only with a real target.
3. Block place and break: dig, place and hotbar packets with a real held item. Needs creative or a given item.
4. Fall and damage: the bot must accept knockback and fall damage and keep moving. Needs a start height (server command or teleport).
5. Knockback: a target that hits the bot, so the client velocity handling is tested.
6. A route format for bot scenarios (file or CLI list) so new scenarios do not need a code change.

## Route scenarios (issue #214)

Run: `toolsnticheat-test.ps1` builds the world from `tools/anticheat/world.route`, then runs every scenario in `tools/anticheat/scenarios/`. `--bot-route <file>` runs one route. Route format: one line per segment, `<ticks> <tokens>`; tokens: forward back left right jump sneak sprint lhold rhold lclick[=N] rclick[=N] yaw=F pitch=F turn=F aim=player slot=N, and for 1.21.11 `tps` and `ping` (the debug charts of F3+2 and F3+3 are open), late (the view turns after the tick), sens=F (0 to 1) and poem=N (how many ticks an end poem stays open). `chat <text>` sends chat or a command. `repeat N` ... `end` loops. `# target: <name>` starts a second client (Target) from `tools/anticheat/targets/<name>.route`.

One full run on 2026-11-17 (Paper 1.8.8, GrimAC 2.3.74): 0 flags in all 23 route scenarios. An earlier hit-stand run had 2 Reach flags (3.0217 and 3.0052 blocks). It did not repeat after the bot picked targets before entity smoothing, like app.rs. Needs repeat runs.

Words for windows in a route, 1.21.11 only, on the first tick of their line and in their order: `inventory` (the inventory key: opens the own inventory or closes the window), `close`, `over=P`, `down=P`, `up=P`, `click=P` (down and up) and `key=1..9`, `key=offhand`, `key=drop` over the place the pointer was left at. With a button held a stack spreads over the slots the pointer moves on; `over=P` where the pointer already is moves it within that slot. `P` is a slot number of the window, `panel` (bare panel), `beside` (outside the window) or `X,Y` in GUI pixels from the panel's corner. `button=0..4` (left, right, middle, the two side buttons) and `shift` count for the whole line. While a window is open the movement keys and the mouse do nothing, as in the game, and a word without an open window ends the route with an error. The log has a line for every click, `window clicks: N`, and `window answers: N corrected, N repeated` for the slots the server sent after a click.

Not done: repeat runs for Reach, GitHub issues, .sh scripts untested on Linux.

### Route scenario results (2026-11-18, merged main, Paper 1.8.8 + GrimAC 2.3.74)

| Scenario | What it does | Bot flags | Target flags |
| --- | --- | --- | --- |
| block-hit | wooden sword block-hit (attack + block in one tick) against Target | 0 | 0 |
| break-front | break a dirt wall (hold left click) | 0 | 0 |
| break-under | dig straight down | 0 | 0 |
| bridge-forward | sneak bridge backwards, pitch 80 | 0 | 0 |
| bridge-side | sneak bridge with back+left, yaw 45 | 0 | 0 |
| cobweb | sprint, walk and jump in cobweb | 0 | 0 |
| edge-sneak | sneak on every edge of a platform, walk off | 0 | 0 |
| fall-ground | 12 block fall onto ground | 0 | 0 |
| fall-pit | sprint into an 11 block pit | 0 | 0 |
| hit-sprint | sprint + W-tap hits | 0 | 0 |
| hit-stand | stand and hit at 6.7 cps | 0 | 0 |
| ice-sprint | sprint, jump, brake and strafe on ice | 0 | 0 |
| jump-crit | jump and hit on the way down | 0 | 0 |
| kb-idle | stand while Target hits (knockback received) | 0 | 0 |
| kb-jump | jump while Target hits | 0 | 0 |
| kb-sprint | sprint while Target hits | 0 | 0 |
| ladder | climb, hold and slide down a ladder | 0 | 0 |
| pillar | jump and place blocks under feet | 0 | 0 |
| slabs | slab steps and a full block jump | 0 | 0 |
| soul-sand | sprint, jump, walk and sneak | 0 | 0 |
| stairs | stairs up and down, both directions | 0 | 0 |
| strafe-hit | strafe left and right while hitting | 0 | 0 |
| swim | surface swim, dive, climb out | 0 | 0 |

Two full runs (before and after merging main) gave 0 flags in all 23 route scenarios and all 9 basic scenarios. The only flag seen was in the first hit-stand run: Reach 3.02170 and 3.00523 blocks (type=player). Tracked in a GitHub issue.


### Scenarios from the Grim 1.8.9 compatibility plan (2026-11-18)

Added from section 3 of `docs/plans/2026-11-18-grim-189-compatibility.md`. Not yet run on the runner; the first PR run posts the results. Two new Target routes: `strafe` (moves sideways, stands, is teleported by the server) and `web-attack` (hits the Bot from the east).

| Scenario (plan rank) | What it does | Target checks |
| --- | --- | --- |
| idle-turn (1) | stands 45 ticks, then small turns of 1 and 2 mouse counts on tick 20 and in alternating ticks | BadPacketsE/V, AimDuplicateLook |
| sprint-hit-miss (2) | sprint 6 ticks, click, forward 4 ticks: aimed hit, facing away (miss), standing hit | PacketOrderB, Simulation, sprint checks |
| moving-target (3) | looks away, turns onto a strafing, still and server-teleported Target in one tick, clicks the next | Reach, Hitboxes |
| correction-walk (4) | walks and turns, `/tp` with relative or absolute position and angles, keeps walking and selects a slot | BadPacketsN, Post, Simulation |
| sword-block (7) | slot change, sword use, attack while using, release, attack again; against air and against a player | PacketOrderE/I/M, MultiActionsA/E, NoSlow |
| dig-cancel (9) | digs a dirt row, turns to the next row, releases, switches to a shovel, digs until it breaks | WrongBreak, PositionBreakB, FastBreak, NoSwingBreak |
| stair-sneak (10) | walks up stairs onto the plateau, sneaks to its edges sideways and diagonally, walks off; mirrored from the other end | Simulation, GroundSpoof, Phase |
| kb-web (11) | walks into the cobweb lane while the Target hits it, so knockback arrives while entering the web | AntiKB, Simulation |
| land-jump (12) | falls 4 blocks with jump held (jump on the first grounded tick), with different delays and while turning | NoFall, GroundSpoof, Simulation |

Not expressible with the current route language: rank 5 (needs a command to stall a frame or the network for N ms), rank 6 (needs window click and close commands plus a barrier on the game thread), rank 8 (needs a place command with a chosen face and cursor, and server-side rejection of a placement), rank 13 (needs raw mouse counts, a sensitivity setting and two frames per tick), rank 14 (needs a server running ViaVersion; the world part is only `/setblock`). Parts of ranks 1 and 3 that need sub-0.03 pushes or a rejected move are also missing.

## kb-web: second velocity while floating in a cobweb (2026-11-20)

Seven oracle scenarios (`kb_web_twice_*`) were recorded with the real 1.8.9 client on the Proxmox runner (Oracle traces workflow, run 44706209728). They cover the case behind the Grim flags: after a first knockback the player floats inside the web, falls about 0.004 blocks per tick, so the vanilla client sends only on-ground packets without a position, and then a second Entity Velocity arrives (2, 4 or 6 ticks later, with or without W held, and once pushing deeper into the web). The movement difftest replays them in `mako-physics` tick for tick, including every packet. If they match, Mako sends Grim the same packets as vanilla in this case, and the kb-web flags are a Grim false positive (see GrimAnticheat/Grim#522).

### kb-web and Grim (issue #242, 2026-11-19)

Run against a newer Grim with `tools/anticheat-test.sh --grim-channel alpha` (or the `grim_channel` input of the Anticheat workflow). Flagged scenarios now print Grim's flag lines and the Bot's `knockback at route tick` trace (position, motion, ground, web flag and the movement packet for 6 ticks after each Entity Velocity).

Results for kb-web only: GrimAC 2.3.74 (run 44617222914) Simulation=8 AntiKB=3; GrimAC 2.3.75-47e82df alpha (run 44617217544) Simulation=3 AntiKB=1. Offsets are 0.0063 to 0.0251.

Every flag burst follows the same case: the Bot floats inside the web (knocked up into it, or hit again while floating), moves less than 0.03 per tick, so it sends only on-ground packets for 4 or 5 ticks, and a new Entity Velocity arrives in that state. Hits that land while the Bot stands in the web, or outside it, do not flag.

Mako matches vanilla here: velocity replaces motion before the tick, the web flag from the last move scales that motion (x/z by 0.25, y by 0.05) and zeroes it, and the 0.03 position rule is the same. The 18 `kb_web_*` oracle traces (#249) confirm this tick by tick. The alpha flags less, so this is Grim's 0.03 handling in cobwebs (see GrimAnticheat/Grim#522, still open). No physics change. The second-velocity case is covered by the `kb_web_twice_*` traces above.

### Known false positive allowance (2026-11-20)

`tools/anticheat-test.sh` prints `kb-web` as `KNOWN (Grim #522)` instead of `FLAGGED` only while all of these hold: no Target flags, only Simulation (at most 12) and AntiKB (at most 6) flags on the Bot, and every Simulation and AntiKB offset is 0.03 or less (read from the `simulation offset` and `antikb offset` lines of `tools/grim-report.sh`). Any other flag type, a higher count, a bigger offset, or a flag in another scenario fails the job as before. The job log still prints the flag lines for a KNOWN row. Remove `known_false_positive` from the script when Grim fixes #522. Decision: `docs/decisions.md`, 2026-11-20.

## PvP, item and movement scenarios (PR #451, 2026-11-23)

36 more route scenarios for real 1.8.9 PvP and normal play (part of #447). New Target routes: `follow-edge`, `follow-pool`, `follow-slab`, `follow-stairs` (walk at the Bot on that part of the world), `attack-corner`, `attack-ladder` (hit the Bot there) and `attack-east` (a second attacker, `Target2`). A route can start a second Target with a `# target2: <name>` header; its flags count as Target flags.

| Scenario | What the Bot does | Target |
| --- | --- | --- |
| blockhit-cps10 | block-hit spam at about 10 cps, uneven gaps, wooden sword | follow |
| blockhit-cps14 | block-hit spam at about 14 cps | follow |
| bow-shoot | full and short bow draws, also while walking | follow |
| break-tool-vs-hand | breaks stone and dirt by hand and with the right tool, switches tool mid-dig | |
| combo-corner | comboed into a corner with walls on three sides, holds forward, jumps and hits back | attack-corner |
| crit-chain | 15 jump crits in a row with forward held | follow |
| death-respawn | dies, respawns and sprints, jumps and strafes at once, three times | |
| drink-potion-moving | drinks swiftness potions standing, walking, holding sprint and jump | |
| eat-gapple-moving | eats golden apples standing, walking, strafing, holding sprint and jump | |
| ender-pearl | throws pearls, is teleported on landing, walks on | |
| fight-edge | fight on the edge platform: knocked over the edge, sneaks back | follow-edge |
| fight-long | one minute of sprint hits, strafes, jump hits and back steps | follow |
| fight-pool | fight while swimming | follow-pool |
| fight-slabs | fight on the slab lane | follow-slab |
| fight-stairs | fight on the walled stairs lane (z=160) | follow-stairs |
| fishing-cast | casts and reels in a rod standing, walking and sprinting | |
| fishing-pull | pulls the Target with the rod between sword hits | follow |
| hotbar-fast-fight | changes hotbar slot every tick or two while fighting | follow |
| ice-soul-sprint | sprint-jumps from ice onto soul sand and back | |
| jump-boost | Jump Boost II and IV jumps and landings | |
| ladder-hit | climbs a ladder while the Target hits from below | attack-ladder |
| lava-bucket | places and picks up lava and water in front, standing and walking | |
| long-sprint-chunks | long sprint and sprint-jumps across many chunk borders | |
| place-slab-side | places slabs against a slab side, the server removes them, places again | |
| place-sprint-jump | places blocks while sprint-jumping (bridging) | |
| slowness | Slowness II movement, the effect ends while moving | |
| sneak-slab-edge | sneaks off the edge onto a half block lower slab | |
| speed2-sprint-jump | Speed II movement, the effect ends while moving | |
| splash-heal | instant damage, then a splash healing potion at the own feet | |
| sprint-reset-sneak | hits, sneaks 2 ticks to drop sprint, sprints again | follow |
| stap-jump-reset | jump reset and S-tap while the Target sprint-hits it | attack |
| strafe-circle-fight | circles the Target with sprint, jumps and hits | follow |
| tp-then-move | server teleports (far, high, close, new angles) followed by movement | |
| two-attackers | two players hit it from both sides, it hits back and moves | attack + attack-east |
| water-bucket-mlg | water bucket MLG from about 20 blocks | |
| wtap-combo | 14 W-tap hits in a row | follow |

Not expressible yet: inventory clicks while walking (needs window click and close commands, see rank 6 above).

### First run (run 45160919746, Paper 1.8.8 + GrimAC 2.3.74)

28 of 35 scenarios clean (two-attackers did not exist yet). Every flag was Simulation, on the Bot, none on a Target.

| Scenario | Bot flags | Cause |
| --- | --- | --- |
| fight-long | 93 | our bug: server sprint reset (below) |
| fight-slabs | 30 | our bug: server sprint reset |
| fight-edge | 22 | our bug: server sprint reset |
| fight-stairs | 8 | our bug: server sprint reset |
| strafe-circle-fight | 4 | our bug: server sprint reset |
| lava-bucket | 3 | open, offsets 0.0019 to 0.0012 |
| tp-then-move | 1 | open, offset 0.0059 |
| all other 28 | 0 | |

Server sprint reset: every fight burst started with an offset of 0.0294 (0.03 for diagonal input), the difference between walk and sprint acceleration times 0.98, then decayed with ground friction. It came once per sprint segment with more than one hit. After the first sprint hit the server clears its sprint flag and sends the own entity metadata (sprint bit off) and a movement speed snapshot without the sprint modifier. Vanilla 1.8.9 sets its sprint flag from the metadata; with the sprint key held it sprints again in the next tick and adds the modifier back. Mako ignored the flag, applied the snapshot, stayed "sprinting" without the modifier and walked for a tick or two. Fixed on `main`: the client and the headless bot apply the flag in packet order (`PlayerUpdate::SprintFlag`), and the movement difftest replays recorded metadata. The traces `sprint_server_*` and `sprint_hit_*` in `crates/mako-difftest/traces/1.8.9` cover it.

### Run with the sprint reset fix (run 45206629480, 2026-11-23)

All 9 basic and 67 route scenarios plus 10 extra `hit-stand` runs (two-attackers was added after this run). 73 of 76 scenarios clean, `kb-web` KNOWN (Grim #522, Simulation 5, AntiKB 1).

| Scenario | Bot flags | First run | Status |
| --- | --- | --- | --- |
| fight-long | 0 | 93 | fixed |
| fight-slabs | 0 | 30 | fixed |
| fight-stairs | 0 | 8 | fixed |
| strafe-circle-fight | 0 | 4 | fixed |
| lava-bucket | 0 | 3 | clean this run; the first-run flags decayed by 0.8 per tick (water drag), not repeated yet |
| fight-edge | 15 (max 0.0143) | 22 | open, #475: starts at 0.0088 = 0.0294 x 0.3, a sneaking tick with a different speed modifier |
| tp-then-move | 1 (0.00588) | 1 | open, #476: 0.00588 = 0.006 x 0.98, sprint vs walk air speed in one tick |
| stap-jump-reset | 1 (0.00588) | 0 | open, #476: same signature |

### Second run with the fix (run 45218728672, 2026-11-23)

All 9 basic and 68 route scenarios (with two-attackers) plus 10 extra `hit-stand` runs. Only `tp-then-move` flagged: Simulation 1, offset 0.00588 (#476, third run in a row). `kb-web` KNOWN (Simulation 1, AntiKB 1). `fight-edge` and `stap-jump-reset` were clean, so #475 and the `stap-jump-reset` part of #476 do not repeat every run. `two-attackers`: 40 Bot hits, 0 flags on the Bot and both Targets. In `combo-corner` the Bot landed no hits in both runs (the Target keeps it out of reach); the scenario still covers being comboed into the walls.

### Death screen fix (#476, #475, 2026-11-24)

Custom runs (a non-empty `scenarios` input) now set `MAKO_TICK_TRACE`: the headless client logs every tick (input, sprint, sneak, ground, movement speed attribute, air speed, position, motion, sent actions and packet) and every own-player packet it applies, and the script prints this trace plus the Grim flag lines for each flagged scenario.

The trace of run 45397666288 showed the cause of the `tp-then-move` flag: the 19-block fall after `/tp ... 150 ...` killed the Bot. The bot sent the respawn request in the same poll as the death, still holding W and sprint, so the new player started to sprint in its first tick after the respawn and never sent Stop Sprinting while dead. Mako used the walking air speed (0.02) in that first tick, as a fresh vanilla player does; Grim still had the sprint state from before the death and expected 0.026, hence 0.00588 = 0.006 x 0.98. A vanilla player cannot do this: the death screen releases all keys, so the dead player stops sprinting, and the Respawn button is enabled only after 20 ticks. The bot now ticks the dead player with no input for 20 ticks before it asks to respawn. No physics change. Run 45542735044 flagged it once more: after the respawn the bot pressed W and sprint in its very first tick. The real client moves exactly the same way when the keys are held through a respawn (trace `respawn_sprint_hold`), but the death screen releases them, so a player has to press them again. The bot now keeps all keys released for 4 more ticks after a death.

Run 45404161773 (tp-then-move x2, fight-edge x5, stap-jump-reset x3, death-respawn): all clean. `fight-edge` (#475) has not flagged since run 45206629480 (9 runs since, 6 of them traced); the `stap-jump-reset` flag had the same 0.00588 signature as the death case.

### fight-stairs Target flags (2026-11-26)

From 2026-11-25 `fight-stairs` flagged now and then: 3 of about 22 full runs (runs 45553460982, 45648468732, 45758049548) and 3 of 10 in the traced run 45569380542. Every flag was Simulation on the Target only, offsets 0.007 to 0.026, never on the Bot. In each trace both players had fallen off the one block wide, open sided stairs lane and stood on the ground (y=131) at z=1.3, pressed against the south face of the plateau and overlapping, the Target looking almost straight up. The flag came on the tick of the Bot's knockback. Mako's knockback tick and the tick after it match the 1.8.9 movement formulas for the yaw it sent. A real vanilla 1.8.9 client in the Target role (`test/java-vs-grim`, run 45584697455) flagged 1 of 10 runs the same way (Simulation 3, offsets up to 0.023), so this is Grim in that spot, not Mako.

`fight-stairs` now runs on its own copy of the stairs lane at z=160 with glass walls at z=159 and z=161 (y=131 to 137), so neither player can fall off the sides. The open lane at z=0 stays as it was for `stairs` and `stair-sneak`, which need its exposed edges.

### Bucket scenarios (#44, 2026-12-07)

`lava-bucket` flagged RotationPlace 1 or Simulation (offsets 0.001 to 0.008) in about one of four full runs, `water-bucket-mlg` Simulation now and then. The traced runs 47854481620 (both scenarios x10) and 47855336667 (full suite) flagged RotationPlace at the same tick with the same positions. After the water pickup the bot stood in draining water, which pushed it from z -90.977152 to -91.003188 in route tick 177. That is under the 0.03 threshold, so the tick sent only a ground packet, as vanilla does. The click in the next tick aimed from z -91.003 at block (209, 130, -92). RotationPlace rays from the last sent position (z -90.977) and widens only its "eye inside the block" test by 0.03, so its ray stayed in row -91 and missed. A vanilla client sends the same packets here, so this is Grim, not Mako. Every Simulation flag of both scenarios also came while the bot stood in draining water.

The routes now pick the water up 3 ticks after placing it, before it flows (5 ticks), so no draining water is left. `water-bucket-mlg` also clicked 6 blocks above the ground, out of reach, so the water was placed only after landing and drained around the bot (and the fall killed it now and then). It now clicks with the eye 2.9 or 4.3 blocks above the ground (the teleport comes 1 or 2 ticks after the chat line) and has Resistance V.

### Mounting a moving mount (1.21.11, 2026-12-22)

GrimAC 2.3.74 flags `Simulation` for a few ticks when a player mounts something that is still moving. The real 1.21.11 client moves the same way as Mako there, so the `ride-*` routes let the mount come to rest first and the mount itself is proven by recordings of the real client instead.

| Case | What Grim expects | What the real client does (recording `1.21.11-ride-grim`) |
| --- | --- | --- |
| Boat still bobbing on the water (`ride-boat`, flagged in all 6 GitHub runs, in four of them starting with 0.010925, 0.066284) | a different height, up to 0.066 off | the rider's height in `boat_drop_8`, `_10` and `_12` replays exactly in `riding_client_1211`; the rider in flagged run 51047891094 is within 0.00033 of it |
| Camel walking off (`ride-camel`, run 51047891094, flagged once in 7 runs) | the mount slides on, about 0.54 of the speed left each tick (0.204671, 0.110340, 0.058835) | in `camel_pushed` the client receives a motion of 0.4 one tick before the ride, has no sideways motion on the first ridden tick, finishes the interpolation it had started and stands still |

So `ride-boat` waits 80 ticks before the mount, and the animals are summoned with a movement speed of 0 that is set to the normal value (from the recordings) five ticks after the mount. A flag on these routes after that is a real finding.

**Checked again on 2026-12-30 with GrimAC 2.3.75, after `ride-mount-walking` was flagged.** Looking into it showed a fault of Mako: 17 of 51 new recordings of the real client (`1.21.11-ride-late`: horses, camels and boats that land, are pushed, turn or are lifted as the player sits down) moved differently in ours. All 51 replay exactly now. What is left is Grim, which flags the real client as well. Horses on one server, no key held (runs 52796146335 and 52796151349 in 0x90sh/makoclient, 90 rides of each kind for each client):

| The horse, before the player sits down | Real client flagged | Mako, game window |
| --- | --- | --- |
| could not move until the same tick | 0 of 90 | 0 of 90 |
| can walk for about 0.25 seconds | 2 of 90 | 5 of 90 |
| gets its own will 2 ticks before | 8 of 90 | 2 of 90 |

So the horses of `ride-mount-walking` get their speed five ticks after the mount too.

**A drifting nautilus, 2026-12-31.** `ride-nautilus` was flagged once (run 52977570355, 0.027402): a nautilus drifts up through the water also with a speed of 0, and in that run the player sat down one step before the end of its walk. 28 recordings of the real client (`1.21.11-ride-late-nautilus`: drifting, pushed, moved and swimming as the player sits down) move as ours do, tick for tick, also in that case (`nautilus_drifts_12` glides on for three ticks like the bot). In one, ours sent -225 for the direction where the real client sends 135 (the same direction), which is fixed. Whether Grim flags the real client there was not run. The nautilus of the route now has `NoAI` until five ticks after the mount.

### A mount that dies under its rider (1.21.11, 2026-12-28)

GrimAC 2.3.74 flags `Simulation` when a saddled pig is killed under a rider who holds a carrot on a stick, and the rider falls the quarter of a block to the ground. The real 1.21.11 client gets the same flag with the same value every time (run 52386822693 in 0x90sh/makoclient, 20 rides of each kind for each client, ours in two builds, with animals that cannot walk):

| How the ride ends | Real client | Mako, headless bot | Mako, game window |
| --- | --- | --- | --- |
| Pig killed, carrot in the hand | 20 of 20, always .004600 | 20 of 20, always .004600 | 20 of 20, always .004600 |
| Pig killed, empty hand | 2 of 20, .004218 | 2 of 20 | 2 and 5 of 20 |
| Horse killed, empty hand | 2 of 20 | 0 of 20 | 5 and 7 of 20 |
| `/ride ... dismount` from the pig | 0 of 20 | 0 of 20 | 0 of 20 |

So `ride-mount-walking` lets the player get off before the mount is killed. Not looked into: whether the horse's flags come more often in our window than in the real client by chance.

### Joining in a low tunnel (1.21.11, 2026-12-30)

`creative-flight` was flagged with `Simulation` eight times, .099623 falling to .004018 (run 52722785956), before its first route tick. The route before it, `crawl`, leaves the Bot in a tunnel one block high, 1 block east of a chunk border. The Bot moved as soon as its own chunk was in. The chunk behind the border was still missing, so its walls and roof were air, and the Bot was pushed out of the blocks toward it: 0.1 blocks, then 0.091, 0.0828 and so on.

The Bot did the same before. GrimAC 2.3.74 did not see it (run 52560074931, the same eight steps, clean), 2.3.75 does. Every run downloads the newest release, so a route can be flagged without a change of ours.

The real client waits for the chunks around it and is not pushed in there. At the mouth of the tunnel, where the next block really is open, it is pushed, and GrimAC 2.3.75 flags it with the same eight values (run 52744569105 in 0x90sh/makoclient, 6 joins at each place for each client; our game window in run 52746967546):

| Pushed and flagged | Deep in the tunnel (x 208.98) | At its mouth (x 203.3) |
| --- | --- | --- |
| Bot that waits for its own chunk only | 6 of 6 | 6 of 6 |
| Bot that waits for the chunks around it | 0 of 6 | 6 of 6 |
| Mako, game window | 0 of 6 | 6 of 6 |
| Real client | 0 of 6 | 6 of 6 |

So the Bot waits like the real client now. `loading_1211` replays the 12 joins of the real client bit by bit. A flag at the mouth of a tunnel is Grim, and no route joins there.

### Two bubble columns at once (1.21.11, 2026-12-30)

`ride-horse-slow-blocks` was flagged in one run (`Simulation`, 50 times from .046000 down, 52819687193 in 0x90sh/makoclient). The horse that the player had left bumped into them, and they drifted into the edge of the rising column, where they stood in two of its blocks at once. This was a fault of Mako. On one Grim server with GrimAC 2.3.75 (runs 52829439815 and 52829446684):

| The player rises | Real client flagged | Mako before, game window |
| --- | --- | --- |
| in one column, in the middle or at its edge | 0 of 72 | 0 of 72 |
| in two columns, in the middle or at their edge | 0 of 72 | 72 of 72 |

The columns push level by level, so all top blocks push last: the real client rises 0.9 a tick between two columns, ours rose 0.8. A move of a block or more also counts the blocks on its way, for a player as for a mount. The recordings are in `1.21.11-bubble-edge` and `1.21.11-bubble-fall`, and the route `bubble-column-two` stands in two and four columns.

### Flags in the scheduled run (2026-12-27)

Runs 51924161710 (`ladder-hit`, 2026-12-26) and 52085259090 (`hit-sprint`, 2026-12-27) failed on the commit that had passed on 2026-12-24 and 25. A repeat on that commit (run 52100094535, 120 `hit-sprint` and 60 `ladder-hit`) flagged 1 and 2 times. None of the causes is a difference from vanilla.

- `ladder-hit`, unsent motion: the Target knocked the Bot off the tower into the pool lane. There the Bot sank too slowly to send a position (under 0.03) and then got a velocity. GrimAC carries the unsent 0.028888 into the next tick: it expected (0.351125 - 0.028888) x 0.8 - 0.02 + 0.04 (swim jump) = 0.277790, the Bot moved 0.260900, and the flag was 0.016890.
- `ladder-hit`, pool wall (both repeat flags): pressed against the north wall, the Bot's box ends at z 28.0 and its position is the box centre, 28.300000011920925. A box rebuilt from that position, as vanilla's and the server's `setPosition` do it, starts at 27.999999999999996, inside the wall. The server logs `Bot moved wrongly!` and teleports the Bot back, and the Simulation, AntiKB and GroundSpoof flags follow.
- `hit-sprint`: the server sends the sprint flag and the movement speed in separate writes, with a GrimAC transaction before each and none after. A client tick between the two moves with only one of them, and the offset is 0.029400 = (0.13 - 0.10) x 0.98. The repeat flag has the split in its trace (flag before tick 83, speed before tick 84). The real 1.8.9 client gets the same flags when the packets are delayed (run 51066742540).

The tower now stands in a glass box (x 196 to 207, z 38 to 42), so the Bot stays at the ladder. The headless Bot starts a tick only after 5 ms with nothing from the server (25 ms at most), so it does not tick inside a burst. The game client is unchanged and ticks like vanilla. With both, the same repeat flagged nothing (run 52100423639).

Still possible: unsent motion before a velocity in other scenarios (`fight-pool`), and the rounding at any wall a fighter is pressed against, the glass included.
