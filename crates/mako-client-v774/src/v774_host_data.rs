//! Reads what our own host tells its guests of the game's data: from the player's 1.21.11 jar and
//! the game's registries report.

use std::collections::HashMap;
use std::sync::Arc;

use mako_assets::MinecraftDir;
use mako_integrated_server::v774::{BUILT_IN, DATA_DIR, GameData};
use mako_world_v774::ReportNames;

use crate::v774_game::VERSION_ID;

pub fn read_game_data() -> Option<Arc<GameData>> {
    let data = MinecraftDir::locate().ok().and_then(|dir| read(&dir));
    if data.is_none() {
        log::warn!("the 1.21.11 jar or its reports are incomplete; the real game cannot join");
    }
    data.map(Arc::new)
}

fn read(dir: &MinecraftDir) -> Option<GameData> {
    let report = dir.registries_report_path(VERSION_ID)?;
    let built_in: Vec<Vec<String>> = ReportNames::from_file(&report, &BUILT_IN)
        .ok()?
        .iter()
        .map(|names| {
            let ids = 0..i32::try_from(names.len()).ok()?;
            ids.map(|id| names.name(id).map(str::to_owned)).collect()
        })
        .collect::<Option<_>>()?;
    let mut jar = dir.version(VERSION_ID).ok()?;
    let names = jar.names_with(DATA_DIR, ".json");
    let wanted: Vec<String> = names
        .iter()
        .filter(|name| GameData::wants(name))
        .cloned()
        .collect();
    let tags: HashMap<String, Vec<u8>> = wanted
        .iter()
        .cloned()
        .zip(jar.read_all(&wanted))
        .map(|(name, bytes)| Some((name, bytes.ok()?)))
        .collect::<Option<_>>()?;
    GameData::read(&names, &tags, &built_in)
}
