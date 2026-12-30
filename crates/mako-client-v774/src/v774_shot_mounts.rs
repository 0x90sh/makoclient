//! The windows of summoned mounts in the picture tool, which has no server that would send them.

use mako_protocol::v774::PlayEvent;
use mako_protocol::v774::entities::clientbound::OpenHorseScreen;
use mako_protocol::v774::slot::Slot;
use mako_protocol::v774::slot::clientbound::ContainerSetContent;
use mako_world_v774::menus::{MOUNT_SLOTS, mount_menu};

const WINDOW: i32 = 1;
const PLAYER_ROWS: usize = 36;
/// The chest of a donkey and a mule (oracle run 52211941181: 15 slots).
const DONKEY_COLUMNS: i32 = 5;

pub struct MountWindow {
    columns: i32,
    items: Vec<Slot>,
}

impl MountWindow {
    /// The window of a mob summoned with the text `nbt`, `None` for one that has none.
    pub fn of(mob: &str, nbt: &str, item: impl Fn(&str, i32) -> Option<Slot>) -> Option<Self> {
        let number = |key: &str| -> Option<i32> {
            let rest = nbt.split(key).nth(1)?;
            let end = rest.find(|c: char| !c.is_ascii_digit());
            rest[..end.unwrap_or(rest.len())].parse().ok()
        };
        let columns = match mob.trim_start_matches("minecraft:") {
            _ if !nbt.contains("ChestedHorse:1b") => 0,
            "llama" | "trader_llama" => number("Strength:").unwrap_or(1),
            _ => DONKEY_COLUMNS,
        };
        let slots = mount_menu(mob, columns)?.container_slots();
        let mut items = vec![Slot::empty(); slots + PLAYER_ROWS];
        let id = |rest: &str| rest.split('"').next().unwrap_or("").to_string();
        for (slot, key) in ["saddle:{id:\"", "body:{id:\""].into_iter().enumerate() {
            let worn = nbt.split(key).nth(1).and_then(|rest| item(&id(rest), 1));
            items[slot] = worn.unwrap_or_default();
        }
        // Items:[{Slot:0b,id:"minecraft:apple",count:5},...]
        let chest = nbt.split("Items:[").nth(1).unwrap_or("");
        for entry in chest.split("{Slot:").skip(1) {
            let slot = entry
                .split('b')
                .next()
                .and_then(|n| n.parse::<usize>().ok());
            let name = entry.split("id:\"").nth(1).map(id).unwrap_or_default();
            let count = entry.split("count:").nth(1).and_then(|rest| {
                let end = rest.find(|c: char| !c.is_ascii_digit())?;
                rest[..end].parse().ok()
            });
            let cell = slot.and_then(|slot| items[..slots].get_mut(MOUNT_SLOTS + slot));
            if let (Some(cell), Some(stack)) = (cell, item(&name, count.unwrap_or(1))) {
                *cell = stack;
            }
        }
        Some(Self { columns, items })
    }

    /// Lets the server open it for the entity `mob`.
    pub fn open(&self, mob: i32, out: &mut Vec<PlayEvent>) {
        out.push(PlayEvent::OpenHorseScreen(OpenHorseScreen {
            container_id: WINDOW,
            columns: self.columns,
            entity_id: mob,
        }));
        out.push(PlayEvent::ContainerSetContent(Box::new(
            ContainerSetContent {
                container_id: WINDOW,
                state_id: 1,
                items: self.items.clone(),
                carried_item: Slot::empty(),
            },
        )));
    }
}
