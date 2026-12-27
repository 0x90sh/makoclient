use std::io::Read;

use mako_world::ItemStack;

use crate::codec::{
    MAX_STRING_CHARS, read_i8, read_i16, read_i32, read_string, read_u8, write_i8, write_i16,
    write_i32, write_string, write_u8,
};
use crate::error::Result;
use crate::packet::Packet;
use crate::slot::{read_slot, write_slot};

pub const MAX_WINDOW_TYPE_CHARS: usize = 32;
pub const HORSE_WINDOW_TYPE: &str = "EntityHorse";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenWindow {
    pub window_id: u8,
    pub window_type: String,
    pub title: String,
    pub slot_count: u8,
    pub horse_entity_id: Option<i32>,
}

impl Packet for OpenWindow {
    const ID: i32 = 0x2d;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_u8(out, self.window_id);
        write_string(out, &self.window_type, MAX_WINDOW_TYPE_CHARS)?;
        write_string(out, &self.title, MAX_STRING_CHARS)?;
        write_u8(out, self.slot_count);
        if self.window_type == HORSE_WINDOW_TYPE {
            write_i32(out, self.horse_entity_id.unwrap_or(0));
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        let window_id = read_u8(r)?;
        let window_type = read_string(r, MAX_WINDOW_TYPE_CHARS)?;
        let title = read_string(r, MAX_STRING_CHARS)?;
        let slot_count = read_u8(r)?;
        let horse_entity_id = if window_type == HORSE_WINDOW_TYPE {
            Some(read_i32(r)?)
        } else {
            None
        };
        Ok(Self {
            window_id,
            window_type,
            title,
            slot_count,
            horse_entity_id,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CloseWindow {
    pub window_id: u8,
}

impl Packet for CloseWindow {
    const ID: i32 = 0x2e;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_u8(out, self.window_id);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            window_id: read_u8(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowProperty {
    pub window_id: u8,
    pub property: i16,
    pub value: i16,
}

impl Packet for WindowProperty {
    const ID: i32 = 0x31;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_u8(out, self.window_id);
        write_i16(out, self.property);
        write_i16(out, self.value);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            window_id: read_u8(r)?,
            property: read_i16(r)?,
            value: read_i16(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClickWindow {
    pub window_id: u8,
    pub slot: i16,
    pub button: i8,
    pub action: i16,
    pub mode: i8,
    pub clicked: Option<ItemStack>,
}

impl Packet for ClickWindow {
    const ID: i32 = 0x0e;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_u8(out, self.window_id);
        write_i16(out, self.slot);
        write_i8(out, self.button);
        write_i16(out, self.action);
        write_i8(out, self.mode);
        write_slot(out, self.clicked.as_ref());
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            window_id: read_u8(r)?,
            slot: read_i16(r)?,
            button: read_i8(r)?,
            action: read_i16(r)?,
            mode: read_i8(r)?,
            clicked: read_slot(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CloseWindowRequest {
    pub window_id: u8,
}

impl Packet for CloseWindowRequest {
    const ID: i32 = 0x0d;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_u8(out, self.window_id);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            window_id: read_u8(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreativeInventoryAction {
    pub slot: i16,
    pub item: Option<ItemStack>,
}

impl Packet for CreativeInventoryAction {
    const ID: i32 = 0x10;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_i16(out, self.slot);
        write_slot(out, self.item.as_ref());
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            slot: read_i16(r)?,
            item: read_slot(r)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip<P: Packet + PartialEq + std::fmt::Debug>(p: P) {
        let bytes = p.encode().unwrap();
        assert_eq!(P::decode(&bytes).unwrap(), p);
        crate::mutation::packet::<P>(&bytes);
    }

    #[test]
    fn window_packets_round_trip() {
        round_trip(OpenWindow {
            window_id: 3,
            window_type: "minecraft:chest".into(),
            title: "{\"text\":\"Chest\"}".into(),
            slot_count: 27,
            horse_entity_id: None,
        });
        round_trip(OpenWindow {
            window_id: 4,
            window_type: HORSE_WINDOW_TYPE.into(),
            title: "{\"text\":\"Horse\"}".into(),
            slot_count: 2,
            horse_entity_id: Some(77),
        });
        round_trip(CloseWindow { window_id: 3 });
        round_trip(WindowProperty {
            window_id: 5,
            property: 2,
            value: -1,
        });
        round_trip(CloseWindowRequest { window_id: 9 });
        round_trip(ClickWindow {
            window_id: 0,
            slot: -999,
            button: 1,
            action: 7,
            mode: 0,
            clicked: None,
        });
        round_trip(CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(1, 1, 0)),
        });
        round_trip(CreativeInventoryAction {
            slot: -1,
            item: None,
        });
    }

    #[test]
    fn creative_inventory_action_wire_matches_the_protocol() {
        let action = CreativeInventoryAction {
            slot: 36,
            item: Some(ItemStack::new(1, 1, 0)),
        };
        assert_eq!(
            action.encode().unwrap(),
            vec![0x10, 0x00, 0x24, 0x00, 0x01, 0x01, 0x00, 0x00, 0x00]
        );
        let drop = CreativeInventoryAction {
            slot: -1,
            item: None,
        };
        assert_eq!(drop.encode().unwrap(), vec![0x10, 0xff, 0xff, 0xff, 0xff]);
        assert!(CreativeInventoryAction::decode(&[0x10, 0x00, 0x24]).is_err());
    }

    #[test]
    fn click_window_wire_matches_the_protocol() {
        let click = ClickWindow {
            window_id: 2,
            slot: 12,
            button: 0,
            action: 5,
            mode: 1,
            clicked: None,
        };
        assert_eq!(
            click.encode().unwrap(),
            vec![0x0e, 2, 0, 12, 0, 0, 5, 1, 0xff, 0xff]
        );
        assert!(ClickWindow::decode(&[0x0e, 2, 0, 12, 0, 0, 5, 1]).is_err());
    }
}
