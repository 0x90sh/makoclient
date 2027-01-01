use serde_json::Value;

use super::blocks::{BlockSet, Blocks, Fluid};
use super::level::{Level, Pos};
use super::number::{field, kind};

#[derive(Debug, Clone)]
pub enum Predicate {
    True,
    All(Vec<Predicate>),
    Any(Vec<Predicate>),
    Not(Box<Predicate>),
    Blocks(BlockSet, Shift),
    Fluids(Vec<String>, Shift),
    Solid(Shift),
    InsideWorld(Shift),
}

type Shift = (i32, i32, i32);

fn shift(value: &Value) -> Result<Shift, String> {
    let Some(offset) = value.get("offset") else {
        return Ok((0, 0, 0));
    };
    let part = |i: usize| {
        offset
            .get(i)
            .and_then(Value::as_i64)
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| (-16..=16).contains(n))
            .ok_or("offset needs three whole numbers from -16 to 16")
    };
    Ok((part(0)?, part(1)?, part(2)?))
}

fn fluid_ids(value: &Value) -> Result<Vec<String>, String> {
    let one = |v: &Value| -> Result<Vec<String>, String> {
        let text = v.as_str().ok_or("fluid is not text")?;
        let ids: &[Fluid] = match text.replace("minecraft:", "").as_str() {
            "#water" => &[Fluid::Water, Fluid::FlowingWater],
            "#lava" => &[Fluid::Lava, Fluid::FlowingLava],
            "water" => &[Fluid::Water],
            "flowing_water" => &[Fluid::FlowingWater],
            "lava" => &[Fluid::Lava],
            "flowing_lava" => &[Fluid::FlowingLava],
            "empty" => return Ok(vec!["minecraft:empty".into()]),
            other => return Err(format!("unknown fluid {other}")),
        };
        Ok(ids.iter().map(|f| f.id().to_owned()).collect())
    };
    match value {
        Value::Array(list) => {
            let mut out = Vec::new();
            for entry in list {
                out.extend(one(entry)?);
            }
            Ok(out)
        }
        other => one(other),
    }
}

impl Predicate {
    pub fn parse(value: &Value, blocks: &Blocks) -> Result<Self, String> {
        let list = || -> Result<Vec<Self>, String> {
            field(value, "predicates")?
                .as_array()
                .ok_or("predicates is not a list")?
                .iter()
                .map(|v| Self::parse(v, blocks))
                .collect()
        };
        Ok(match kind(value)? {
            "true" => Self::True,
            "all_of" => Self::All(list()?),
            "any_of" => Self::Any(list()?),
            "not" => Self::Not(Box::new(Self::parse(field(value, "predicate")?, blocks)?)),
            "matching_blocks" => {
                Self::Blocks(blocks.set_of(field(value, "blocks")?)?, shift(value)?)
            }
            "matching_block_tag" => {
                let tag = field(value, "tag")?.as_str().ok_or("tag is not text")?;
                Self::Blocks(blocks.tag(tag), shift(value)?)
            }
            "matching_fluids" => Self::Fluids(fluid_ids(field(value, "fluids")?)?, shift(value)?),
            "solid" => Self::Solid(shift(value)?),
            "inside_world_bounds" => Self::InsideWorld(shift(value)?),
            other => return Err(format!("unsupported block predicate {other}")),
        })
    }

    pub fn test(&self, level: &dyn Level, blocks: &Blocks, at: Pos) -> bool {
        let state = |s: &Shift| level.state(at.offset(s.0, s.1, s.2));
        match self {
            Self::True => true,
            Self::All(list) => list.iter().all(|p| p.test(level, blocks, at)),
            Self::Any(list) => list.iter().any(|p| p.test(level, blocks, at)),
            Self::Not(inner) => !inner.test(level, blocks, at),
            Self::Blocks(set, s) => set.contains(blocks, state(s)),
            Self::Fluids(ids, s) => {
                let id = blocks
                    .info(state(s))
                    .fluid
                    .map_or("minecraft:empty", Fluid::id);
                ids.iter().any(|f| f == id)
            }
            Self::Solid(s) => blocks.is_solid(state(s)),
            Self::InsideWorld(s) => level.contains_y(at.y + s.1),
        }
    }
}
