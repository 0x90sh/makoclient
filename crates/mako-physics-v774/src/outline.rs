//! Block outlines, which the crosshair hits: the real client's own shape of every block state,
//! written by `tools/gen-outline-table.py` from the oracle's probe. Collision boxes are a
//! different thing (buttons and flowers have none, fences reach higher).

use std::sync::OnceLock;

use mako_world_v774::{BlockRegistry, BlockState};
use rustc_hash::FxHashMap;

use crate::aabb::Aabb;

/// One shape of the table: its boxes as `[min x, min y, min z, max x, max y, max z]` in the cell.
pub type Outline = u16;

struct Block {
    /// The properties the shape depends on, each with its values in table order.
    properties: Vec<(&'static str, Vec<&'static str>)>,
    /// One shape per combination of values, the last property turning fastest.
    shapes: Vec<Outline>,
}

#[derive(Default)]
struct Table {
    shapes: Vec<Vec<[f64; 6]>>,
    blocks: FxHashMap<&'static str, Block>,
}

fn parse(text: &'static str) -> Table {
    let mut table = Table::default();
    for line in text.lines() {
        if let Some(boxes) = line.strip_prefix('=') {
            let shape = boxes
                .split(';')
                .filter_map(|one| {
                    let mut numbers = one.split(',').map(str::parse::<f64>);
                    let mut next = || numbers.next()?.ok();
                    Some([next()?, next()?, next()?, next()?, next()?, next()?])
                })
                .collect();
            table.shapes.push(shape);
            continue;
        }
        let mut fields = line.split('|');
        let (Some(name), Some(properties), Some(shapes)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let properties = properties
            .split(';')
            .filter_map(|p| p.split_once(':'))
            .map(|(key, values)| (key, values.split(',').collect()))
            .collect();
        let shapes = shapes.split(' ').filter_map(|s| s.parse().ok()).collect();
        table.blocks.insert(name, Block { properties, shapes });
    }
    table
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| parse(include_str!("../data/outlines.txt")))
}

/// The shape of a block called `short_name` whose properties `property` answers; `None` for a
/// block the table does not know. A property it cannot answer counts as its first value.
pub fn find<'a>(short_name: &str, property: impl Fn(&str) -> Option<&'a str>) -> Option<Outline> {
    let block = table().blocks.get(short_name)?;
    let mut index = 0;
    for (key, values) in &block.properties {
        let value = property(key);
        let at = value.and_then(|value| values.iter().position(|v| *v == value));
        index = index * values.len() + at.unwrap_or(0);
    }
    block.shapes.get(index).copied()
}

/// The shape of a state of `registry`.
pub fn of_state(registry: &BlockRegistry, state: BlockState) -> Option<Outline> {
    let name = registry.short_name(state)?;
    find(name, |key| registry.property(state, key))
}

/// The boxes of `shape` inside their cell.
pub fn boxes(shape: Outline) -> &'static [[f64; 6]] {
    table()
        .shapes
        .get(usize::from(shape))
        .map_or(&[], Vec::as_slice)
}

/// Pushes `shape` at `pos`, moved by `offset` inside the cell (see
/// [`mako_world_v774::position::outline_offset`]).
pub fn push(shape: Outline, offset: [f64; 3], pos: [i32; 3], out: &mut Vec<Aabb>) {
    let [x, y, z] = pos.map(f64::from);
    let [dx, dy, dz] = offset;
    out.extend(boxes(shape).iter().map(|b| {
        Aabb::new(
            x + (b[0] + dx),
            y + (b[1] + dy),
            z + (b[2] + dz),
            x + (b[3] + dx),
            y + (b[4] + dy),
            z + (b[5] + dz),
        )
    }));
}
