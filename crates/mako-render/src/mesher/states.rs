//! What the mesher asks about a block state, in one word per state.

use std::sync::OnceLock;

use mako_world::BlockState;
use mako_world::blocks::{RenderKind, render_tables};
use mako_world::light::{MAX_LIGHT, light_tables};

pub(super) const OCCLUDES: u32 = 1;
pub(super) const LEAVES: u32 = 1 << 1;
/// Not a full cube, but no light gets in: it shows the brightest light around it.
pub(super) const LIT_FROM_AROUND: u32 = 1 << 2;
pub(super) const ROTATES_TOP: u32 = 1 << 3;
pub(super) const WATER: u32 = 1 << 4;
pub(super) const LAVA: u32 = 1 << 5;
/// A liquid source or a falling liquid.
pub(super) const STILL: u32 = 1 << 6;
pub(super) const GLOWS: u32 = 1 << 7;
/// Drawn, but neither a cube nor a liquid: plants, models and cubes that hide the faces
/// between two of their kind.
pub(super) const SPECIAL: u32 = 1 << 8;
const GROUP_SHIFT: u32 = 9;
const GROUP_MASK: u32 = 0x3FF;
pub(super) const CUBE_SHIFT: u32 = 20;
/// A cube whose faces only an occluding neighbour hides.
pub(super) const CUBE: u32 = 1 << CUBE_SHIFT;

/// Block ids end far below 256 in 1.8.9, so the last entry stands for all states above it too.
const STATES: usize = 4096;

pub(super) struct StateBits(Box<[u32; STATES]>);

impl StateBits {
    pub(super) fn of(&self, state: BlockState) -> u32 {
        self.0[usize::from(state.0).min(STATES - 1)]
    }

    /// Blocks of the same group hide the faces between them. 0 is no group.
    pub(super) fn group(&self, state: BlockState) -> u32 {
        self.of(state) >> GROUP_SHIFT & GROUP_MASK
    }
}

pub(super) fn state_bits() -> &'static StateBits {
    static BITS: OnceLock<StateBits> = OnceLock::new();
    BITS.get_or_init(|| {
        let mut bits = Box::new([0; STATES]);
        for (state, bits) in (0..).zip(bits.iter_mut()) {
            *bits = describe(BlockState(state));
        }
        StateBits(bits)
    })
}

fn describe(state: BlockState) -> u32 {
    let info = render_tables().state(state);
    let light = light_tables();
    let group = u32::from(info.group);
    let cube = matches!(
        info.kind,
        RenderKind::Solid | RenderKind::Cutout | RenderKind::Translucent
    ) && !info.liquid
        && group == 0;
    let flags = [
        (info.occludes, OCCLUDES),
        (matches!(state.id(), 18 | 161), LEAVES),
        (
            !info.occludes && light.opacity(state) >= MAX_LIGHT,
            LIT_FROM_AROUND,
        ),
        (matches!(state.id(), 2 | 3 | 12), ROTATES_TOP),
        (matches!(state.id(), 8 | 9), WATER),
        (matches!(state.id(), 10 | 11), LAVA),
        (
            info.liquid && (state.meta() == 0 || state.meta() >= 8),
            STILL,
        ),
        (light.emission(state) > 0, GLOWS),
        (
            !cube && !info.liquid && info.kind != RenderKind::Air,
            SPECIAL,
        ),
        (cube, CUBE),
    ];
    let set = flags.iter().filter(|(on, _)| *on);
    set.fold((group & GROUP_MASK) << GROUP_SHIFT, |bits, (_, flag)| {
        bits | flag
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_is_described_even_above_the_table() {
        let bits = state_bits();
        for state in (0..=u16::MAX).map(BlockState) {
            let info = render_tables().state(state);
            assert_eq!(bits.of(state), describe(state), "{state:?}");
            assert_eq!(bits.group(state), u32::from(info.group), "{state:?}");
        }
    }

    #[test]
    fn a_state_is_drawn_in_at_most_one_way() {
        let bits = state_bits();
        for state in (0..=u16::MAX).map(BlockState) {
            let ways = [CUBE, SPECIAL, WATER, LAVA]
                .iter()
                .filter(|way| bits.of(state) & **way != 0)
                .count();
            let drawn = render_tables().state(state).kind != RenderKind::Air;
            assert_eq!(ways, usize::from(drawn), "{state:?}");
        }
        assert_eq!(bits.of(BlockState::AIR), 0);
    }
}
