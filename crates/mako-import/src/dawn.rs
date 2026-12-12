use std::cmp::Reverse;
use std::path::Path;

use serde_json::{Map, Value};

use crate::hud::Screen;
use crate::mods::{Column, RawMod, map_mods};
use crate::options::{self, KeyMode};
use crate::reader::{Scan, read_text, valid_name};
use crate::report::{ImportReport, Install, Reason, Unmapped, enable_all, note};
use crate::servers;

const DEFAULT_PROFILE: &str = "default";
const LEGACY_VERSION: &str = "1.8.9";
const OPTION_FILES: &[&str] = &["feather/mc_options_v2.txt", "options.txt"];

pub(crate) fn import(install: &Install, report: &mut ImportReport) {
    let mut scan = Scan::default();
    let game = install.game_dir.as_path();
    let config = game.join("feather").join("configuration");
    let name = current_profile(&config);
    let label = format!("feather/configuration/profiles/{name}.json");
    let file = config.join("profiles").join(format!("{name}.json"));
    if let Some(Value::Object(mods)) = scan.json(&file, &label) {
        let raws = raw_mods(&mods, &mut scan.unmapped);
        let (changes, unmapped) = map_mods(&raws, Column::Dawn, Screen::default());
        report.mod_changes = changes;
        scan.unmapped.extend(unmapped);
    }

    let keys_allowed = install.minecraft_version.as_deref() == Some(LEGACY_VERSION);
    let mut files: Vec<&str> = OPTION_FILES
        .iter()
        .copied()
        .filter(|name| game.join(name).is_file())
        .collect();
    files.sort_by_key(|name| {
        Reverse(
            std::fs::metadata(game.join(name))
                .and_then(|meta| meta.modified())
                .ok(),
        )
    });
    let text = files
        .first()
        .and_then(|name| scan.text(&game.join(name), name));
    if let Some(text) = text {
        let pairs = options::parse_pairs(&text);
        let mode = if keys_allowed {
            options::key_mode(&pairs)
        } else {
            KeyMode::Skip
        };
        let mapped = options::map_options(&pairs, mode);
        report.option_lines = mapped.lines;
        report.sounds = mapped.sounds;
        enable_all(&mut report.mod_changes, &mapped.enable);
        scan.unmapped.extend(mapped.unmapped);
    }
    report.servers = servers::read_first(&mut scan, &[(game, "servers.dat")]);
    report.unmapped.extend(scan.unmapped);
}

fn current_profile(config: &Path) -> String {
    read_text(&config.join("current.profile"))
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|name| valid_name(name))
        .unwrap_or_else(|| DEFAULT_PROFILE.to_string())
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(on) => Some(on.to_string()),
        _ => None,
    }
}

fn flag(value: Option<&Value>) -> Option<bool> {
    match text(value?)?.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn float(value: Option<&Value>) -> Option<f32> {
    text(value?)?
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|n| n.is_finite())
}

fn raw_mods(mods: &Map<String, Value>, unmapped: &mut Vec<Unmapped>) -> Vec<RawMod> {
    let mut raws = Vec::new();
    for (id, value) in mods {
        let Some(entry) = value.as_object() else {
            continue;
        };
        for (field, setting) in entry {
            let numeric = text(setting).is_some_and(|t| t.trim().parse::<i32>().is_ok());
            if field.starts_with("key") && numeric {
                unmapped.push(note(&format!("{id}.{field}"), Reason::KeyCodesUnknown));
            }
        }
        raws.push(RawMod {
            id: id.clone(),
            enabled: flag(entry.get("enabled")),
            anchor: entry.get("hudAnchor").and_then(text),
            x: float(entry.get("hudRelativeX")),
            y: float(entry.get("hudRelativeY")),
            scale: float(entry.get("hudScale")),
            options: Map::new(),
            children: Vec::new(),
        });
    }
    raws
}
