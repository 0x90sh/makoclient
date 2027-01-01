//! Trial only: who leaves while dead.

use mako_integrated_server::GameMode;
use mako_protocol::v774::play::clientbound as play_cb;
use mako_protocol::v774::play::serverbound as play_sb;
use mako_protocol::v774::slot::clientbound::ContainerSetContent;

use crate::harness::*;

#[test]
fn x6_leaving_while_dead() {
    let mut found = Vec::new();
    for forgets in [false, true] {
        let world = World::new(GameMode::Survival);
        let server = world.open();
        let client = Client::join(&server, NAME, UUID);
        client.run("gamerule keep_inventory true");
        client.run("give @s stone 64");
        client.run("xp set @s 12 levels");
        client.run("kill @s");
        drop(client);
        server.shutdown().unwrap();
        if forgets {
            // As 0.2.0 leaves the file.
            let mut meta = world.read_meta();
            meta.as_object_mut().unwrap().remove("rules");
            std::fs::write(world.meta(), serde_json::to_vec(&meta).unwrap()).unwrap();
        }
        let server = world.open();
        let client = Client::join_as_is(&server, NAME, UUID);
        client.send(&play_sb::ClientCommand { action: 0 });
        let came = client.answers();
        let level = all::<play_cb::SetExperience>(&came)
            .last()
            .map(|xp| xp.level);
        let contents = all::<ContainerSetContent>(&came);
        let held = contents
            .last()
            .map(|all| all.items.iter().map(|slot| slot.count).sum::<i32>());
        found.push((forgets, held, level));
        server.shutdown().unwrap();
    }
    panic!("RESULT (forgets, held, level) {found:?}");
}
