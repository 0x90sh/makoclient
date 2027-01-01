//! Counts the still water and lava of our own land that would run if something touched it. Not for the repository.
use std::collections::BTreeMap;

use mako_integrated_server::v774::{ServerWorld, TerrainBlocks};
use mako_world_v774::{AIR, Dimension};

mod game_blocks;

#[test]
fn open_water() {
    let registry = game_blocks::game().unwrap().registry;
    let mut text = String::new();
    for seed in [0, 7, 42, 12345, -99] {
        for generator in ["first", "current"] {
            let mut world = match generator {
                "first" => ServerWorld::generated(
                    Dimension::OVERWORLD,
                    TerrainBlocks::from_registry(&registry),
                    seed,
                ),
                _ => ServerWorld::generated_current(Dimension::OVERWORLD, &registry, seed),
            };
            let mut found: BTreeMap<String, [u32; 3]> = BTreeMap::new();
            let mut first = Vec::new();
            for x in -96..96 {
                for z in -96..96 {
                    for y in -63..200 {
                        let state = world.block(x, y, z).unwrap_or(AIR);
                        let Some(name @ ("water" | "lava")) = registry.short_name(state) else {
                            continue;
                        };
                        let name = name.to_string();
                        let count = found.entry(name.clone()).or_default();
                        count[0] += 1;
                        let below = world.block(x, y - 1, z) == Some(AIR);
                        let beside = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                            .iter()
                            .any(|(dx, dz)| world.block(x + dx, y, z + dz) == Some(AIR));
                        count[1] += u32::from(below);
                        count[2] += u32::from(beside && !below);
                        if (below || beside) && first.len() < 4 {
                            first.push((name, x, y, z));
                        }
                    }
                }
            }
            text += &format!("\n{seed} {generator}: {found:?} {first:?}");
        }
    }
    panic!("all, over air, open at a side{text}");
}
