//! Structure templates: gzip NBT with `size`, `palette` (or `palettes`) and `blocks`
//! (Minecraft Wiki, "Structure file"). Rotation turns positions and the `facing`, `axis` and side
//! properties of block states clockwise seen from above, around a pivot.

use std::io::Read;

use mako_protocol::v774::nbt::{Nbt, read_network_nbt};

use super::super::data::full_id;

const MAX_BYTES: u64 = 16 << 20;
const MAX_SIZE: i32 = 256;
const SIDES: [&str; 4] = ["north", "east", "south", "west"];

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

    fn side(self, side: &str) -> Option<&'static str> {
        let i = SIDES.iter().position(|&s| s == side)?;
        Some(SIDES[(i + self.quarter_turns()) % 4])
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateState {
    pub name: String,
    pub properties: Vec<(String, String)>,
}

fn mirror<'a>(key: &'a str, value: &'a str) -> (&'a str, &'a str) {
    let swapped = |text: &'a str| match text {
        "east" => "west",
        "west" => "east",
        "inner_left" => "inner_right",
        "inner_right" => "inner_left",
        "outer_left" => "outer_right",
        "outer_right" => "outer_left",
        _ => text,
    };
    match key {
        "facing" | "shape" => (key, swapped(value)),
        _ => (swapped(key), value),
    }
}

impl TemplateState {
    /// Reads `minecraft:name[key=value,...]`.
    fn parse(text: &str) -> Self {
        let (name, rest) = text.split_once('[').unwrap_or((text, ""));
        let properties = rest
            .trim_end_matches(']')
            .split(',')
            .filter_map(|pair| pair.split_once('='))
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        Self {
            name: full_id(name),
            properties,
        }
    }

    pub fn rotated(&self, rotation: Rotation) -> String {
        self.placed(false, rotation)
    }

    /// The state mirrored from east to west if asked for, then turned.
    pub fn placed(&self, mirrored: bool, rotation: Rotation) -> String {
        let mut properties: Vec<(&str, &str)> = self
            .properties
            .iter()
            .map(|(key, value)| match (key.as_str(), value.as_str()) {
                (key, value) if mirrored => mirror(key, value),
                pair => pair,
            })
            .map(|(key, value)| match key {
                "facing" => (key, rotation.side(value).unwrap_or(value)),
                "axis" if rotation.quarter_turns() % 2 == 1 && value == "x" => ("axis", "z"),
                "axis" if rotation.quarter_turns() % 2 == 1 && value == "z" => ("axis", "x"),
                side => (rotation.side(side).unwrap_or(side), value),
            })
            .collect();
        if properties.is_empty() {
            return self.name.clone();
        }
        properties.sort_unstable();
        let inner: Vec<String> = properties.iter().map(|(k, v)| format!("{k}={v}")).collect();
        format!("{}[{}]", self.name, inner.join(","))
    }
}

#[derive(Debug, Clone)]
pub struct TemplateBlock {
    pub pos: [i32; 3],
    pub state: usize,
    pub jigsaw_name: Option<String>,
    pub marker: Option<String>,
    /// What a jigsaw block turns into.
    pub final_state: Option<TemplateState>,
}

#[derive(Debug, Clone)]
pub struct Template {
    pub size: [i32; 3],
    pub palettes: Vec<Vec<TemplateState>>,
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

fn palette(items: &[Nbt]) -> Result<Vec<TemplateState>, String> {
    items
        .iter()
        .map(|entry| {
            let name = entry
                .get("Name")
                .and_then(Nbt::as_str)
                .ok_or("palette entry without Name")?
                .to_owned();
            let properties = match entry.get("Properties") {
                Some(Nbt::Compound(entries)) => entries
                    .iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                    .collect(),
                _ => Vec::new(),
            };
            Ok(TemplateState { name, properties })
        })
        .collect()
}

impl Template {
    /// Every block with its state in the first palette.
    pub fn states(&self) -> impl Iterator<Item = ([i32; 3], &TemplateState)> {
        self.states_of(0)
    }

    pub fn states_of(&self, palette: usize) -> impl Iterator<Item = ([i32; 3], &TemplateState)> {
        let palette = self.palettes.get(palette).map_or(&[][..], Vec::as_slice);
        self.blocks
            .iter()
            .filter_map(|block| Some((block.pos, palette.get(block.state)?)))
    }

    /// Jigsaw blocks and what they turn into.
    pub fn jigsaws(&self) -> impl Iterator<Item = ([i32; 3], &TemplateState)> {
        self.blocks
            .iter()
            .filter_map(|block| Some((block.pos, block.final_state.as_ref()?)))
    }

    /// Position and text of the data markers, in template order.
    pub fn markers(&self) -> impl Iterator<Item = ([i32; 3], &str)> {
        self.blocks
            .iter()
            .filter_map(|block| Some((block.pos, block.marker.as_deref()?)))
    }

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
        let palettes = match list(root, "palettes") {
            Ok(all) => all
                .iter()
                .map(|p| match p {
                    Nbt::List(items) => palette(items),
                    _ => Err("bad palettes".into()),
                })
                .collect::<Result<Vec<_>, String>>()?,
            Err(_) => vec![palette(list(root, "palette")?)?],
        };
        let states = palettes.iter().map(Vec::len).min().unwrap_or(0);
        let blocks = list(root, "blocks")?
            .iter()
            .map(|block| {
                let state = match block.get("state") {
                    Some(Nbt::Int(v)) => usize::try_from(*v).ok().filter(|&v| v < states),
                    _ => None,
                }
                .ok_or("block with a bad state")?;
                let text = |key: &str| {
                    block
                        .get("nbt")
                        .and_then(|n| n.get(key))
                        .and_then(Nbt::as_str)
                        .map(str::to_owned)
                };
                Ok(TemplateBlock {
                    pos: triple(block, "pos")?,
                    state,
                    jigsaw_name: text("name"),
                    marker: text("metadata"),
                    final_state: text("final_state").map(|s| TemplateState::parse(&s)),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Self {
            size,
            palettes,
            blocks,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(properties: &[(&str, &str)]) -> TemplateState {
        TemplateState {
            name: "test:block".into(),
            properties: properties
                .iter()
                .map(|&(k, v)| (k.to_owned(), v.to_owned()))
                .collect(),
        }
    }

    #[test]
    fn rotation_turns_positions_and_states() {
        let turn = Rotation::Clockwise90;
        assert_eq!(turn.apply([1, 2, 0], [0, 0, 0]), [0, 2, 1]);
        assert_eq!(turn.apply([3, 0, 5], [3, 0, 5]), [3, 0, 5]);
        assert_eq!(
            state(&[("facing", "north"), ("axis", "x"), ("east", "true")]).rotated(turn),
            "test:block[axis=z,facing=east,south=true]"
        );
        assert_eq!(state(&[]).rotated(turn), "test:block");
    }
}
