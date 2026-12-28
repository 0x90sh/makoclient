# Build speed: splitting `mako-client`

`crates/mako-client` is about 153,000 lines in 182 top-level modules. Rust compiles a crate as one
unit, so a one-line change anywhere recompiles the whole crate. The plan is to move groups of modules
into their own crates so that most edits touch a smaller crate. This page holds the measurements, the
module map and the order of the steps. All builds ran on the build container through `pve-cargo`.

## Measurements (2026-12-16)

The container is shared: other agents were building the whole time (load 3 to 17), so wall times
vary by a factor of three between identical runs. CPU time ("user") is steadier and is shown where
it was usable.

Cold `build -p mako-client` (dev profile, dependencies from sccache, 6 jobs, `--timings`): 176 s wall.

| Unit | Wall |
|---|---|
| all dependencies together (wasmi 34 s, naga 26 s, wgpu-core 23 s, wgpu 16 s, winit 15 s, ...) | about 125 s before mako-client can start |
| `mako-client` lib | 32 s |
| `mako-client` bin (mostly linking) | 17 s |
| `mako-integrated-server` (opt-level 2, on the path before the client) | 19 s |

So in a dev build the client itself is about 30 % of a cold build, and almost all of the rest is
dependencies that sccache keeps warm. A dev rebuild after a small edit takes 5 to 25 s whatever the
file, and most of that is linking.

`release-fast` (`incremental = true`, thin LTO, 16 codegen units) is where the crate size hurts:
one added function in any file costs about 400 CPU seconds (80 to 100 s wall when the container is
quiet) because the optimizer redoes most of the crate every time. Where the edit is makes no
difference today: leaf file (`mobs/walk.rs`) 395 to 421 user seconds, `app.rs` 393 to 448.

## Module map

Edges are `crate::x` uses between top-level modules (counted by script, 2026-12-16). "Out" are uses
of modules outside the group, "in" are users from outside.

| Group | Lines | Out (blockers) | In | Verdict |
|---|---|---|---|---|
| survival, mobs, block_ticks | 17,200 | `net::EntityEvent`, `enchant_ui::JavaRandom` (both tiny) | app, snapshot, sandbox, net, local_windows, pickup, containers | Done in step 1 |
| settings base: keybinds, limiter, chunk_ram, game_options, v774_settings, importer | 5,500 | none outside the group except `menu` (importer) | about 40 modules | Easy; foundation for the rest |
| UI base: font, unicode_font, text, ui_style, text_field, menu_theme, widgets | 2,200 | `text` uses `chat::Translations` (move that type down) | about 45 modules | Easy after Translations moves; foundation |
| chat family: chat, chat_view, chat_history, chat_badge, chat_item, tab_complete, commands, tooltip | 5,400 | `hud`, `hud_mods` (from tooltip and chat_view), `screenshot_actions`, `scoreboard_ui`, `containers` | 30 modules | Cycle chat - tooltip - hud_mods - scoreboard_ui; move together with HUD |
| HUD: hud, hud_mods, boss, scoreboard_ui, titles, server_ui, crosshair, held_name, vitals | 7,000 | UI base, chat family, owner_badge, heads, debug_screen, items | v774, snapshot, mod_menu, tooltip, input | After UI base and chat family |
| v774 (34 modules, the 1.21.11 game) | 30,700 | game_options 8, ui_style 5, widgets 5, keybinds 4, `app` 4 (only `options_path` and `wheel_notches`), mods 3, hud 3, hud_mods 3, net 3, chat 2, font 2, links 2 | only `app` (10) and `game_options` (3) | Largest win; needs settings base, UI base, HUD first |
| store, cosmetics, coins, cape_catalog, cape_cloth, model_cosmetics, catalog_icons, owner_badge, profile_chip | 4,700 | importer, peakstone_mods, font, heads, widgets, `menu` 1 | mod_menu 23, snapshot 25, app 22 | After UI base and settings base |
| mod_menu, mod_preview, mod_profiles, mods, peakstone_mods | 13,600 | cosmetics 16, hud_mods 5, keybinds 8, model_cosmetics 6, crosshair, visual, chat_item, ... | snapshot, app, menu, v774 (mods) | After cosmetics and HUD |
| screenshot, screenshot_actions, screenshot_panel, screenshot_upload, image_clipboard, clipboard | 2,500 | links, chat, font, widgets, menu_theme | app 6, sandbox 2, net | Small, after UI base |
| pack_menu, pack_browser, packs, modrinth, pack_cache | 3,500 | catalog_icons, font, widgets, chat, text_field | app, snapshot | Small, after UI base |
| telemetry, perfrec, framestats, benchmark, crash, latency, turn_trace | 5,800 | `menu` 5, game_options 6, demo, world_start | app 46 | Needs settings base; `menu` back-edges are the blocker |
| Stays in mako-client (the shell): app 12.9k, snapshot 4.6k, menu 4.2k, net 2.7k, headless, hand_parity, input, sim, world_screen, ... | about 50,000 after all steps | | | `snapshot` uses 47 modules, `app` 101: they are the top of the graph |

Items the moves need: `pub(crate)` becomes `pub`, `cfg(test)` helpers used from another crate's
tests become normal code, and a type that two groups share moves down into the lower crate and is
re-exported from its old path.

## Order of the next steps

1. Settings base crate (keybinds, limiter, chunk_ram, game_options, v774_settings, importer). Small,
   few blockers, everything else depends on it.
2. UI base crate (font, unicode_font, text, ui_style, text_field, menu_theme, widgets). Move
   `chat::Translations` down first.
3. Chat family and HUD together (one cycle): about 12,000 lines.
4. v774 (30,700 lines). Only `options_path` and `wheel_notches` point back at `app`; move those two
   functions into the settings base crate.
5. Store and cosmetics, then mod menu and peakstone_mods (about 18,000 lines together).
6. Screenshots, packs, telemetry and benchmark (about 12,000 lines).

After step 4 the client crate is about 85,000 lines, after step 6 about 50,000. The edits agents make
most (1.21.11 game, HUD, mod menu) then land in crates of 5,000 to 30,000 lines instead of 153,000.
Open PRs that touch `v774_*`, `app.rs`, `snapshot.rs` or `net.rs` are the reason to do step 4 in a
quiet moment and to merge main into the branch before opening the PR.

## Step 1: `mako-client-survival` (2026-12-16)

Moved `survival/`, `mobs/` and `block_ticks/` (17,200 lines, 2,089 tests run for the two crates,
all pass) plus `JavaRandom` and `EntityEvent`. `mako-client` re-exports them under the old paths
(`crate::survival`, `crate::mobs`, `crate::block_ticks`, `net::EntityEvent`,
`enchant_ui::JavaRandom`), so no other file changed. No trait objects or per-frame work were added.

Result in `release-fast` (user CPU seconds for one added function; two runs each):

| Edit in | Before | After |
|---|---|---|
| `mobs/walk.rs` (moved) | 421, 395 | 441, 422 |
| `app.rs` | 448, 393 | 391, 408 |

That is inside the noise: moving 11 % of the lines out cannot show here, because the optimizer
still redoes most of what is left. The step is a base for the next ones and keeps the
survival tests in their own test binary. The gains should come with steps 2 to 4.

## Step 4: `mako-client-base` and `mako-client-v774` (2026-12-17, #387)

Crate order is now `mako-client-base` (about 29,000 lines: settings, key binds, fonts and text, widgets,
chat, the HUD and its mods, screenshots, demo world, skins, items, mod glue) <- `mako-client-v774`
(the 35 `v774_*` modules, about 32,000 lines) <- `mako-client` (the shell: app, snapshot, menu, mod
menu, net, sandbox, bot, ...). The old paths are re-exported from `mako-client`.

Rules for new code:
- A new `v774_*` module goes into `crates/mako-client-v774/src/` and is listed in its `lib.rs`, not
  into `mako-client` (a file added to `mako-client/src` with a `v774_` name keeps working only as a
  shell module such as `v774_bot`, which needs the items it uses to be `pub`).
- Things the base needs from the shell must be moved down, not imported back. Back-edges that had to be
  cut: `net::{Target, UiEvent, parse_uuid}` (now `net_types`), block outline picking and `attack_targets`
  (`picking`), `options_path` and `wheel_notches` (`wheel`), `friendly_connect_error` (`connect_error`),
  the badge generation counter (`owner_badge`).
- Visibility in the two crates is `pub`, not `pub(crate)`; test-only helpers that shell tests use are
  normal `pub fn`s.

Timings, `build -p mako-client --profile release-fast`, wall seconds after adding one function, three
runs each, on the shared build container while other agents built (load 6 to 22, so the spread is
large; it never went below 6):

| Edit in | Before (one crate) | After |
|---|---|---|
| `v774_player.rs` | 58, 56, 16 | 25, 89, 16 |
| `app.rs` | 88, 20, 40 | 29, 131, 4.5 |

Median v774 edit 56 s before, 25 s after; median `app.rs` edit 40 s before, 29 s after. The runs are
too noisy to claim a precise gain; a rerun on a quiet container (load under 2) is still needed.
Step 1 and step 4 together take about 80,000 of 153,000 lines out of the shell crate.

Next: store and cosmetics, then mod menu and `peakstone_mods` (about 18,000 lines), then screenshots,
packs and telemetry.

Second timing run (2026-12-17, after step 5, same method, wall seconds, three runs each). The container
was never under load 3 while the runs went (load 4 to 15), so only the runs at load 6 or less are
comparable:

| Edit in | Before, load 6 or less | After, load 6 or less | Runs at higher load (before / after) |
|---|---|---|---|
| `v774_player.rs` | 8 | 5, 8 (and 51 on the first run after the warm build) | 18, 63 / none |
| `app.rs` | 14 | 6, 6, 5 | 60, 70 / none |

So with little else running, a one-line edit takes about 5 to 8 s after the split against 8 to 14 s
before; with other builds running both sides swing between 5 s and over a minute. That is a gain of
roughly a third to a half, not yet a measurement to quote to the second.

## Step 5: `mako-client-cosmetics` (2026-12-17, #411)

`store`, `cosmetics`, `cosmetics_sync`, `coins`, `coin_toast`, `cape_cloth` and `model_cosmetics`
(3,400 lines, with the cape pictures in `crates/mako-client-cosmetics/assets/capes`) moved above the base
crate. `cape_catalog` and `catalog_icons` stay in the shell because they need `menu` and `importer`.
`mod_menu` and `theme_share` stay until the theme work settles. The same PR made
`mako-sysmem`'s `lower()` skip a thread that is already nicer than the target: the test
`a_thread_can_lower_itself` failed only under `nice -n 10` (pve-cargo) because raising a priority needs
`CAP_SYS_NICE`; it was never flaky and passes on CI.

# Release codegen: speed of the shipped builds

Everything above is about how long a build takes. This part is about how fast the result is.

## State (2026-12-27)

- Release profile: fat LTO, one codegen unit, `panic = "abort"`.
- AVX2 (`mako-client-v3`, `-C target-cpu=x86-64-v3`) and PGO exist in `tools/build-client-fast.py`. The `Dev build`
  workflow built both on Linux and Windows (run 47020219298). Releases use the repository variables
  `MAKO_RELEASE_V3`, `MAKO_RELEASE_PGO` and, for Linux ARM64, `MAKO_RELEASE_PGO_ARM64`; all unset means off. Neither
  switch has been measured on real hardware.
- The normal x86-64 binary stays baseline, so it starts on CPUs without AVX2. The launcher takes the v3 file only
  when the CPU has every v3 feature.

**Before turning PGO on for releases:** training is `--benchmark` only, which is 1.8.9 rendering and the integrated
server. The 1.21.11 game and network decode are not in the profile, so LLVM treats them as cold. The build passes
`-pgso=false` so that cold code is not optimised for size, but calls that never ran are still inlined less than
without PGO. Measure 1.21.11 with and without PGO first, or add a 1.21.11 run to `TRAINING_RUNS`.
`--benchmark --game-version 1.21.11` exists, but two things are missing for that:

- Files: the PGO jobs fetch only the 1.8.9 game. The run needs the 1.21.11 client jar
  (`MAKO_GAME_VERSION=1.21.11 tools/fetch-minecraft-files.sh`) and `blocks.json`, `items.json` and `registries.json`
  in `versions/1.21.11/reports`, which Mojang's data generator makes with Java 21 from the server jar. Only
  `shot-scenarios.yml` does that today.
- A result: the 1.21.11 run prints its frame times and writes no `--result` file, which `train()` waits for.

## Float maths

Game logic must give the same bits in every build. rustc never fuses `a * b + c` by itself, also when the target has
FMA (v3, ARM64). Never add `-C llvm-args=-fp-contract=fast` or similar. glam fuses inside its matrix code only with its
`fast-math` feature, which `deny.toml` forbids. Run `mako-difftest` on a v3 build before the first release.

## Targets

| Target | CPU baseline | Why not higher |
|---|---|---|
| x86-64 Linux, Windows | x86-64 (plus the optional v3 binary) | old CPUs must start |
| ARM64 Linux | ARMv8.0 (rustc default, atomics pick LSE at run time) | Raspberry Pi 4 (Cortex-A72) is ARMv8.0 |
| ARM64 Windows | rustc default | first-generation Windows ARM chips are ARMv8.0 |
| Apple Silicon | `apple-m1` (rustc default for `aarch64-apple-darwin`) | already the oldest Apple Silicon Mac |
| Intel Mac | rustc default (`penryn`) | old Macs; a v3 file is possible later but not worth a third build of the universal app |

## BOLT: not now

BOLT reorders the finished Linux binary from a second profile. It helps programs that are limited by instruction
fetch; a game frame here spends much of its time in the driver and in data loops, and PGO with fat LTO already lays
out hot code. It would need `-C link-arg=-Wl,--emit-relocs`, an `llvm-bolt` on the Ubuntu 22.04 runners, a second
training run, checking that the Tauri bundler and crash backtraces survive, and it does nothing for Windows or macOS.
Look again when PGO is on, training covers both game versions, and a profile (`perf stat`, front-end stalls) shows
instruction fetch as a real cost.

## Binary size

- `env_logger` is built without `regex` (a developer's `RUST_LOG=.../text` now matches plain text).
- Symbol names are kept on purpose: crash reports carry a backtrace, and `strip = "symbols"` would turn Linux and
  macOS ones into bare addresses.
- Windows delta updates are skipped when a program file is over 25 MiB; PGO, `-pgso=false` and v3 change the size, so
  look at the sizes the build prints.
