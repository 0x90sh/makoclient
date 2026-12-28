//! Test only: what a crowd with items costs a frame on the CPU.
use std::time::Instant;

use mako_assets::{HELD_ATLAS, HeldModel, HeldQuad, HeldTexture, ItemDisplay};
use mako_protocol::v774::configuration::{Registry, RegistryEntry};
use mako_protocol::v774::entities::{LpVec3, clientbound::SpawnEntity};
use mako_protocol::v774::slot::Slot;

use super::*;

const MOBS: [&str; 6] = ["zombie", "skeleton", "villager", "fox", "witch", "piglin"];

/// An icon cut out with its edges, 34 faces.
fn icon() -> HeldSprite {
    let face = |z: f32, normal: f32| HeldQuad {
        corners: [[0.0, 1.0, z], [1.0, 1.0, z], [1.0, 0.0, z], [0.0, 0.0, z]],
        uv: [[1.0, 1.0], [17.0, 1.0], [17.0, 17.0], [1.0, 17.0]],
        normal: [0.0, 0.0, normal],
        tint: 255,
    };
    let mut quads = vec![face(0.53, 1.0), face(0.47, -1.0)];
    for i in 0..32 {
        let at = (i % 16) as f32 / 16.0;
        let normal = [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0]][i % 4];
        quads.push(HeldQuad {
            corners: [[at, 1.0, 0.47], [at, 1.0, 0.53], [at, 0.0, 0.53], [at, 0.0, 0.47]],
            uv: [[1.0, 1.0], [2.0, 1.0], [2.0, 17.0], [1.0, 17.0]],
            normal,
            tint: 255,
        });
    }
    let display = ItemDisplay::default();
    HeldSprite {
        textures: vec![HeldTexture { name: "item/x".into(), at: [1.0; 2], span: 16.0 }].into(),
        model: HeldModel {
            quads,
            block: false,
            frame_turned: false,
            third_person: display,
            first_person: display,
            head: display,
        },
        special: None,
        first_person_left: None,
        contexts: Box::default(),
        stack_colour: 0xff_ffff,
        atlas: Image {
            width: HELD_ATLAS,
            height: HELD_ATLAS,
            rgba: vec![255; (HELD_ATLAS * HELD_ATLAS * 4) as usize],
        },
    }
}

fn registry(id: &str, names: Vec<String>) -> Registry {
    let entry = |name: String| RegistryEntry { id: format!("minecraft:{name}"), data: None };
    Registry { id: format!("minecraft:{id}"), entries: names.into_iter().map(entry).collect() }
}

#[test]
#[ignore = "a measurement"]
fn crowd() {
    let mut kinds: Vec<String> = MOBS.iter().map(|m| m.to_string()).collect();
    kinds.extend(["item_frame".into(), "item".into()]);
    let items = std::iter::once("air".to_string()).chain((0..200).map(|n| format!("thing_{n}")));
    let registries = [registry("entity_type", kinds), registry("item", items.collect())];
    for (what, kinds) in [("mobs", 10), ("frames", 10), ("ground", 10), ("frames", 200)] {
        let mut world = World::new(mako_world_v774::Dimension::OVERWORLD);
        world.registries =
            mako_world_v774::RegistryLookups::from_registries(&registries, &[]).unwrap();
        for n in 0..200 {
            let (row, column) = (n / 20, n % 20);
            let kind = match what {
                "mobs" => n % MOBS.len() as i32,
                "frames" => 6,
                _ => 7,
            };
            world.entities.spawn(&SpawnEntity {
                entity_id: n + 1,
                uuid: n as u128 + 1,
                kind,
                position: [
                    8.5 + f64::from(row),
                    if what == "frames" { 60.5 + f64::from(row) } else { 63.0 },
                    f64::from(column) - 9.5,
                ],
                velocity: LpVec3([0.0; 3]),
                pitch: 0,
                yaw: 0,
                head_yaw: 0,
                data: 0,
            });
            let stack = Slot { count: 1, item_id: 1 + n % kinds, ..Slot::default() };
            let entity = world.entities.get_mut(n + 1).unwrap();
            match what {
                "mobs" => drop(entity.equipment.insert(dropped::MAIN_HAND, stack)),
                "frames" => {
                    entity.metadata.insert(9, EntityDataValue::ItemStack(Box::new(stack)));
                }
                _ => {
                    entity.metadata.insert(8, EntityDataValue::ItemStack(Box::new(stack)));
                }
            }
        }
        let mut client = EntitiesV774Client::default();
        let mut mesh = EntityMeshV774::default();
        let camera = Camera::new(Vec3::new(0.0, 65.0, 0.0), -std::f32::consts::FRAC_PI_2, 0.0);
        let scene = EntityScene {
            world: &world,
            camera: &camera,
            aspect: 16.0 / 9.0,
            dt: 0.01,
            local_id: 100_000,
            viewer: Viewer::default(),
            render_distance: 8,
            water: None,
        };
        let mut times = [Vec::new(), Vec::new()];
        for frame in 0..1300 {
            let start = Instant::now();
            client.prepare_items(&world, [0.0, 64.0, 0.0], 144.0, &mut |_| made(icon()));
            client.drain_item_uploads().for_each(drop);
            let middle = Instant::now();
            client.fill(&scene, &mut mesh);
            if frame >= 300 {
                times[0].push((middle - start).as_secs_f64() * 1e6);
                times[1].push(middle.elapsed().as_secs_f64() * 1e6);
            }
        }
        let [prepare, fill] = times.map(|mut t| {
            t.sort_by(f64::total_cmp);
            t[t.len() / 2]
        });
        println!(
            "{what:7} {kinds:3} kinds: prepare {prepare:7.1} us  fill {fill:7.1} us  quads {}",
            mesh.quad_count()
        );
    }
}
