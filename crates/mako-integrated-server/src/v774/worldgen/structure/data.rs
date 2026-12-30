use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Cursor, Read, Seek};
use std::path::Path;

use serde_json::Value;

use super::super::data::full_id;
use super::template::Template;

const PREFIX: &str = "data/minecraft/";
const MAX_TAG_DEPTH: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reduction {
    Default,
    LegacyType1,
    LegacyType2,
    LegacyType3,
}

#[derive(Debug, Clone)]
pub enum Placement {
    RandomSpread {
        spacing: i32,
        separation: i32,
        triangular: bool,
        salt: i32,
        frequency: f32,
        reduction: Reduction,
        exclusion: Option<(String, i32)>,
    },
    ConcentricRings {
        distance: i32,
        count: usize,
        spread: usize,
        preferred: Vec<String>,
    },
}

#[derive(Debug, Clone)]
pub struct StructureSet {
    pub id: String,
    pub placement: Placement,
    pub structures: Vec<(String, u32)>,
}

#[derive(Debug, Clone)]
pub struct Structure {
    pub kind: String,
    pub biomes: HashSet<String>,
    pub json: Value,
}

#[derive(Debug, Default, Clone)]
pub struct StructureData {
    pub sets: Vec<StructureSet>,
    pub structures: HashMap<String, Structure>,
    pub biome_tags: HashMap<String, HashSet<String>>,
    pools: HashMap<String, Value>,
    templates: HashMap<String, Vec<u8>>,
}

#[derive(Default)]
struct Raw {
    sets: BTreeMap<String, Value>,
    structures: BTreeMap<String, Value>,
    tags: HashMap<String, Value>,
    pools: HashMap<String, Value>,
    templates: HashMap<String, Vec<u8>>,
}

fn entry_id(rest: &str, suffix: &str) -> Option<String> {
    Some(format!("minecraft:{}", rest.strip_suffix(suffix)?))
}

fn read_raw<R: Read + Seek>(reader: R, raw: &mut Raw) -> Result<(), String> {
    let mut zip = zip::ZipArchive::new(reader).map_err(|e| e.to_string())?;
    let mut nested = None;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().map_err(|e| e.to_string())?.into_owned();
        if name.starts_with("META-INF/versions/") && name.ends_with(".jar") {
            nested = Some(name);
            continue;
        }
        let Some(rest) = name.strip_prefix(PREFIX) else {
            continue;
        };
        if let Some(id) = rest
            .strip_prefix("structure/")
            .and_then(|r| entry_id(r, ".nbt"))
        {
            let mut bytes = Vec::new();
            entry
                .read_to_end(&mut bytes)
                .map_err(|e| format!("{name}: {e}"))?;
            raw.templates.insert(id, bytes);
            continue;
        }
        let kinds = [
            "worldgen/structure_set/",
            "worldgen/structure/",
            "tags/worldgen/biome/",
            "worldgen/template_pool/",
        ];
        let Some((kind, id)) = kinds
            .iter()
            .enumerate()
            .find_map(|(k, prefix)| Some((k, entry_id(rest.strip_prefix(prefix)?, ".json")?)))
        else {
            continue;
        };
        let mut text = String::new();
        entry
            .read_to_string(&mut text)
            .map_err(|e| format!("{name}: {e}"))?;
        let value: Value = serde_json::from_str(&text).map_err(|e| format!("{name}: {e}"))?;
        match kind {
            0 => raw.sets.insert(id, value),
            1 => raw.structures.insert(id, value),
            2 => raw.tags.insert(id, value),
            _ => raw.pools.insert(id, value),
        };
    }
    if raw.sets.is_empty() {
        let inner = nested.ok_or("no data/minecraft/worldgen/structure_set in the jar")?;
        let mut bytes = Vec::new();
        zip.by_name(&inner)
            .map_err(|e| e.to_string())?
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        return read_raw(Cursor::new(bytes), raw);
    }
    Ok(())
}

fn resolve_tag(
    tags: &HashMap<String, Value>,
    reference: &str,
    depth: usize,
    out: &mut HashSet<String>,
) -> Result<(), String> {
    let Some(tag) = reference.strip_prefix('#') else {
        out.insert(full_id(reference));
        return Ok(());
    };
    if depth > MAX_TAG_DEPTH {
        return Err(format!("biome tag {reference} nests too deep"));
    }
    let id = full_id(tag);
    let values = tags
        .get(&id)
        .and_then(|t| t.get("values"))
        .and_then(Value::as_array)
        .ok_or_else(|| format!("no biome tag {id}"))?;
    for value in values {
        let name = value
            .as_str()
            .or_else(|| value.get("id").and_then(Value::as_str))
            .ok_or_else(|| format!("bad entry in biome tag {id}"))?;
        resolve_tag(tags, name, depth + 1, out)?;
    }
    Ok(())
}

fn biome_list(tags: &HashMap<String, Value>, value: &Value) -> Result<HashSet<String>, String> {
    let mut out = HashSet::new();
    match value {
        Value::String(s) => resolve_tag(tags, s, 0, &mut out)?,
        Value::Array(list) => {
            for s in list.iter().filter_map(Value::as_str) {
                resolve_tag(tags, s, 0, &mut out)?;
            }
        }
        _ => return Err("bad biome list".into()),
    }
    Ok(out)
}

fn placement(tags: &HashMap<String, Value>, json: &Value) -> Result<Placement, String> {
    let int = |key: &str| {
        json.get(key)
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok())
            .ok_or_else(|| format!("placement without {key}"))
    };
    let kind = json
        .get("type")
        .and_then(Value::as_str)
        .map(full_id)
        .ok_or("placement without type")?;
    match kind.as_str() {
        "minecraft:random_spread" => {
            let spacing = int("spacing")?;
            let separation = int("separation")?;
            if separation < 0 || spacing <= separation || spacing > 4096 {
                return Err("bad spacing or separation".into());
            }
            let reduction = match json
                .get("frequency_reduction_method")
                .and_then(Value::as_str)
            {
                None | Some("default") => Reduction::Default,
                Some("legacy_type_1") => Reduction::LegacyType1,
                Some("legacy_type_2") => Reduction::LegacyType2,
                Some("legacy_type_3") => Reduction::LegacyType3,
                Some(other) => return Err(format!("unknown frequency reduction {other}")),
            };
            let exclusion = match json.get("exclusion_zone") {
                None => None,
                Some(zone) => {
                    let other = zone
                        .get("other_set")
                        .and_then(Value::as_str)
                        .ok_or("exclusion zone without other_set")?;
                    let chunks = zone
                        .get("chunk_count")
                        .and_then(Value::as_i64)
                        .filter(|c| (1..=16).contains(c))
                        .ok_or("bad exclusion chunk_count")?;
                    Some((full_id(other), chunks as i32))
                }
            };
            Ok(Placement::RandomSpread {
                spacing,
                separation,
                triangular: json.get("spread_type").and_then(Value::as_str) == Some("triangular"),
                salt: int("salt")?,
                frequency: json.get("frequency").and_then(Value::as_f64).unwrap_or(1.0) as f32,
                reduction,
                exclusion,
            })
        }
        "minecraft:concentric_rings" => {
            let count = int("count")?;
            let spread = int("spread")?;
            if !(0..=4096).contains(&count) || !(1..=1024).contains(&spread) {
                return Err("bad ring count or spread".into());
            }
            Ok(Placement::ConcentricRings {
                distance: int("distance")?,
                count: count as usize,
                spread: spread as usize,
                preferred: {
                    let mut list: Vec<String> = match json.get("preferred_biomes") {
                        Some(v) => biome_list(tags, v)?.into_iter().collect(),
                        None => Vec::new(),
                    };
                    list.sort();
                    list
                },
            })
        }
        other => Err(format!("unknown placement {other}")),
    }
}

impl StructureData {
    pub fn from_jar(path: &Path) -> Result<Self, String> {
        let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut raw = Raw::default();
        read_raw(file, &mut raw)?;
        Self::build(raw)
    }

    fn build(raw: Raw) -> Result<Self, String> {
        let mut data = Self {
            pools: raw.pools,
            templates: raw.templates,
            ..Self::default()
        };
        for (id, json) in &raw.sets {
            let structures = json
                .get("structures")
                .and_then(Value::as_array)
                .ok_or_else(|| format!("{id}: no structures"))?
                .iter()
                .map(|s| {
                    let name = s.get("structure").and_then(Value::as_str)?;
                    let weight = s.get("weight").and_then(Value::as_u64)?;
                    Some((full_id(name), u32::try_from(weight).ok()?.min(1 << 20)))
                })
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| format!("{id}: bad structure entry"))?;
            let placement = json
                .get("placement")
                .ok_or_else(|| format!("{id}: no placement"))
                .and_then(|p| placement(&raw.tags, p).map_err(|e| format!("{id}: {e}")))?;
            data.sets.push(StructureSet {
                id: id.clone(),
                placement,
                structures,
            });
        }
        for (id, json) in raw.structures {
            let kind = json
                .get("type")
                .and_then(Value::as_str)
                .map(full_id)
                .ok_or_else(|| format!("{id}: no type"))?;
            let biomes = json
                .get("biomes")
                .ok_or_else(|| format!("{id}: no biomes"))
                .and_then(|b| biome_list(&raw.tags, b))?;
            data.structures.insert(id, Structure { kind, biomes, json });
        }
        for id in raw.tags.keys() {
            let mut out = HashSet::new();
            if resolve_tag(&raw.tags, &format!("#{id}"), 0, &mut out).is_ok() {
                data.biome_tags.insert(id.clone(), out);
            }
        }
        Ok(data)
    }

    pub fn set(&self, id: &str) -> Option<&StructureSet> {
        self.sets.iter().find(|s| s.id == id)
    }

    pub fn pool(&self, id: &str) -> Option<&Value> {
        self.pools.get(&full_id(id))
    }

    pub fn template(&self, id: &str) -> Result<Template, String> {
        let id = full_id(id);
        let bytes = self
            .templates
            .get(&id)
            .ok_or_else(|| format!("no template {id}"))?;
        Template::from_gzip(bytes).map_err(|e| format!("{id}: {e}"))
    }
}
