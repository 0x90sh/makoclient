use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use serde_json::{Map, Value, json};

#[derive(Debug, thiserror::Error)]
pub enum WaypointError {
    #[error("cannot read the waypoints: {0}")]
    Io(#[from] std::io::Error),
    #[error("the waypoints file is larger than {MAX_WAYPOINT_BYTES} bytes")]
    TooLarge,
    #[error("the waypoints file is not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the waypoints file is not a JSON object")]
    NotObject,
}

pub const MAX_WAYPOINT_BYTES: u64 = 1024 * 1024;
pub const MAX_PER_WORLD: usize = 64;
pub const MAX_WORLDS: usize = 512;
pub const MAX_WAYPOINT_NAME: usize = 32;
const MAX_KEY_CHARS: usize = 160;
const COORD_LIMIT: i32 = 30_000_000;
pub const WAYPOINT_COLORS: [u32; 8] = [
    0x55ffff, 0xff5555, 0x55ff55, 0xffff55, 0xff55ff, 0x5555ff, 0xffaa00, 0xffffff,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waypoint {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub color: u32,
    pub visible: bool,
}

impl Waypoint {
    pub fn new(name: &str, (x, y, z): (i32, i32, i32), color: u32) -> Self {
        Self {
            name: clean_name(name),
            x: x.clamp(-COORD_LIMIT, COORD_LIMIT),
            y: y.clamp(-COORD_LIMIT, COORD_LIMIT),
            z: z.clamp(-COORD_LIMIT, COORD_LIMIT),
            color: color & 0xffffff,
            visible: true,
        }
    }

    pub fn center(&self) -> (f64, f64, f64) {
        (
            f64::from(self.x) + 0.5,
            f64::from(self.y) + 0.5,
            f64::from(self.z) + 0.5,
        )
    }

    pub fn distance(&self, (x, y, z): (f64, f64, f64)) -> f64 {
        let (cx, cy, cz) = self.center();
        ((cx - x).powi(2) + (cy - y).powi(2) + (cz - z).powi(2)).sqrt()
    }

    fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "x": self.x,
            "y": self.y,
            "z": self.z,
            "color": format!("#{:06x}", self.color),
            "visible": self.visible,
        })
    }

    fn from_json(value: &Value) -> Option<Self> {
        let entry = value.as_object()?;
        let coord = |key| {
            entry
                .get(key)
                .and_then(Value::as_i64)
                .and_then(|v| i32::try_from(v).ok())
                .filter(|v| (-COORD_LIMIT..=COORD_LIMIT).contains(v))
        };
        let color = entry
            .get("color")
            .and_then(Value::as_str)
            .and_then(|text| text.strip_prefix('#'))
            .filter(|hex| hex.len() == 6)
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .unwrap_or(WAYPOINT_COLORS[0]);
        let name = clean_name(entry.get("name").and_then(Value::as_str)?);
        if name.is_empty() {
            return None;
        }
        Some(Self {
            name,
            x: coord("x")?,
            y: coord("y")?,
            z: coord("z")?,
            color,
            visible: entry
                .get("visible")
                .and_then(Value::as_bool)
                .unwrap_or(true),
        })
    }
}

pub fn clean_name(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() && *c != '\u{a7}')
        .take(MAX_WAYPOINT_NAME)
        .collect::<String>()
        .trim()
        .to_string()
}

fn clean_key(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(MAX_KEY_CHARS)
        .collect::<String>()
        .to_ascii_lowercase()
}

pub fn server_key(address: Option<&str>, singleplayer: Option<&str>) -> Option<String> {
    match (address, singleplayer) {
        (Some(address), _) if !address.trim().is_empty() => {
            Some(clean_key(&format!("server:{}", address.trim())))
        }
        (_, Some(world)) if !world.trim().is_empty() => {
            Some(clean_key(&format!("singleplayer:{}", world.trim())))
        }
        _ => None,
    }
}

pub fn world_key(dimension: i32) -> &'static str {
    match dimension {
        -1 => "nether",
        1 => "end",
        _ => "overworld",
    }
}

/// The key of a 1.21.11 world by its name, which is up to the server. The three vanilla worlds
/// keep the keys they have in 1.8.9.
pub fn dimension_key(name: &str) -> String {
    match name {
        "minecraft:overworld" => world_key(0).to_owned(),
        "minecraft:the_nether" => world_key(-1).to_owned(),
        "minecraft:the_end" => world_key(1).to_owned(),
        name => clean_key(name),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WaypointStore {
    worlds: BTreeMap<(String, String), Vec<Waypoint>>,
}

impl WaypointStore {
    pub fn list(&self, server: &str, world: &str) -> &[Waypoint] {
        self.list_in(&(server.to_string(), world.to_string()))
    }

    /// `list` for the server and world names of a caller that keeps them, without copying them.
    pub fn list_in(&self, scope: &(String, String)) -> &[Waypoint] {
        self.worlds.get(scope).map_or(&[], Vec::as_slice)
    }

    pub fn list_mut(&mut self, server: &str, world: &str) -> Option<&mut Vec<Waypoint>> {
        self.worlds
            .get_mut(&(server.to_string(), world.to_string()))
    }

    pub fn add(&mut self, server: &str, world: &str, waypoint: Waypoint) -> bool {
        if waypoint.name.is_empty() {
            return false;
        }
        let key = (server.to_string(), world.to_string());
        if !self.worlds.contains_key(&key) && self.worlds.len() >= MAX_WORLDS {
            return false;
        }
        let list = self.worlds.entry(key).or_default();
        if list.len() >= MAX_PER_WORLD {
            return false;
        }
        list.push(waypoint);
        true
    }

    pub fn remove(&mut self, server: &str, world: &str, index: usize) -> Option<Waypoint> {
        let key = (server.to_string(), world.to_string());
        let list = self.worlds.get_mut(&key)?;
        let removed = (index < list.len()).then(|| list.remove(index));
        if list.is_empty() {
            self.worlds.remove(&key);
        }
        removed
    }

    pub fn edit(
        &mut self,
        server: &str,
        world: &str,
        index: usize,
        name: &str,
        color: u32,
    ) -> bool {
        let name = clean_name(name);
        match self
            .list_mut(server, world)
            .and_then(|list| list.get_mut(index))
        {
            Some(waypoint) if !name.is_empty() => {
                waypoint.name = name;
                waypoint.color = color & 0xffffff;
                true
            }
            _ => false,
        }
    }

    pub fn move_server(&mut self, from: &str, to: &str) -> bool {
        if from == to || self.worlds.keys().any(|(server, _)| server == to) {
            return false;
        }
        let moved: Vec<_> = self
            .worlds
            .keys()
            .filter(|(server, _)| server == from)
            .cloned()
            .collect();
        for key in &moved {
            if let Some(list) = self.worlds.remove(key) {
                self.worlds.insert((to.to_string(), key.1.clone()), list);
            }
        }
        !moved.is_empty()
    }

    pub fn next_name(&self, server: &str, world: &str) -> String {
        let list = self.list(server, world);
        (1..)
            .map(|n| format!("Waypoint {n}"))
            .find(|name| list.iter().all(|w| w.name != *name))
            .unwrap_or_default()
    }

    pub fn next_color(&self, server: &str, world: &str) -> u32 {
        WAYPOINT_COLORS[self.list(server, world).len() % WAYPOINT_COLORS.len()]
    }

    pub fn from_json(text: &str) -> Result<Self, WaypointError> {
        let root: Value = serde_json::from_str(text)?;
        let root = root.as_object().ok_or(WaypointError::NotObject)?;
        let mut store = Self::default();
        let Some(servers) = root.get("servers").and_then(Value::as_object) else {
            return Ok(store);
        };
        for (server, worlds) in servers {
            let Some(worlds) = worlds.as_object() else {
                continue;
            };
            for (world, list) in worlds {
                for waypoint in list
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Waypoint::from_json)
                {
                    store.add(&clean_key(server), &clean_key(world), waypoint);
                }
            }
        }
        Ok(store)
    }

    pub fn to_json(&self) -> String {
        let mut servers = Map::new();
        for ((server, world), list) in &self.worlds {
            let worlds = servers
                .entry(server.clone())
                .or_insert_with(|| Value::Object(Map::new()));
            if let Value::Object(worlds) = worlds {
                worlds.insert(
                    world.clone(),
                    Value::Array(list.iter().map(Waypoint::to_json).collect()),
                );
            }
        }
        let root = json!({ "version": 1, "servers": servers });
        serde_json::to_string_pretty(&root).unwrap_or_default()
    }

    pub fn load(path: &Path) -> Result<Self, WaypointError> {
        let file = match std::fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(error.into()),
        };
        let mut text = String::new();
        file.take(MAX_WAYPOINT_BYTES + 1)
            .read_to_string(&mut text)?;
        if text.len() as u64 > MAX_WAYPOINT_BYTES {
            return Err(WaypointError::TooLarge);
        }
        Self::from_json(&text)
    }

    pub fn save(&self, path: &Path) -> Result<(), WaypointError> {
        let json = self.to_json();
        if json.len() as u64 > MAX_WAYPOINT_BYTES {
            return Err(WaypointError::TooLarge);
        }
        Ok(crate::config::write_atomically(path, json.as_bytes())?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVER: &str = "server:play.example.net:25565";

    fn point(name: &str, x: i32) -> Waypoint {
        Waypoint::new(name, (x, 64, -x), 0xff5555)
    }

    #[test]
    fn waypoints_are_kept_per_server_and_per_world() {
        let mut store = WaypointStore::default();
        assert!(store.add(SERVER, "overworld", point("Base", 10)));
        assert!(store.add(SERVER, "nether", point("Portal", 2)));
        assert!(store.add("singleplayer:my world", "overworld", point("Home", 0)));
        assert_eq!(store.list(SERVER, "overworld").len(), 1);
        assert_eq!(store.list(SERVER, "nether")[0].name, "Portal");
        assert_eq!(store.list("singleplayer:my world", "overworld")[0].x, 0);
        let nether = (SERVER.to_string(), "nether".to_string());
        assert_eq!(store.list_in(&nether), store.list(SERVER, "nether"));
        assert!(store.list(SERVER, "end").is_empty());
        assert!(store.list("server:other:25565", "overworld").is_empty());
    }

    #[test]
    fn keys_name_the_server_or_the_save_and_the_dimension() {
        assert_eq!(
            server_key(Some("Play.Example.NET:25565"), None).as_deref(),
            Some(SERVER)
        );
        assert_eq!(
            server_key(None, Some("My World")).as_deref(),
            Some("singleplayer:my world")
        );
        assert_eq!(server_key(Some(" "), None), None);
        assert_eq!(server_key(None, None), None);
        assert_eq!(world_key(0), "overworld");
        assert_eq!(world_key(-1), "nether");
        assert_eq!(world_key(1), "end");
        assert_eq!(world_key(7), "overworld");
    }

    #[test]
    fn keys_for_long_server_addresses_survive_a_reload() {
        let host = format!("{}.example.net", "a".repeat(108));
        assert_eq!(host.len(), 120);
        for address in [
            format!("{host}:25565"),
            format!("{}:25565", "b".repeat(128)),
            "c".repeat(400),
        ] {
            let key = server_key(Some(&address), None).unwrap();
            assert!(key.chars().count() <= MAX_KEY_CHARS);
            let mut store = WaypointStore::default();
            assert!(store.add(&key, "overworld", point("Base", 1)));
            let loaded = WaypointStore::from_json(&store.to_json()).unwrap();
            assert_eq!(loaded.list(&key, "overworld").len(), 1, "{key}");
        }
    }

    #[test]
    fn storage_round_trips_and_saves_atomically() {
        let mut store = WaypointStore::default();
        store.add(SERVER, "overworld", point("Base", 10));
        let mut hidden = point("Mine", -300);
        hidden.visible = false;
        store.add(SERVER, "overworld", hidden);
        store.add(SERVER, "end", point("Island", 1000));
        assert_eq!(WaypointStore::from_json(&store.to_json()).unwrap(), store);

        let dir = std::env::temp_dir().join(format!("mako-waypoints-{}", std::process::id()));
        let path = dir.join("waypoints.json");
        assert_eq!(
            WaypointStore::load(&path).unwrap(),
            WaypointStore::default()
        );
        store.save(&path).unwrap();
        assert_eq!(WaypointStore::load(&path).unwrap(), store);
        assert!(!path.with_extension("json.tmp").exists());
        std::fs::write(&path, vec![b' '; MAX_WAYPOINT_BYTES as usize + 10]).unwrap();
        assert!(matches!(
            WaypointStore::load(&path),
            Err(WaypointError::TooLarge)
        ));
        let _ = std::fs::remove_dir_all(dir);
    }

    fn oversized_store() -> WaypointStore {
        let mut store = WaypointStore::default();
        for server in 0..200 {
            for i in 0..MAX_PER_WORLD as i32 {
                let name = format!("Waypoint {i}");
                let waypoint = Waypoint::new(&name, (-29_999_999, 255, 29_999_999 - i), 0);
                store.add(
                    &format!("server:{server}.example.net:25565"),
                    "overworld",
                    waypoint,
                );
            }
        }
        store
    }

    #[test]
    fn a_save_over_the_load_limit_keeps_the_last_good_file() {
        let dir = std::env::temp_dir().join(format!("mako-waypoints-big-{}", std::process::id()));
        let path = dir.join("waypoints.json");
        let mut store = WaypointStore::default();
        store.add(SERVER, "overworld", point("Base", 10));
        store.save(&path).unwrap();
        let good = std::fs::read(&path).unwrap();

        let big = oversized_store();
        assert!(big.save(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), good);
        assert_eq!(WaypointStore::load(&path).unwrap(), store);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn moving_a_server_keeps_every_world_and_never_merges() {
        let mut store = WaypointStore::default();
        store.add("singleplayer:base", "overworld", point("Home", 1));
        store.add("singleplayer:base", "nether", point("Fort", 2));
        store.add("singleplayer:other", "overworld", point("Farm", 3));
        assert!(store.move_server("singleplayer:base", "singleplayer:abc"));
        assert_eq!(store.list("singleplayer:base", "overworld"), []);
        assert_eq!(store.list("singleplayer:abc", "overworld")[0].name, "Home");
        assert_eq!(store.list("singleplayer:abc", "nether")[0].name, "Fort");
        assert!(!store.move_server("singleplayer:other", "singleplayer:abc"));
        assert_eq!(
            store.list("singleplayer:other", "overworld")[0].name,
            "Farm"
        );
        assert!(!store.move_server("singleplayer:missing", "singleplayer:new"));
    }

    #[test]
    fn bad_entries_are_dropped_and_names_are_cleaned() {
        let text = r##"{"servers":{"server:a:1":{"overworld":[
            {"name":"ok\u00a7c\n","x":1,"y":2,"z":3,"color":"#00ff00"},
            {"name":"","x":1,"y":2,"z":3},
            {"name":"far","x":99999999999,"y":2,"z":3},
            {"name":"no z","x":1,"y":2},
            {"name":"bad colour","x":1,"y":2,"z":3,"color":"green"},
            7
        ]}, "server:b:1": 3}}"##;
        let store = WaypointStore::from_json(text).unwrap();
        let list = store.list("server:a:1", "overworld");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "okc");
        assert_eq!(list[0].color, 0x00ff00);
        assert!(list[0].visible);
        assert_eq!(list[1].color, WAYPOINT_COLORS[0]);
        assert!(WaypointStore::from_json("[]").is_err());
        assert!(WaypointStore::from_json("{").is_err());
        assert_eq!(
            WaypointStore::from_json("{}").unwrap(),
            WaypointStore::default()
        );
    }

    #[test]
    fn limits_hold_for_names_counts_and_coordinates() {
        let long = "x".repeat(100);
        assert_eq!(
            Waypoint::new(&long, (0, 0, 0), 0).name.len(),
            MAX_WAYPOINT_NAME
        );
        assert_eq!(
            Waypoint::new("a", (i32::MAX, 0, i32::MIN), 0xff123456).x,
            COORD_LIMIT
        );
        assert_eq!(Waypoint::new("a", (0, 0, 0), 0xff123456).color, 0x123456);
        let mut store = WaypointStore::default();
        for i in 0..MAX_PER_WORLD as i32 {
            assert!(store.add(SERVER, "overworld", point("p", i)));
        }
        assert!(!store.add(SERVER, "overworld", point("p", 0)));
        assert!(!store.add(SERVER, "nether", Waypoint::new(" ", (0, 0, 0), 0)));
    }

    #[test]
    fn rename_remove_and_defaults() {
        let mut store = WaypointStore::default();
        assert_eq!(store.next_name(SERVER, "overworld"), "Waypoint 1");
        assert_eq!(store.next_color(SERVER, "overworld"), WAYPOINT_COLORS[0]);
        store.add(SERVER, "overworld", point("Waypoint 1", 0));
        store.add(SERVER, "overworld", point("Waypoint 3", 0));
        assert_eq!(store.next_name(SERVER, "overworld"), "Waypoint 2");
        assert_eq!(store.next_color(SERVER, "overworld"), WAYPOINT_COLORS[2]);
        assert!(store.edit(SERVER, "overworld", 1, " Shop ", 0xff00ff00));
        assert_eq!(store.list(SERVER, "overworld")[1].name, "Shop");
        assert_eq!(store.list(SERVER, "overworld")[1].color, 0x00ff00);
        assert!(!store.edit(SERVER, "overworld", 1, "  ", 0));
        assert_eq!(store.list(SERVER, "overworld")[1].color, 0x00ff00);
        assert!(!store.edit(SERVER, "overworld", 5, "x", 0));
        assert_eq!(
            store.remove(SERVER, "overworld", 0).map(|w| w.name),
            Some("Waypoint 1".into())
        );
        assert!(store.remove(SERVER, "overworld", 3).is_none());
        store.remove(SERVER, "overworld", 0);
        assert_eq!(store, WaypointStore::default());
    }

    #[test]
    fn distance_is_measured_to_the_block_centre() {
        let waypoint = Waypoint::new("a", (10, 64, 0), 0);
        assert!((waypoint.distance((10.5, 64.5, 0.5))).abs() < 1e-9);
        assert!((waypoint.distance((13.5, 68.5, 0.5)) - 5.0).abs() < 1e-9);
    }
}
