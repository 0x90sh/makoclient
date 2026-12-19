//! Recipe book and crafting against the real 1.21.11 client (scenario folder `1.21.11-crafting`).

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use mako_protocol::Packet;
use mako_protocol::v774::play::serverbound::PlaceRecipe;
use mako_protocol::v774::recipe_book::clientbound::{PlaceGhostRecipe, RecipeBookAdd};
use mako_protocol::v774::recipe_book::serverbound::{ChangeRecipeBookSettings, SeenRecipe};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

thread_local! { static ALL: std::cell::RefCell<HashMap<i32, (i32, Option<i32>, i32)>> = Default::default(); }
const SET: &str = "1.21.11-crafting";

fn dir(kind: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(kind).join(SET)
}

fn from_hex(text: &str) -> Result<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return Err("odd hex length".into());
    }
    (0..text.len())
        .step_by(2)
        .map(|i| Ok(u8::from_str_radix(&text[i..i + 2], 16)?))
        .collect()
}

fn with_id(id: i32, wire: &str) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut id = u32::try_from(id)?;
    while id >= 0x80 {
        bytes.push((id & 0x7f) as u8 | 0x80);
        id >>= 7;
    }
    bytes.push(id as u8);
    bytes.extend(from_hex(wire)?);
    Ok(bytes)
}

fn decode<P: Packet>(wire: &str) -> Result<P> {
    Ok(P::decode(&with_id(P::ID, wire)?)?)
}

fn trace(name: &str) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(
        dir("traces").join(format!("{name}.json")),
    )?)?)
}

#[test]
fn explore() -> Result {
    for name in ["b01_book_inventory"] {
        let t = trace(name)?;
        let mut shown: HashMap<i32, String> = HashMap::new();
        for tick in t["ticks"].as_array().unwrap() {
            let n = tick["tick"].as_i64().unwrap();
            let mut seen = Vec::new();
            for p in tick["packets"].as_array().into_iter().flatten() {
                let w = p["wire"].as_str();
                match p["type"].as_str().unwrap() {
                    "recv_recipe_book_add" => {
                        let add = decode::<RecipeBookAdd>(w.unwrap())?;
                        println!("tick {n}: add {} replace {}", add.entries.len(), add.replace);
                        let mut groups: HashMap<(i32, Option<i32>), usize> = HashMap::new();
                        for e in &add.entries {
                            *groups.entry((e.category, e.group)).or_default() += 1;
                            ALL.with(|a| a.borrow_mut().insert(e.display_id, (e.category, e.group, match e.display.result() { mako_protocol::v774::containers::SlotDisplay::ItemStack(s) => s.item_id, _ => 0 })));
                            shown.insert(e.display_id, format!("{:?} cat {} group {:?} flags {}", e.display.result(), e.category, e.group, e.flags));
                        }
                        let names: Vec<String> = serde_json::from_slice::<Value>(&fs::read(dir("traces").join("items.json"))?)?
                            .as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap().to_string()).collect();
                        // model: crafting categories 0..=3 only, by first appearance of (category, group-or-id)
                        let mut order: Vec<((i32, i32), Vec<i32>)> = Vec::new();
                        for e in add.entries.iter().filter(|e| (0..=3).contains(&e.category)) {
                            let key = (e.category, e.group.map_or(-1 - e.display_id, |g| g));
                            match order.iter_mut().find(|(k, _)| *k == key) {
                                Some((_, v)) => v.push(e.display_id),
                                None => order.push((key, vec![e.display_id])),
                            }
                        }
                        for id in [1120, 838, 284, 16, 190, 59, 69, 92, 128, 321, 582, 597] {
                            let Some(e) = add.entries.iter().find(|e| e.display_id == id) else { println!("  probe {id}: not in the first add"); continue };
                            let item = match e.display.result() { mako_protocol::v774::containers::SlotDisplay::ItemStack(s) => s.item_id, _ => -1 };
                            println!("  probe {id}: {} cat {} group {:?}", names.get(item as usize).map_or("?", |s| s.as_str()), e.category, e.group);
                        }
                        println!("  model collections {}", order.len());
                        for (key, ids) in order.iter().take(25) {
                            let first = &add.entries.iter().find(|e| e.display_id == ids[0]).unwrap();
                            let item = match first.display.result() { mako_protocol::v774::containers::SlotDisplay::ItemStack(s) => s.item_id, _ => -1 };
                            println!("   {:?} n={} first {} -> {}", key, ids.len(), ids[0], names.get(item as usize).map_or("?", |s| s.as_str()));
                        }
                        let many = groups.values().filter(|c| **c > 1).count();
                        println!("  collections {} with several recipes {many}", groups.len());
                        for e in add.entries.iter().take(30) {
                            println!("  id {} cat {} group {:?} flags {} {:?}", e.display_id, e.category, e.group, e.flags, e.display.result());
                        }
                    }
                    "recipe_seen" => seen.push(decode::<SeenRecipe>(w.unwrap())?.display_id),
                    "recipe_settings" => {
                        println!("tick {n}: settings {:?}", decode::<ChangeRecipeBookSettings>(w.unwrap())?)
                    }
                    "place_recipe" => {
                        let p = decode::<PlaceRecipe>(w.unwrap())?;
                        println!("tick {n}: place {:?} -> {:?}", p, shown.get(&p.recipe));
                    }
                    "recv_place_ghost_recipe" => {
                        let g = decode::<PlaceGhostRecipe>(w.unwrap())?;
                        println!("tick {n}: ghost {:?}", g.display.result());
                    }
                    _ => {}
                }
            }
            if !seen.is_empty() && n == 10 {
                let names: Vec<String> = serde_json::from_slice::<Value>(&fs::read(dir("traces").join("items.json"))?)?
                    .as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap().to_string()).collect();
                for id in &seen {
                    if let Some(e) = ALL.with(|a| a.borrow().get(id).cloned()) { println!("   seen {id}: {} cat {} group {:?}", names[e.2 as usize], e.0, e.1); }
                }
            }
            if !seen.is_empty() {
                println!("tick {n}: seen {} {:?}", seen.len(), &seen[..seen.len().min(12)]);
            }
        }
    }
    Ok(())
}
