#![allow(clippy::unwrap_used)]

use mako_integrated_server::v774::{read_player, write_player};

const NEW_FILE: &str = r#"{"format":1,"dead":false,"spectator":false,"mode":0,"vitals":{"health":20.0,"food":20,"saturation":5.0,"exhaustion":0.0,"food_timer":0,"fall_distance":0.0,"air":300,"fire":-20},"position":{"x":0.5,"y":-60.0,"z":0.5,"yaw":0.0,"pitch":0.0},"selected":0,"inventory":[{"slot":0,"item":"minecraft:glass_bottle","count":1,"patch":{"version":1}}],"experience":0,"score":0,"bed":null,"recipes":["minecraft:crafting_table"],"effects":[{"id":"minecraft:speed","amplifier":3,"duration":892,"ambient":false,"show_particles":true,"show_icon":true,"hidden":{"id":"minecraft:speed","amplifier":0,"duration":9592,"ambient":false,"show_particles":true,"show_icon":true}},{"id":"minecraft:regeneration","amplifier":1,"duration":3992,"ambient":false,"show_particles":true,"show_icon":true},{"id":"minecraft:absorption","amplifier":3,"duration":4992,"ambient":false,"show_particles":true,"show_icon":true},{"id":"minecraft:glowing","amplifier":0,"duration":-1,"ambient":false,"show_particles":true,"show_icon":true}],"absorption":16.0,"health_over":8.0}"#;

#[test]
fn old_reader_opens_a_file_with_effects() {
    let dir = tempfile::tempdir().unwrap();
    let players = dir.path().join("players");
    std::fs::create_dir_all(&players).unwrap();
    let file = players.join(format!("{:032x}.json", 42));
    std::fs::write(&file, NEW_FILE).unwrap();
    let data = read_player(dir.path(), 42).unwrap().unwrap();
    assert_eq!(data.inventory[0].stack.item, "minecraft:glass_bottle");
    assert_eq!(data.vitals.unwrap().health, 20.0);
    assert_eq!(data.recipes.as_ref().unwrap().len(), 1);
    write_player(dir.path(), 42, &data).unwrap();
    let again = std::fs::read_to_string(&file).unwrap();
    assert!(!again.contains("effects") && !again.contains("health_over"));
    assert_eq!(read_player(dir.path(), 42).unwrap().unwrap(), data);
}
