use serde_json::Value;

use super::blocks::{BlockSet, Fluid, State};
use super::level::Pos;
use super::number::float;
use super::{Builder, Context, Feature};

/// How a spread step moves, by the number drawn for it.
const STEPS: [(i32, i32, i32); 6] = Pos::SIDES;
/// The order in which the four sides of the base are tried.
const SPREAD: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

struct Pointed {
    taller: f32,
    spread: f32,
    second: f32,
    third: f32,
    replaceable: BlockSet,
    rock: State,
    /// By direction (up, down), dry or in water, and tip or frustum.
    shapes: [[[State; 2]; 2]; 2],
}

pub fn build(value: &Value, builder: &mut Builder<'_>) -> Result<Box<dyn Feature>, String> {
    let chance = |key: &str| float(value, key).map(|chance| chance as f32);
    let blocks = &mut *builder.blocks;
    let mut shape = |direction: &str, water: &str, thickness: &str| {
        blocks.parse(&serde_json::json!({
            "Name": "minecraft:pointed_dripstone",
            "Properties": {
                "thickness": thickness,
                "vertical_direction": direction,
                "waterlogged": water,
            },
        }))
    };
    let mut shapes = [[[0; 2]; 2]; 2];
    for (direction, shapes) in ["up", "down"].iter().zip(&mut shapes) {
        for (water, shapes) in ["false", "true"].iter().zip(shapes) {
            *shapes = [
                shape(direction, water, "tip")?,
                shape(direction, water, "frustum")?,
            ];
        }
    }
    Ok(Box::new(Pointed {
        taller: chance("chance_of_taller_dripstone")?,
        spread: chance("chance_of_directional_spread")?,
        second: chance("chance_of_spread_radius2")?,
        third: chance("chance_of_spread_radius3")?,
        replaceable: blocks.tag("minecraft:dripstone_replaceable_blocks"),
        rock: blocks.intern("minecraft:dripstone_block"),
        shapes,
    }))
}

impl Pointed {
    fn holds(&self, cx: &Context<'_>, at: Pos) -> bool {
        let state = cx.level.state(at);
        state == self.rock || self.replaceable.contains(cx.blocks, state)
    }

    fn harden(&self, cx: &mut Context<'_>, at: Pos) {
        if self.replaceable.contains(cx.blocks, cx.level.state(at)) {
            cx.set(at, self.rock);
        }
    }

    fn step(&self, cx: &mut Context<'_>, from: Pos) -> Pos {
        let (x, y, z) = STEPS[cx.random.next_int(6) as usize];
        let at = from.offset(x, y, z);
        self.harden(cx, at);
        at
    }

    fn widen(&self, cx: &mut Context<'_>, base: Pos) {
        self.harden(cx, base);
        for (x, z) in if super::mutant() == 10 { [(0, -1), (0, 1), (1, 0), (-1, 0)] } else { SPREAD } {
            if cx.random.next_float() >= self.spread {
                continue;
            }
            let first = base.offset(x, 0, z);
            self.harden(cx, first);
            if cx.random.next_float() >= self.second {
                continue;
            }
            let second = self.step(cx, first);
            if cx.random.next_float() < self.third {
                self.step(cx, second);
            }
        }
    }

    fn grow(&self, cx: &mut Context<'_>, at: Pos, hangs: bool, frustum: bool) {
        let water = cx.blocks.info(cx.level.state(at)).fluid == Some(Fluid::Water);
        let state = self.shapes[usize::from(hangs)][usize::from(water)][usize::from(frustum)];
        cx.set(at, state);
    }
}

impl Feature for Pointed {
    fn place(&self, cx: &mut Context<'_>, at: Pos) -> bool {
        let (stands, hangs) = (
            self.holds(cx, at.offset(0, -1, 0)),
            self.holds(cx, at.offset(0, 1, 0)),
        );
        let hangs = match (stands, hangs) {
            (false, false) => return false,
            (true, true) => cx.random.next_bool(),
            (_, hangs) => hangs,
        };
        let outward = if hangs { -1 } else { 1 };
        self.widen(cx, at.offset(0, -outward, 0));
        let next = at.offset(0, outward, 0);
        let long = cx.random.next_float() < self.taller;
        let room = cx.level.state(next);
        let room = cx.blocks.is_air(room) || cx.blocks.info(room).block == "minecraft:water";
        self.grow(cx, at, hangs, long && room);
        if long && room {
            self.grow(cx, next, hangs, false);
        }
        true
    }
}
