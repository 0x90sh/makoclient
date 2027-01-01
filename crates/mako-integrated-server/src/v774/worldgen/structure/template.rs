//! Structure templates: gzip NBT with `size` and `blocks` (Minecraft Wiki, "Structure file").
//! Rotation turns positions clockwise seen from above, around a pivot.

use std::io::Read;

use mako_protocol::v774::nbt::{Nbt, read_network_nbt};

const MAX_BYTES: u64 = 16 << 20;
const MAX_SIZE: i32 = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rotation {
    None,
    Clockwise90,
    Clockwise180,
    CounterClockwise90,
}

impl Rotation {
    pub const ALL: [Self; 4] = [
        Self::None,
        Self::Clockwise90,
        Self::Clockwise180,
        Self::CounterClockwise90,
    ];

    fn quarter_turns(self) -> usize {
        match self {
            Self::None => 0,
            Self::Clockwise90 => 1,
            Self::Clockwise180 => 2,
            Self::CounterClockwise90 => 3,
        }
    }

    pub fn apply(self, pos: [i32; 3], pivot: [i32; 3]) -> [i32; 3] {
        let (mut dx, mut dz) = (pos[0] - pivot[0], pos[2] - pivot[2]);
        for _ in 0..self.quarter_turns() {
            (dx, dz) = (-dz, dx);
        }
        [pivot[0] + dx, pos[1], pivot[2] + dz]
    }
}

#[derive(Debug, Clone)]
pub struct TemplateBlock {
    pub pos: [i32; 3],
    pub jigsaw_name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Template {
    pub size: [i32; 3],
    pub blocks: Vec<TemplateBlock>,
}

fn list<'a>(tag: &'a Nbt, key: &str) -> Result<&'a [Nbt], String> {
    match tag.get(key) {
        Some(Nbt::List(items)) => Ok(items),
        _ => Err(format!("no list {key}")),
    }
}

fn triple(tag: &Nbt, key: &str) -> Result<[i32; 3], String> {
    let mut out = [0; 3];
    let items = list(tag, key)?;
    if items.len() != 3 {
        return Err(format!("{key} is not a triple"));
    }
    for (slot, item) in out.iter_mut().zip(items) {
        match item {
            Nbt::Int(v) if (0..=MAX_SIZE).contains(v) => *slot = *v,
            _ => return Err(format!("bad value in {key}")),
        }
    }
    Ok(out)
}

impl Template {
    pub fn from_gzip(bytes: &[u8]) -> Result<Self, String> {
        let mut data = Vec::new();
        flate2::read::GzDecoder::new(bytes)
            .take(MAX_BYTES)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        let name = match data.get(..3) {
            Some(&[10, hi, lo]) => usize::from(u16::from_be_bytes([hi, lo])),
            _ => return Err("not an NBT compound".into()),
        };
        let mut network = vec![10u8];
        network.extend_from_slice(data.get(3 + name..).ok_or("truncated name")?);
        let root = read_network_nbt(&mut network.as_slice()).map_err(|e| e.to_string())?;
        Self::from_nbt(&root)
    }

    fn from_nbt(root: &Nbt) -> Result<Self, String> {
        let size = triple(root, "size")?;
        let blocks = list(root, "blocks")?
            .iter()
            .map(|block| {
                let jigsaw_name = block
                    .get("nbt")
                    .and_then(|n| n.get("name"))
                    .and_then(Nbt::as_str)
                    .map(str::to_owned);
                Ok(TemplateBlock {
                    pos: triple(block, "pos")?,
                    jigsaw_name,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Self { size, blocks })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_turns_positions() {
        let turn = Rotation::Clockwise90;
        assert_eq!(turn.apply([1, 2, 0], [0, 0, 0]), [0, 2, 1]);
        assert_eq!(turn.apply([3, 0, 5], [3, 0, 5]), [3, 0, 5]);
    }
}
