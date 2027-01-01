//! A burning player in powder snow.

use super::*;

#[test]
fn powder_snow_puts_a_player_out_and_melts() {
    let scenes = scenes(include_str!(
        "../../../../../mako-difftest/traces/1.21.11-hazards/snow.json"
    ));
    all_like_the_real_server(&scenes);
    nothing_else(&scenes, |scene| {
        let mut played = scene.play();
        let burns = |ticks: &mut dyn Iterator<Item = i32>| ticks.map(|fire| fire > 0).collect();
        let want: Vec<bool> = burns(&mut scene.ticks.iter().map(|tick| tick.state.2));
        let got: Vec<bool> = burns(&mut played.ticks.iter().map(|tick| tick.state.2));
        let apart = want
            .iter()
            .zip(&got)
            .filter(|(want, got)| want != got)
            .count();
        if apart > 2 * JITTER {
            return Some(format!(
                "{apart} ticks burning or not, unlike the real server"
            ));
        }
        let snow = scene.ticks.iter().flat_map(|tick| &tick.set);
        let snow = snow.filter(|block| block.3 == "minecraft:powder_snow");
        let melts = got.contains(&true);
        let world = &mut played.server.state.world;
        let mut left = snow.filter(|&&(x, y, z, _)| world.block(x, y, z) != Some(0));
        (left.next().is_some() == melts).then(|| "the snow is still there".to_string())
    });
}
