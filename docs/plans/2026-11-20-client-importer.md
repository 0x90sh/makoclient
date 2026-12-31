# Plan: import settings and mods from other clients (#332)

Founder decision (2026-11-20): import from Lunar, Dawn and Badlion, not only vanilla. Keybinds, video settings, enabled mods mapped to Mako mods, and HUD positions.

## Rules

- Read only. Never write to another client's folders.
- Open only the exact files listed below. Never open account or token files (`accounts.json`, `account.txt`, `accounts.local.json`, `launcher_accounts*.json`, `*credentials*`, `_IAS_ACCOUNTS*`). Use an allowlist of paths, not a folder scan.
- Nothing leaves the machine. No network.
- Skip files over 1 MiB. No `unwrap()` on file data. Unknown keys and bad values are skipped, never an error.
- Imported mods still obey `mako:control`. Mods we do not allow are never turned on (reach display and similar). Lunar and Dawn hitbox mods are listed as "needs a check" and point to Mako's Hitbox mod (colors only).
- Show a summary before writing. Back up our files first, so Undo is one click.

## Where each client stores settings

Checked on the founder's Windows PC on 2026-11-20. Linux paths are the same folders under `$HOME` (verify on the laptop).

### Lunar Client

- Profiles: `~/.lunarclient/settings/game/profile_manager.json`. A list of `{name, displayName, active, default}`. Import the profile with `active: true`.
- Mods: `~/.lunarclient/settings/game/<profile name>/mods.json`. Top level `version` (40 today) and one object per mod ID, for example `"FPS": {"enabled": true, "x": 70.0, "y": 46.0, "position": "topLeft"}`.
  - A missing `enabled` means Lunar's default for that mod. We treat missing as "not changed".
  - `position` is an anchor. Both spellings exist: `topLeft` and `top_left`, `middleCenter` and `middle_center`, and so on.
  - `x`, `y` are offsets from the anchor in scaled GUI pixels. A missing `x` or `y` is 0. The element edge that matches the anchor sits at `anchor + offset` (a `topRight` element with `x: -28` has its right edge 28 pixels from the right). `bottomCenterLeft` hangs left of the screen center line and `bottomCenterRight` right of it. The screen size is the window divided by the GUI scale from the game options (`guiScale`, 0 is auto), the same rule as the client.
  - Child objects hold sub-element data. `PING_HUD` carries the Ping position, `TOGGLE_SNEAK_HUD_CHILD` the one status line of Lunar's toggle sneak and sprint mod (Mako has two mods, so the sneak line is placed one text row away from the sprint line), and `ARMORSTATUS_BOOTS_CHILD` or `ARMORSTATUS_HELMET_CHILD` the armor rows (boots when bottom anchored, else helmet). A parent position wins over a child position. The keystroke key children are ignored.
  - Options that map to a Mako setting with the same meaning: `background`, `backgroundColor` (not when `chroma` is on), `rightClick` (CPS), `showDirection` (Coordinates), `crosshairOutline`, `blockOutlineColor`, `blockOutlineWidth`, and `timeChangerTime` (Environment, custom time, only when the mod is on).
  - Colours: `{"value": <signed ARGB int>, "chroma": bool}`.
  - Crosshair: `CROSSHAIR.CROSSHAIR_NORMAL.customCrosshair` is a `LCCH-<n>-<base64>` string: an `n` x `n` grid, row by row, one bit per pixel, least significant bit first. It is imported when `options.crosshairMode` is `crosshairModeCustom`. A grid smaller than Mako's 15 x 15 grid is centered, a bigger one is cropped when the drawing fits the middle and scaled down otherwise.
- Video settings and keys: the game folder named by `settings.gameDirectory` in `~/.lunarclient/settings/launcher.json` (usually the standard `.minecraft`), files `options.txt` and `optionsLC.txt` (one JSON object with the same keys as strings, plus Lunar mod keys such as `"key_Zoom Key"`, `"key_Freelook"`, `"key_Waypoint Menu"`). Without that setting we use the newer of `profiles/1.8` and the standard `.minecraft`; `profiles/1.8` holds only old copies on current Lunar.
  - A 1.8 file (no `version:` line, or a version below 1519) uses LWJGL 2 key codes (`key_key.forward:17`). A modern file uses names (`key_key.forward:key.keyboard.w`). Names are converted to LWJGL 2 codes. Numbers are trusted only in 1.8-style files.
  - Lunar's own mod keys are also in the profile `mods.json` as `options` (`FREELOOK.freelook`, `ZOOM.zoomKeybind`) in LWJGL names such as `KEY_R`. The profile `controls.json` holds Lunar-only keys (emote wheel and so on), which are only listed as not imported.

### Dawn

- `%APPDATA%\.dawn\profiles\<id>\profile.json` lists the profile (`minecraftVersion`, `loader`).
- Each profile has its own game folder: `%APPDATA%\.dawn\profiles\<id>\.minecraft\`. Inside it are Dawn's files (`feather/configuration/current.profile` names the profile, `feather/configuration/profiles/<name>.json` holds one object per mod with string values such as `"enabled": "true"`, `hudAnchor`, `hudRelativeX`, `hudRelativeY`, `hudScale`; `feather/mc_options_v2.txt`; `options.txt`; `servers.dat`).
- Auto Sync (`profile.json` schema 4, launcher 0.2, on by default for new profiles): when `profile.settings.autoSyncMembership` is `{"kind":"Member","groupId":"<group>"}`, the profile has no `.minecraft`. The same files are in the shared folder `%APPDATA%\.dawn\auto-sync\groups\<group>\`. We use it when it exists, else the profile's `.minecraft`.
- The Dawn launcher writes a short `options.txt` (no `version`, no keys) before each start. The file written by the game (`mc_options_v2.txt`, or an `options.txt` with a version or keys) wins over it even when it is older. Between two files of the same kind the newer one wins.
- A mod's JSON object holds only values the player changed. A missing `enabled` means "Dawn's default", which we do not know, so the mod is left alone.
- Prefer a 1.8.9 profile. Otherwise use the newest one and import only video settings and mods, not version-specific keys.

### Badlion Client

Badlion runs 1.8.9 from the normal game folder, so its video settings, keys, sounds, servers and resource packs are the vanilla `options.txt` and `servers.dat` in `.minecraft`. It is detected by any of `%APPDATA%\.badlion`, `%APPDATA%\Badlion Client` (`~/.config/...` on Linux) or `<.minecraft>/bac`. Badlion's own mod and HUD settings are not read yet (no sample file); the plan lists them under "Not imported".

### LabyMod

LabyMod is installed into the normal game folder and keeps its data in `<.minecraft>/LabyMod` (LabyMod 3, 1.8.9) or `<.minecraft>/labymod-neo` (LabyMod 4). It is detected by either folder. Like Badlion, it imports the vanilla `options.txt` and `servers.dat` of that game folder; LabyMod addon settings are not read.

Badlion and LabyMod paths are their default folders; they still need a check on a real install on Windows and Linux.

### Vanilla

- `.minecraft/options.txt`, found with `MinecraftDir::locate` from `mako-assets`. Same format as ours. A 1.8.9 file uses LWJGL 2 key codes; a newer file uses key names.

### Sounds, servers and resource packs

- Sounds: the `soundCategory_<name>` lines of `options.txt` (master, music, record, weather, block, hostile, neutral, player, ambient; 0..1) go to `sound` in Mako's `settings.json`. Modern `voice` and `ui` have no Mako category and are listed as not imported.
- Resource packs: `resourcePacks` in `options.txt`. A 1.8.9 list (`["A.zip","B.zip"]`) keeps its order. A modern list (`["vanilla","file/A.zip"]`) drops built-in packs, strips `file/` and is reversed, because modern files list the bottom pack first. At most 64 names, each at most 128 characters. Only the names are imported; the pack files stay where they are and are never copied.
- Servers: `servers.dat` next to `options.txt` (Lunar: `profiles/1.8/servers.dat`, then the shared `.minecraft/servers.dat`). It is uncompressed NBT: a root compound with a `servers` list of compounds holding `name`, `ip`, optional `acceptTextures` (byte) and `hidden` (byte). Our own reader (`crates/mako-import/src/nbt.rs`) checks every length, allows at most 16 levels and 4096 list entries, and never panics. Hidden entries, entries without an address and duplicate addresses are skipped; at most 4096 servers. New servers are appended to Mako's `servers.json`; servers Mako already has are left alone, so nothing is removed or reordered.

## Mod mapping

Lunar and Dawn IDs on the left, Mako IDs on the right. "check" means the meaning must be confirmed before mapping.

| Mako | Lunar | Dawn |
| --- | --- | --- |
| `fps` | `FPS` | `fps` |
| `cps` | `CPS` | `cps` |
| `keystrokes` | `KEYSTROKES` | `keystrokes` |
| `ping` | `PING` | `ping` |
| `direction` | `DIRECTION_HUD` | `direction` |
| `armor_status` | `ARMORSTATUS` | `armorStatus` |
| `potion_status` | `POTION_EFFECTS` | `potionEffects` |
| `coordinates` | `COORDINATES` | `coordinates` |
| `toggle_sprint` | `TOGGLE_SNEAK` (sprint part) | `toggleSprint` |
| `toggle_sneak` | `TOGGLE_SNEAK` | `toggleSprint` (sneak part, check) |
| `freelook` | `FREELOOK` | `perspective` (check) |
| `custom_crosshair` | `CROSSHAIR` | `crosshair` |
| `zoom` | `ZOOM` | `zoom` |
| `item_counter` | `ITEM_COUNTER` | `itemCounter` |
| `playtime` | `PLAYTIME` | `playtime` |
| `day_counter` | `DAY_COUNTER` | none |
| `stopwatch` | `STOPWATCH` | `stopwatch1` |
| `reconnect` | none | `reconnect` |
| `combo_counter` | `COMBO` | `comboDisplay` |
| `clock` | `CLOCK` | `time` |
| `server_address` | `SERVER_ADDRESS` | `serverAddress` |
| `memory` | `MEMORY` | `systemresources` (check) |
| `hurt_cam` | `HURT_CAM` | none |
| `block_outline` | `BLOCK_OUTLINE` | `blockOverlay` |
| `fov_changer` | `FOV` | `fovChanger` |
| `hit_colour` | `HIT_COLOR` | `hitindicator` (check) |
| `nick_hider` | `NICK_HIDER` | `nickHider` |
| `health_indicator` | none (check `NAMETAG`) | `damageIndicator` (check) |
| `cooldowns` | `COOLDOWNS` | none |
| `glint_color` | `GLINT_COLORIZER`, `SHINY_POTS` | `glint` |
| `motion_blur` | `MOTION_BLUR` | `motionBlur` |
| `old_animations` | `ONE_SEVEN_VISUALS` | `animations` |
| `fullbright` | `LIGHTING` (check) | `brightness` |
| `tnt_countdown` | `TNT_COUNTDOWN` | `tnttimer` |
| `environment` | `TIME_CHANGER`, `WEATHER_CHANGER` | `timeChanger`, `weatherchanger` |

Never imported: `REACH_DISPLAY` / `reachDisplay`, `MINIMAP` radar parts, and anything a server would call cheating. Everything else is listed in the summary as "no Mako mod yet".

## HUD positions

Mako stores a `Placement` with `x`, `y` in 0..1 and `scale` in 0.5..3. Lunar and Dawn store an anchor plus an offset in scaled GUI pixels. Convert on a reference scaled screen of 480 × 270 (1920 × 1080 at GUI scale 4): anchor point + offset, divided by the screen size, then `Placement::clamped`. Positions are best effort; the summary says so and the player can fix them in the HUD editor.

## Steps

1. **`mako-import` crate** (library, `thiserror`, `serde_json`, depends on `mako-mods`). Finds installs (Windows and Linux paths), reads the allowlisted files, and returns an `ImportReport`: source client and profile, option lines in 1.8.9 `options.txt` format (with key names converted to LWJGL 2 codes), mod changes (enable, placement, simple settings), and a list of items with no Mako equivalent. No writing. Unit tests with small fixtures we write ourselves (never copies of the founder's files).
2. **Apply and Undo** (done, `mako-import` plus launcher commands, no UI).
   - **Plan.** `preview(report, config_dir, player)` turns the report into an `ImportPlan`: items with stable ids (`option:fov`, `key:key.jump`, `sound:music`, `option:resourcePacks`, `server:mc.hypixel.net`, `mod:zoom`, `mod:zoom:key`, `hud:keystrokes`) in the groups Video, Controls, Sound, Packs, Servers, Mods and HUD. Every item can be switched on or off; all start on. HUD items are marked `best_effort`.
   - **Diff.** Each item has the current Mako value (read from the player's real files) and the imported value, so the UI can show "FOV 70 → 95". Items that would change nothing are marked `unchanged` and are skipped. Everything is serde-serializable for the launcher.
   - **Apply.** `apply(plan, config_dir, player, client_running)`. Options are merged into `options.txt` line by line: matching keys are replaced in place, every other line and the order stay, new keys are appended. Mod changes go through `ModConfig` into `config_dir/mods/<player file>` (`mako_mods::player_file`). Files are written to a temp file in the same folder and renamed. Applying the same plan twice changes nothing the second time and makes no second backup. Server control (`mako:control`) still decides at runtime.
   - **Backups.** Before writing, the exact files that will change are copied to `config_dir/import-backup/<UTC time>-<source>/` (for example `20261120T153012Z-lunar`) with a `manifest.json`: source, profile, time, files (and whether each existed) and the applied item ids. At most 5 backups are kept; the oldest are deleted.
   - **Undo.** `list_backups(config_dir)` (newest first) and `undo(config_dir, backup_id, client_running)`. Undo restores the saved files byte for byte, deletes files the import created, then deletes that backup. Backup ids must match the strict name pattern, and manifest paths may only be `options.txt`, `settings.json`, `servers.json` or `mods/<name>.json`, so nothing outside the config folder is touched. `settings.json` and `servers.json` are merged, so their other fields stay as they are.
   - **Safety.** Apply and Undo refuse to run while Mako Client runs (typed error `ClientRunning`). The config folder must be an absolute path. A broken mod settings file is not overwritten. The source client's folders are only read.
3. **Launcher UI** (done, slimmed after the first founder test: one click only). An "Import from another client" section on the Settings page and a first-start hint on the Play page. Each client with changes has "Import settings" and "Not now"; after an import there is one result line with Undo. Choosing items, the not imported list and past imports are only in the game (step 4). Before this slim-down the launcher card rendered unstyled because of a missing closing brace in `launcher/style.css`. Details: [launcher.md](../launcher.md#settings-import-ui-2026-11-20).
4. **In game** (#332 follow-up). The mod menu has an Import section (Settings, Import): each client has Import settings (one click) and Choose what to import (the full plan with groups, switches, `current → imported`, unchanged and not imported). Detect and the source reading run on a worker thread. Apply is live through `apply_live` (in-memory `options.txt` text and `ModConfig`), with the same backups, so Undo works from the launcher and the game; in game, Undo restores the files and reloads them (`undo_live`). HUD positions apply at once, and the result has Open HUD editor and Undo. The title screen shows the offer at most once, above the logo, with Import settings and Not now; it shares `import-hint.txt` with the launcher.
5. **Sounds, servers, resource packs, Badlion and LabyMod** (done). See the sections above. In game, imported volumes apply at once and are saved with the other settings; new servers are written to `servers.json` and the server list reloads; a new resource pack order reloads the packs. Undo restores all three.
6. **Later.** Badlion and LabyMod mod settings (need sample files), an import card in quick setup (#333), and all Lunar profiles once Mako has profiles ([15-in-game-ui.md](../15-in-game-ui.md)).
