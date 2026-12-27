use divan::Bencher;
use divan::black_box;
use glam::Vec3;
use mako_assets::{HeldModel, HeldQuad, TINT_NONE};
use mako_render::player_model::PlayerPose;
use mako_render::{
    ARMOUR_SLOTS, Armour, EntityMesh, HeldItem, MobCrowd, MobDraw, MobInstance, MobKind, MobLook,
    PlayerDraw, PlayerInstance,
};
use mako_world::{SKIN_PARTS_ALL, SkinModel};

fn main() {
    divan::main();
}

fn sheep(i: usize) -> MobInstance {
    let look = MobLook {
        color: (i % 16) as u8,
        ..MobLook::default()
    };
    let at = Vec3::new((i % 40) as f32, 64.0, (i / 40) as f32);
    let mut p = MobInstance::new(MobKind::Sheep, look, at);
    p.body_yaw = i as f32 * 37.0;
    p.head_yaw = p.body_yaw + 10.0;
    p.head_pitch = 5.0;
    p.limb_swing = i as f32 * 0.3;
    p.limb_amount = 0.5;
    p.age = i as f32;
    p
}

fn player(i: usize) -> PlayerInstance {
    PlayerInstance {
        position: Vec3::new((i % 20) as f32, 64.0, (i / 20) as f32),
        body_yaw: i as f32 * 37.0,
        pose: PlayerPose {
            limb_swing: i as f32 * 0.3,
            limb_amount: 0.5,
            ..PlayerPose::default()
        },
        model: SkinModel::Classic,
        textured: true,
        hurt: false,
        death: 0.0,
        skin: None,
        cape: None,
        layers: SKIN_PARTS_ALL,
        local: false,
        armour: [Some(Armour {
            material: 4,
            dye: None,
            enchanted: false,
        }); ARMOUR_SLOTS],
    }
}

/// As many quads as an extruded 16 pixel sword: front, back and its edge pixels.
fn sword() -> HeldModel {
    let quads = (0..66)
        .map(|i| {
            let x = (i % 16) as f32 / 16.0;
            let normals = [Vec3::Z, Vec3::NEG_Z, Vec3::X, Vec3::NEG_X, Vec3::Y];
            HeldQuad {
                corners: [[x, 1.0, 0.5], [1.0, 1.0, 0.5], [1.0, x, 0.5], [x, x, 0.5]],
                uv: [[0.0, 0.0], [16.0, 0.0], [16.0, 16.0], [0.0, 16.0]],
                normal: normals[i % normals.len()].to_array(),
                tint: TINT_NONE,
            }
        })
        .collect();
    HeldModel {
        quads,
        block: false,
        frame_turned: false,
        third_person: Default::default(),
        first_person: Default::default(),
        head: Default::default(),
    }
}

fn held(model: &HeldModel, enchanted: bool) -> HeldItem<'_> {
    HeldItem {
        model,
        enchanted,
        uv_shift: [0.0; 2],
        skull_skin: None,
        tints: [[1.0; 4]; 5],
    }
}

fn enchanted(mut player: PlayerInstance) -> PlayerInstance {
    for piece in player.armour.iter_mut().flatten() {
        piece.enchanted = true;
    }
    player
}

#[divan::bench(args = [16, 50, 200])]
fn armed_players_one_thread(bencher: Bencher, count: usize) {
    let model = sword();
    let sword = held(&model, false);
    let crowd: Vec<PlayerInstance> = (0..count).map(player).collect();
    let mut mesh = EntityMesh::with_box_instances();
    bencher.bench_local(|| {
        mesh.clear();
        for p in black_box(&crowd) {
            mesh.player_held(p, Some(&sword));
        }
        black_box(mesh.quad_count())
    });
}

#[divan::bench(args = [16, 50, 200])]
fn enchanted_players_one_thread(bencher: Bencher, count: usize) {
    let model = sword();
    let sword = held(&model, true);
    let crowd: Vec<PlayerInstance> = (0..count).map(|i| enchanted(player(i))).collect();
    let mut mesh = EntityMesh::with_box_instances();
    bencher.bench_local(|| {
        mesh.clear();
        for p in black_box(&crowd) {
            mesh.player_held(p, Some(&sword));
        }
        black_box(mesh.quad_count())
    });
}

/// As the game builds them: 24 or more players go to the mob threads.
#[divan::bench(args = [16, 50, 200])]
fn armed_players_as_in_game(bencher: Bencher, count: usize) {
    let model = sword();
    players_as_in_game(
        bencher,
        held(&model, false),
        (0..count).map(player).collect(),
    );
}

#[divan::bench(args = [16, 50, 200])]
fn enchanted_players_as_in_game(bencher: Bencher, count: usize) {
    let model = sword();
    let crowd = (0..count).map(|i| enchanted(player(i))).collect();
    players_as_in_game(bencher, held(&model, true), crowd);
}

fn players_as_in_game(bencher: Bencher, sword: HeldItem<'_>, players: Vec<PlayerInstance>) {
    let draws: Vec<PlayerDraw> = players
        .into_iter()
        .map(|p| PlayerDraw {
            held: Some(sword),
            ..PlayerDraw::new(p)
        })
        .collect();
    let mut mesh = EntityMesh::with_box_instances();
    let mut crowd = MobCrowd::default();
    bencher.bench_local(|| {
        mesh.clear();
        crowd.draw_players(&mut mesh, black_box(&draws));
        black_box(mesh.quad_count())
    });
}

#[divan::bench(args = [10, 100, 1000])]
fn sheep_one_thread(bencher: Bencher, count: usize) {
    let flock: Vec<MobInstance> = (0..count).map(sheep).collect();
    let mut mesh = EntityMesh::with_box_instances();
    bencher.bench_local(|| {
        mesh.clear();
        for p in black_box(&flock) {
            mesh.mob(p);
        }
        black_box(mesh.quad_count())
    });
}

/// As the game builds them: a crowd of 64 or more goes to the mob threads.
#[divan::bench(args = [10, 100, 1000])]
fn sheep_as_in_game(bencher: Bencher, count: usize) {
    let flock: Vec<MobDraw> = (0..count).map(|i| MobDraw::new(sheep(i))).collect();
    let mut mesh = EntityMesh::with_box_instances();
    let mut crowd = MobCrowd::default();
    bencher.bench_local(|| {
        mesh.clear();
        crowd.draw(&mut mesh, black_box(&flock));
        black_box(mesh.quad_count())
    });
}

#[divan::bench]
fn armoured_players_200(bencher: Bencher) {
    let crowd: Vec<PlayerInstance> = (0..200).map(player).collect();
    let mut mesh = EntityMesh::with_box_instances();
    bencher.bench_local(|| {
        mesh.clear();
        for p in black_box(&crowd) {
            mesh.player(p);
        }
        black_box(mesh.quad_count())
    });
}
