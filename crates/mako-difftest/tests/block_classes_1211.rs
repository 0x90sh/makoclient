//! Which blocks are opaque is worked out from their names. The light table holds what every state
//! does to light in the real 1.21.11 client.

mod game_blocks;

use std::collections::BTreeSet;
use std::error::Error;

use mako_world_v774::BlockRenderClass;
use mako_world_v774::light::LightTable;

/// A block that stops all light is an opaque cube, but for tinted glass. Checked in pictures and
/// in the light of 1,201 states for the ones that were wrong once: sea lanterns, jack o'lanterns
/// and muddy mangrove roots (oracle runs 52337471120 and 52352274960).
#[test]
fn only_tinted_glass_stops_all_light_and_is_not_opaque() -> Result<(), Box<dyn Error>> {
    let registry = game_blocks::game()?.registry;
    let table = LightTable::get();
    let (mut dark, mut others) = (0, BTreeSet::new());
    for state in 0..registry.state_count() as u32 {
        if table.profile(state).dampening < 15 {
            continue;
        }
        dark += 1;
        if registry.render_class(state) != BlockRenderClass::Opaque {
            others.insert(
                registry
                    .short_name(state)
                    .ok_or("a state without a block")?,
            );
        }
    }
    assert_eq!(others, BTreeSet::from(["tinted_glass"]));
    assert_eq!(dark, 2559);
    Ok(())
}
