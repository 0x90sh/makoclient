//! The player list our client builds against the real 1.21.11 client
//! (`traces/1.21.11-tab-state`, scenarios in `scenarios/1.21.11-tab-state`).
//!
//! The real client records every packet it handled (wire bytes, with the tick) and, each tick, its
//! player list: the entries in the order the tab overlay shows them and every entry with game mode,
//! ping, listed flag, hat flag, list order, display name and the name the overlay draws. Our
//! `PlayerList` and `Scoreboard` take the same packets; once the list has been quiet for a tick the
//! order, the entries and the drawn names must agree.

use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::fs;
use std::path::Path;

use mako_client_v774::v774_chat::flatten;
use mako_client_v774::v774_server_hud::{tab_order, team_name};
use mako_protocol::Packet;
use mako_protocol::v774::entities::clientbound::{PlayerInfoRemove, PlayerInfoUpdate};
use mako_protocol::v774::hud::clientbound::SetPlayerTeam;
use mako_world_v774::{PlayerList, Scoreboard};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-tab-state";
/// The overlay shows at most this many entries.
const MAX_SHOWN: usize = 80;

fn read(file: &str) -> Result<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces")
        .join(SET)
        .join(file);
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

fn bytes(wire: &str) -> Result<Vec<u8>> {
    Ok((0..wire.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&wire[i..i + 2], 16))
        .collect::<std::result::Result<Vec<u8>, _>>()?)
}

fn mode_id(name: &str) -> i32 {
    match name {
        "SURVIVAL" => 0,
        "CREATIVE" => 1,
        "ADVENTURE" => 2,
        "SPECTATOR" => 3,
        _ => -1,
    }
}

/// What the overlay draws for a player: a server's display name stands alone, otherwise the
/// name takes its team's prefix, colour and suffix.
fn drawn(board: &Scoreboard, info: &mako_world_v774::PlayerInfo) -> String {
    let lang = HashMap::new();
    let spans = match &info.display_name {
        Some(display) => flatten(display, &lang),
        None => team_name(board, &info.name, &lang),
    };
    spans.iter().map(|s| s.text.as_str()).collect()
}

#[derive(Default)]
struct Report {
    problems: Vec<String>,
    ticks: usize,
    entries: usize,
}

fn replay(file: &str) -> Result<Report> {
    let trace = read(file)?;
    let mut players = PlayerList::new();
    let mut board = Scoreboard::default();
    let mut report = Report::default();
    let mut by_tick: HashMap<i64, Vec<(String, Vec<u8>)>> = HashMap::new();
    let mut quiet_after: HashSet<i64> = HashSet::new();
    for packet in trace["traffic"].as_array().ok_or("traffic")? {
        if packet["dir"].as_str() != Some("clientbound") {
            continue;
        }
        let (Some(name), Some(wire), Some(tick)) = (
            packet["name"].as_str(),
            packet["wire"].as_str(),
            packet["tick"].as_i64(),
        ) else {
            continue;
        };
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        if matches!(
            name,
            "player_info_update" | "player_info_remove" | "set_player_team"
        ) {
            by_tick
                .entry(tick)
                .or_default()
                .push((name.to_string(), bytes(wire)?));
            quiet_after.insert(tick);
        }
    }
    for tick in trace["ticks"].as_array().ok_or("ticks")? {
        let n = tick["tick"].as_i64().unwrap_or(-1);
        for (kind, body) in by_tick.remove(&n).into_iter().flatten() {
            let mut r = body.as_slice();
            match kind.as_str() {
                "player_info_update" => {
                    players.apply_update(&PlayerInfoUpdate::decode_body(&mut r)?)
                }
                "player_info_remove" => {
                    players.apply_remove(&PlayerInfoRemove::decode_body(&mut r)?);
                }
                _ => board.apply_team(&SetPlayerTeam::decode_body(&mut r)?),
            }
        }
        let Some(real) = tick["tab_state"].as_object() else {
            continue;
        };
        // The recorder stamps a packet when it arrives on the network thread; the client handles it
        // one or two ticks later, so compare only when nothing arrived around this tick.
        if (n - 2..=n + 1).any(|t| quiet_after.contains(&t)) {
            continue;
        }
        report.ticks += 1;
        let at = format!("{file} tick {n}");
        if let Some(order) = real["order"].as_array() {
            let ours: Vec<&str> = tab_order(&board, players.iter())
                .into_iter()
                .take(MAX_SHOWN)
                .map(|p| p.name.as_str())
                .collect();
            let theirs: Vec<&str> = order.iter().filter_map(|e| e["name"].as_str()).collect();
            if ours != theirs {
                report
                    .problems
                    .push(format!("{at}: order ours {ours:?} vs real {theirs:?}"));
            }
        }
        let all = real["all"].as_array().ok_or("all")?;
        if all.len() != players.len() {
            report.problems.push(format!(
                "{at}: {} entries ours vs {} real",
                players.len(),
                all.len()
            ));
        }
        for entry in all {
            let name = entry["name"].as_str().ok_or("name")?;
            let Some(info) = players.iter().find(|p| p.name == name) else {
                report.problems.push(format!("{at}: no entry for {name}"));
                continue;
            };
            report.entries += 1;
            let mut check = |what: &str, ours: String, theirs: String| {
                if ours != theirs {
                    report
                        .problems
                        .push(format!("{at} {name} {what}: ours {ours} vs real {theirs}"));
                }
            };
            check(
                "mode",
                info.game_mode.to_string(),
                mode_id(entry["mode"].as_str().unwrap_or("")).to_string(),
            );
            check(
                "latency",
                info.latency.to_string(),
                entry["latency"].to_string(),
            );
            check(
                "listed",
                info.listed.to_string(),
                entry["listed"].to_string(),
            );
            check("hat", info.show_hat.to_string(), entry["hat"].to_string());
            check(
                "list order",
                info.list_order.to_string(),
                entry["list_order"].to_string(),
            );
            check(
                "drawn name",
                drawn(&board, info),
                entry["shown_name"].as_str().unwrap_or("").to_string(),
            );
        }
    }
    Ok(report)
}

#[test]
fn player_list_matches_the_real_client() -> Result {
    let report = replay("player_list.json")?;
    assert!(report.ticks > 40, "only {} ticks compared", report.ticks);
    assert!(
        report.entries > 40,
        "only {} entries compared",
        report.entries
    );
    assert!(
        report.problems.is_empty(),
        "{} problems, first {:#?}",
        report.problems.len(),
        &report.problems[..report.problems.len().min(12)]
    );
    Ok(())
}

/// Which default skin the real client gives each id: the id's Java hash modulo 18, slim skins
/// first, then wide, in the order of the nine names.
#[test]
fn default_skins_follow_the_uuid_the_way_the_real_client_picks() -> Result {
    use mako_client_v774::v774_game::{default_skin_index, default_skin_path};
    let trace = read("default_skins.json")?;
    let mut seen: HashMap<String, String> = HashMap::new();
    for tick in trace["ticks"].as_array().ok_or("ticks")? {
        for entry in tick["tab_state"]["all"].as_array().into_iter().flatten() {
            if let (Some(uuid), Some(skin)) = (entry["uuid"].as_str(), entry["skin"].as_str()) {
                seen.insert(uuid.to_string(), skin.to_string());
            }
        }
    }
    assert!(seen.len() > 50, "only {} players recorded", seen.len());
    let mut picked = HashSet::new();
    for (uuid, skin) in &seen {
        let id = u128::from_str_radix(&uuid.replace('-', ""), 16)?;
        let index = default_skin_index(id);
        picked.insert(index);
        let path = default_skin_path(index);
        let wanted = path
            .strip_prefix("assets/minecraft/textures/")
            .and_then(|p| p.strip_suffix(".png"))
            .ok_or("path")?;
        assert!(
            skin.contains(&format!("id=minecraft:{wanted},")),
            "{uuid}: ours {wanted}, real {skin}"
        );
    }
    assert!(picked.len() >= 16, "only {} skins covered", picked.len());
    Ok(())
}
