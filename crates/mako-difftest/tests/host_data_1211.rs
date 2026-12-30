//! What a guest hears of the game's own data before it joins: our host against the real 1.21.11
//! host (`traces/1.21.11-sound/join.json` and `fixtures/update-tags-1211.hex`). Our host reads it
//! from the player's jar and reports, so the test needs them too.

#![allow(clippy::unwrap_used)]

use std::io::Cursor;
use std::path::Path;

use mako_client_v774::v774_host;
use mako_integrated_server::v774::HostConfig;
use mako_protocol::packet::Packet;
use mako_protocol::v774::configuration::clientbound::{RegistryData, UpdateTags};
use mako_protocol::v774::configuration::{Registry, RegistryTags};
use mako_protocol::v774::{ConnectOptions, connect};
use serde_json::Value;

const BIOMES: &str = "minecraft:worldgen/biome";

fn bytes(hex: &str) -> Vec<u8> {
    hex.trim()
        .as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn read(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
}

fn recorded() -> (Vec<Registry>, Vec<RegistryTags>) {
    let trace: Value = serde_json::from_str(&read("traces/1.21.11-sound/join.json")).unwrap();
    let packets = trace["traffic"].as_array().unwrap().iter();
    let registries = packets
        .filter(|packet| packet["name"] == "minecraft:registry_data")
        .map(|packet| bytes(packet["wire"].as_str().unwrap()))
        .map(|wire| {
            RegistryData::decode_body(&mut Cursor::new(wire))
                .unwrap()
                .registry
        })
        .collect();
    let tags = bytes(&read("fixtures/update-tags-1211.hex"));
    let tags = UpdateTags::decode_body(&mut Cursor::new(tags)).unwrap();
    (registries, tags.registries)
}

/// Our worlds count the biomes in an order of their own, so they are compared by name.
fn by_name(registries: &mut [Registry], tags: &[RegistryTags]) -> Vec<(String, Vec<String>)> {
    let biomes = registries.iter_mut().find(|r| r.id == BIOMES).unwrap();
    let name = |id: &i32| biomes.entries[*id as usize].id.clone();
    let biome_tags = tags.iter().find(|tags| tags.registry == BIOMES).unwrap();
    let named = biome_tags
        .tags
        .iter()
        .map(|tag| (tag.name.clone(), tag.entries.iter().map(name).collect()))
        .collect();
    biomes.entries.sort_by(|a, b| a.id.cmp(&b.id));
    named
}

#[test]
#[ignore = "requires the 1.21.11 jar and its reports in MAKO_MINECRAFT_DIR"]
fn our_host_tells_a_guest_what_the_real_host_tells() {
    let (mut real, real_tags) = recorded();
    assert_eq!((real.len(), real_tags.len()), (23, 14));

    let host = v774_host::start(HostConfig::localhost(0)).unwrap();
    let port = host.address().port();
    let options = ConnectOptions::default();
    let mut ours = connect("127.0.0.1", port, "Guest", 7, None, &options).unwrap();

    let sorted = |tags: &[RegistryTags]| -> Vec<RegistryTags> {
        let mut tags = tags.to_vec();
        tags.iter_mut()
            .for_each(|of| of.tags.sort_by(|a, b| a.name.cmp(&b.name)));
        tags
    };
    let (our_tags, real_tags) = (sorted(&ours.tags), sorted(&real_tags));
    assert_eq!(
        by_name(&mut ours.registries, &our_tags),
        by_name(&mut real, &real_tags)
    );
    for (ours, real) in ours.registries.iter().zip(&real) {
        assert_eq!(ours, real);
    }
    assert_eq!(ours.registries.len(), real.len());
    for (ours, real) in our_tags.iter().zip(&real_tags) {
        assert_eq!(ours.registry, real.registry);
        assert!(ours.registry == BIOMES || ours == real, "{}", ours.registry);
    }
    assert_eq!(our_tags.len(), real_tags.len());
}
