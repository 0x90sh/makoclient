//! The cartography table: enlarges, locks and copies maps.

use std::sync::PoisonError;

use mako_protocol::v774::slot::{DataComponent, Slot};
use mako_world_v774::MenuKind;

use super::{Bench, Station, Taken};
use crate::v774::items::Rng;
use crate::v774::session::ServerConfig;

const MAP: usize = 0;
const ADDITION: usize = 1;
const RESULT: usize = 2;

#[derive(Debug)]
pub(super) struct CartographyTable;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Work {
    Lock,
    Enlarge,
    Copy,
}

fn map_id(stack: &Slot) -> Option<i32> {
    stack.added.iter().find_map(|component| match component {
        DataComponent::MapId(id) => Some(*id),
        _ => None,
    })
}

/// What can be done with what lies at the table, and the id of the map (scene `maps` of
/// `tools/server-probe/stations.py`).
fn work(bench: &Bench, config: &ServerConfig) -> Option<(Work, i32)> {
    let [map, addition] = [&bench.slots[MAP], &bench.slots[ADDITION]];
    if map.is_empty() || addition.is_empty() {
        return None;
    }
    let id = map_id(map)?;
    let maps = config.maps.lock().unwrap_or_else(PoisonError::into_inner);
    let addition = config.items.name(u16::try_from(addition.item_id).ok()?)?;
    let work = match addition {
        "minecraft:map" => Work::Copy,
        "minecraft:paper" if !maps.is_locked(id) && maps.can_zoom_out(id) => Work::Enlarge,
        "minecraft:glass_pane" if !maps.is_locked(id) => Work::Lock,
        _ => return None,
    };
    maps.knows(id).then_some((work, id))
}

fn is_mark(component: &DataComponent) -> bool {
    matches!(component, DataComponent::MapPostProcessing(_))
}

impl Station for CartographyTable {
    fn kind(&self) -> MenuKind {
        MenuKind::CartographyTable
    }

    fn title(&self) -> &'static str {
        "container.cartography_table"
    }

    /// The result still has the id of the old map, and a mark of what becomes of it once it is taken.
    fn follow(&mut self, bench: &mut Bench, config: &ServerConfig, _: &[Slot]) {
        let work = work(bench, config).map(|(work, _)| work);
        let mut result = Slot {
            count: if work == Some(Work::Copy) { 2 } else { 1 },
            ..bench.slots[MAP].clone()
        };
        let mark = match work {
            None => {
                bench.slots[RESULT] = Slot::empty();
                return;
            }
            Some(Work::Copy) => None,
            Some(Work::Lock) => Some(0),
            Some(Work::Enlarge) => Some(1),
        };
        if let Some(mark) = mark {
            result.added.retain(|component| !is_mark(component));
            result.added.push(DataComponent::MapPostProcessing(mark));
        }
        bench.slots[RESULT] = result;
    }

    fn take(
        &mut self,
        bench: &mut Bench,
        config: &ServerConfig,
        result: &mut Slot,
        _: &mut Rng,
        taken: &mut Taken,
    ) {
        if let Some((work, old)) = work(bench, config)
            && work != Work::Copy
        {
            let mut maps = config.maps.lock().unwrap_or_else(PoisonError::into_inner);
            let new = match work {
                Work::Lock => maps.lock(old),
                _ => maps.zoom_out(old),
            };
            result.added.retain(|component| !is_mark(component));
            for component in &mut result.added {
                if let DataComponent::MapId(id) = component {
                    *id = new;
                }
            }
            taken.map = Some(new);
        }
        taken.sound = Some("ui.cartography_table.take_result");
        bench.use_up(MAP..RESULT);
    }
}
