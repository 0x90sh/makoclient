# 1.21.11 surface rules: sources and state

Code: `crates/mako-integrated-server/src/v774/worldgen/surface.rs`, entry point `Surface::apply`. No Mojang code was read and no game data is committed.

## Sources

| Fact | Source |
| --- | --- |
| Rule and condition types, surface depth formula, secondary depth map, vertical gradient probability, meaning of each condition | Minecraft Wiki "Material rule" (CC BY-NC-SA 3.0, facts only) |
| Temperature falls by 0.00125 per block above Y 80, snow below 0.15 | Minecraft Wiki "Biome" |
| Router entry `preliminary_surface_level` | Minecraft Wiki "Noise router" |
| Terracotta bands exist, table not published | Minecraft Wiki "Badlands" |
| Rule tree and field names, noise and biome values | Player's own jar, read at run time |
| Block position hash | `crates/mako-render/src/mesher.rs` |
| Positional random seeding | Same scheme as the named noises (`worldgen/rng.rs`), confirmed by bedrock and deepslate in the oracle |

The wiki pages were read at their latest revision on 2026-12-30.

## Measured with the oracle (stage T0, run 52794666570)

Preliminary surface margin of -8 plus the surface depth, steep height difference of 4, stone depth counted from 1, water and `y_above` shifts of 0. Each is a field of `Tuning`, and the test prints how other values compare.

## Not matching yet

- Terracotta bands (`bandlands` places plain terracotta).
- Eroded badlands pillars and frozen ocean icebergs.
- Some dirt, gravel and sand below the surface where vanilla keeps stone or deepslate, mostly in amplified worlds.
- `steep` was only exercised in some areas, and the noise in the biome temperature is left out.
