use mako_physics_v774::Direction;
use mako_world_v774::BlockState;
use mako_world_v774::block_sounds::use_event;

use super::{Cell, Ground, How, Kind, Priority, beside, side_named};

const STONE_TICKS: u32 = 20;
const WOODEN_TICKS: u32 = 30;

/// They come out by themselves (`button_alone`).
pub(super) struct Buttons;

fn is_pressed(ground: &Ground<'_>, state: BlockState) -> bool {
    ground.registry().property(state, "powered") == Some("true")
}

/// The neighbours of the button hear of it, then those of the block it hangs on.
fn tell(ground: &mut Ground<'_>, at: Cell, state: BlockState) {
    let registry = ground.registry();
    let hangs_on = match registry.property(state, "face") {
        Some("floor") => Direction::Down,
        Some("ceiling") => Direction::Up,
        _ => registry
            .property(state, "facing")
            .and_then(side_named)
            .map_or(Direction::Down, Direction::opposite),
    };
    let button = ground.block_of(state);
    ground.update_around(at, button);
    ground.update_around(beside(at, hangs_on), button);
}

/// What follows when somebody has pressed the button, which is `state` now.
pub(in crate::v774) fn pressed(ground: &mut Ground<'_>, at: Cell, state: BlockState) {
    tell(ground, at, state);
    let stone = ground.is(state, "stone_button") || ground.is(state, "polished_blackstone_button");
    let ticks = if stone { STONE_TICKS } else { WOODEN_TICKS };
    ground.ask(at, state, ticks, Priority::Normal);
}

impl Kind for Buttons {
    fn covers(&self, name: &str) -> bool {
        name.ends_with("_button")
    }

    fn gone(&self, ground: &mut Ground<'_>, at: Cell, state: BlockState, now: BlockState, _: How) {
        if is_pressed(ground, state) && ground.block_of(now) != ground.block_of(state) {
            tell(ground, at, state);
        }
    }

    fn tick(&self, ground: &mut Ground<'_>, at: Cell, state: BlockState) {
        if !is_pressed(ground, state) {
            return;
        }
        let out = ground.with(state, "powered", "false");
        ground.set(at, out, How::ALL);
        tell(ground, at, out);
        let name = ground.registry().short_name(out).unwrap_or_default();
        let event = use_event(name, "button", false).replace("click_on", "click_off");
        ground.sound(at, &event, 1.0, 1.0);
    }
}
