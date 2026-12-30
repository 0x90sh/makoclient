//! Leads: the rope from a leashed mob or boat to its holder, and the knot on a fence. Where the
//! rope is tied comes from what the real client hands its renderer (`1.21.11-shots-leads`, model
//! recorder, oracle runs 52103631793, 52105508326 and 52108115668).

use glam::{DVec3, Vec3};
use mako_physics_v774::Pose;
use mako_protocol::v774::metadata::EntityDataValue;
use mako_render::Frustum;
use mako_render::v774::leash::{KNOT_TEX_SIZE, KNOT_TEXTURE, knot_quads, rope_light, rope_pieces};
use mako_render::v774::{BEAM_CELL_SIZE, EntityMeshV774, MobQuad, fire_immune};
use mako_world_v774::sizes::{baby_hitbox_scale, baby_metadata_index, entity_size, eye_fraction};
use mako_world_v774::{Entity, EntityPose};

use super::{EntitiesV774Client, EntityScene, beam_slot};

pub const LEASH_KNOT: &str = "minecraft:leash_knot";

/// The beam's cell with the knot's texture and a white field beside it: 32 texels each, 64 texels
/// from the left.
pub const LEASH_CELL_SIZE: [u32; 2] = [96, 128];
const KNOT_AT: [f32; 2] = [64.0, 0.0];
const WHITE_AT: [f32; 2] = [80.0, 80.0];

/// The knot entity is this far over the floor of its block, and the rope 0.2 over that.
const KNOT_HOLD: f32 = 0.2;
/// Every other holder but a player and a villager holds the rope at this part of its eye height.
const EYE_HOLD: f32 = 0.7;
/// The rope at a villager's crossed arms and in a player's lowered hand is a block below the top
/// of the box, whatever the size.
const BELOW_TOP: f32 = 1.0;
const VILLAGER_FORWARD: f32 = 0.2;
const HAND_ASIDE: f32 = 0.22;
const HAND_FORWARD: f32 = 0.07;
const CROUCHING_HAND_FORWARD: f32 = -0.2;
/// Up and forward along the body of a swimmer, and of a glider or a player in a spin attack.
const SWIMMING_HAND: [f32; 2] = [0.2, -0.15];
const GLIDING_HAND: [f32; 2] = [-0.11, 0.85];
/// Right, up and forward of the eye when the player looks out of it; the same at any field of view.
const VIEW_HAND: Vec3 = Vec3::new(0.39, -0.6, 0.3);

/// The metadata index of a camel's last pose change; negative, it sits.
const CAMEL_POSE_TICK: u8 = 19;
/// The heights of a camel's box standing and sitting, and how far below its top the rope is tied.
const CAMEL_STANDING: [f32; 2] = [2.375, 0.575];
const CAMEL_SITTING: [f32; 2] = [0.945, 0.375];
/// How a camel's tie moves while it sits down and gets up: the tick at which its speed changes,
/// the tick it ends and how much of the way is done at the change (`1.21.11-model-lead-sit`,
/// oracle run 52325311378).
const SIT_DOWN: [f32; 3] = [28.0, 40.0, 0.5];
const GET_UP: [f32; 3] = [24.0, 52.0, 0.6];
const SLIME_SIZE: u8 = 16;
const PUFF_STATE: u8 = 17;

pub fn knot_texture() -> (&'static str, [u32; 2]) {
    (KNOT_TEXTURE, KNOT_TEX_SIZE)
}

/// The texels of [`beam_slot`]: the beam at the left, the knot and the rope's white on the right.
pub fn leash_cell(beam: Option<&[u8]>, knot: Option<&[u8]>) -> Vec<u8> {
    let row = LEASH_CELL_SIZE[0] as usize * 4;
    let mut cell = vec![0; row * LEASH_CELL_SIZE[1] as usize];
    let mut put = |texels: Option<&[u8]>, left: u32, [width, height]: [u32; 2]| {
        let line = width as usize * 4;
        let texels = texels.unwrap_or_default().chunks_exact(line);
        for (y, texels) in texels.take(height as usize).enumerate() {
            cell[y * row + left as usize * 4..][..line].copy_from_slice(texels);
        }
    };
    put(beam, 0, BEAM_CELL_SIZE);
    put(knot, KNOT_AT[0] as u32, KNOT_TEX_SIZE);
    for line in cell.chunks_exact_mut(row).skip(64) {
        line[KNOT_AT[0] as usize * 4..].fill(255);
    }
    cell
}

/// The local player's hand on a lead.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OwnHand {
    pub id: i32,
    /// The feet this frame.
    pub feet: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub pose: Pose,
    /// The player's own crouch flag, which follows the pose a tick later.
    pub crouching: bool,
    pub scale: f32,
    pub left_handed: bool,
    pub burning: bool,
}

/// The box of an entity as the ropes see it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Body {
    width: f32,
    height: f32,
    eye: f32,
    /// How much smaller than a grown one a baby is.
    age: f32,
    /// How much of the box of a grown one of the usual scale this one has.
    part: f32,
    /// How far down a camel is, 0 standing and 1 sitting.
    down: f32,
}

/// How far down a camel is at the game time `now`. `change` is the game time its pose last changed,
/// negative when it went to sit.
fn camel_down(change: i64, now: f64) -> f32 {
    let sitting = change < 0;
    let since = (now - change.unsigned_abs() as f64).max(0.0) as f32;
    let [knee, end, first] = if sitting { SIT_DOWN } else { GET_UP };
    let done = if since < knee {
        first * since / knee
    } else {
        (first + (1.0 - first) * (since - knee) / (end - knee)).min(1.0)
    };
    if sitting { done } else { 1.0 - done }
}

fn body(name: &str, entity: &Entity, scale: f32, now: f64) -> Body {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    if mako_physics_v774::pose::is_posed_player(name) {
        let size = mako_physics_v774::pose::remote_dimensions(entity, scale);
        return Body {
            width: size.width,
            height: size.height,
            eye: size.eye_height,
            age: 1.0,
            part: scale,
            down: 0.0,
        };
    }
    let baby = baby_metadata_index(name).is_some_and(|index| {
        matches!(
            entity.metadata.get(&index),
            Some(EntityDataValue::Boolean(true))
        )
    });
    let int = |index: u8| match entity.metadata.get(&index) {
        Some(EntityDataValue::Int(value)) => Some(*value),
        _ => None,
    };
    let age = if baby { baby_hitbox_scale(name) } else { 1.0 };
    let grown = match short {
        "slime" | "magma_cube" => int(SLIME_SIZE).unwrap_or(1).clamp(1, 127) as f32,
        "pufferfish" => [0.5, 0.7, 1.0][int(PUFF_STATE).unwrap_or(0).clamp(0, 2) as usize],
        "armor_stand" => {
            crate::v774_server_hud::entity_height(name, entity) as f32
                / entity_size(name).map_or(1.0, |size| size.height)
        }
        _ => 1.0,
    };
    let size = entity_size(name).map_or((0.6, 1.8), |size| (size.width, size.height));
    let change = match entity.metadata.get(&CAMEL_POSE_TICK) {
        Some(EntityDataValue::Long(tick)) if matches!(short, "camel" | "camel_husk") => Some(*tick),
        _ => None,
    };
    let sitting = change.is_some_and(|tick| tick < 0);
    let (height, eyes) = match (short, baby) {
        _ if sitting => (size.1 - 1.43, 0.845 / 0.945),
        ("chicken" | "fox", true) => (size.1, 0.85),
        ("cow" | "mooshroom", true) => (size.1, 0.95),
        ("creaking", _) => (size.1, 2.3 / 2.7),
        _ => (size.1, eye_fraction(name)),
    };
    let part = age * grown * scale;
    Body {
        width: size.0 * part,
        height: height * part,
        eye: height * eyes * part,
        age,
        part,
        down: change.map_or(0.0, |tick| camel_down(tick, now)),
    }
}

/// How high and how far forward of its feet a mob or boat is tied.
fn tie_point(name: &str, body: Body) -> [f32; 2] {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    if is_boat(short) {
        return [0.88 * body.height, 0.64 * body.width];
    }
    let (eyes, forward) = match short {
        "camel" | "camel_husk" => {
            let [standing, sitting] = [CAMEL_STANDING, CAMEL_SITTING]
                .map(|[height, below]| height * body.part - below * body.age);
            return [
                standing + (sitting - standing) * body.down,
                0.56 * body.width,
            ];
        }
        "happy_ghast" => (0.0, 0.0),
        "copper_golem" => (0.75, 0.0),
        "bee" => (0.5, 0.2),
        "allay" => (0.6, 0.1),
        "llama" | "trader_llama" => (0.75, 0.5),
        "fox" => (0.55, 0.4),
        "ocelot" | "parrot" => (0.5, 0.4),
        "pig" | "rabbit" | "strider" | "wolf" => (0.6, 0.4),
        "snow_golem" => (0.75, 0.4),
        "iron_golem" => (0.875, 0.4),
        _ => (1.0, 0.4),
    };
    [eyes * body.eye, forward * body.width]
}

fn is_boat(short: &str) -> bool {
    short.ends_with("boat") || short.ends_with("raft")
}

/// The four corners a boat or a big animal hangs from under a ghast: aside, up, back and front, in
/// widths and heights of its box.
fn tied_corners(name: &str) -> Option<[f32; 4]> {
    Some(match name.strip_prefix("minecraft:").unwrap_or(name) {
        short if is_boat(short) => [0.382, 0.88, -0.64, 0.64],
        "camel" | "camel_husk" => [0.25, 0.82, -0.46, 0.5],
        "donkey" | "mule" | "zombie_horse" => [0.18, 0.73, -0.37, 0.45],
        "horse" | "skeleton_horse" => [0.23, 0.87, -0.48, 0.56],
        "sniffer" => [0.38, 1.15, -0.64, 0.62],
        _ => return None,
    })
}

/// The corners of a holder that takes four ropes.
fn holding_corners(name: &str) -> Option<[f32; 4]> {
    match name {
        "minecraft:happy_ghast" => Some([0.46875, 0.03125, -0.46875, 0.40625]),
        "minecraft:ghast" => Some([0.5, 0.0, -0.5, 0.5]),
        _ => None,
    }
}

/// A place given to the left, up and forward of something that faces `yaw`.
fn turned(yaw: f32, [left, up, forward]: [f32; 3]) -> DVec3 {
    let (sin, cos) = yaw.to_radians().sin_cos();
    Vec3::new(left * cos - forward * sin, up, left * sin + forward * cos).as_dvec3()
}

fn pitched(pitch: f32, up: f32, forward: f32) -> [f32; 2] {
    let (sin, cos) = pitch.to_radians().sin_cos();
    [up * cos - forward * sin, forward * cos + up * sin]
}

fn corner(yaw: f32, body: Body, [side, up, back, front]: [f32; 4], index: usize) -> DVec3 {
    let side = if index & 1 == 0 { side } else { -side };
    let along = if index & 2 == 0 { back } else { front };
    turned(
        yaw,
        [side * body.width, up * body.height, along * body.width],
    )
}

/// The hand of a player seen from outside, from the feet. `crouching` moves the arm back.
fn player_hand(
    pose: Pose,
    body: Body,
    motion: &EntityPose,
    crouching: bool,
    left_handed: bool,
) -> DVec3 {
    let aside = if left_handed { HAND_ASIDE } else { -HAND_ASIDE };
    let [left, up, forward] = match pose {
        Pose::Swimming => {
            let [up, forward] = pitched(motion.pitch, SWIMMING_HAND[0], SWIMMING_HAND[1]);
            [aside, up, forward]
        }
        Pose::FallFlying | Pose::SpinAttack => {
            let look = motion.body_yaw + motion.head_yaw;
            let (sin, cos) = mako_render::v774::glide::roll(look, motion.velocity).sin_cos();
            let [up, forward] = GLIDING_HAND;
            let (left, up) = (aside * cos - up * sin, aside * sin + up * cos);
            let [up, forward] = pitched(motion.pitch, up, forward);
            [left, up, forward]
        }
        _ if crouching => [aside, body.height - BELOW_TOP, CROUCHING_HAND_FORWARD],
        _ => [aside, body.height - BELOW_TOP, HAND_FORWARD],
    };
    turned(motion.body_yaw, [left, up, forward])
}

/// One end of a rope: the entity it is at, as drawn this frame.
struct End<'a> {
    name: &'a str,
    feet: DVec3,
    yaw: f32,
    body: Body,
    /// Block and sky light at the eyes.
    light: [u8; 2],
}

/// Scratch buffers of the knots and ropes drawn in a frame.
#[derive(Default)]
pub struct Leashes {
    quads: Vec<MobQuad>,
    pub hand: Option<OwnHand>,
    /// The game time in ticks, with the part of the running one. The rope of a camel goes by it like
    /// the seats, not by the body (`1.21.11-model-lead-sit`: the body begins two ticks later).
    pub(super) game_time: f64,
}

fn light(scene: &EntityScene<'_>, feet: DVec3, eye: f32, burning: bool) -> [u8; 2] {
    let at = (feet + DVec3::Y * f64::from(eye)).floor().as_ivec3();
    let block = if burning {
        15
    } else {
        scene.world.block_light(at.x, at.y, at.z).unwrap_or(0)
    };
    [block, scene.world.sky_light(at.x, at.y, at.z).unwrap_or(15)]
}

fn burning(name: &str, entity: &Entity) -> bool {
    matches!(entity.metadata.get(&0), Some(EntityDataValue::Byte(flags)) if flags & 1 != 0)
        && !fire_immune(name)
}

impl EntitiesV774Client {
    pub fn set_own_hand(&mut self, hand: Option<OwnHand>) {
        self.leashes.hand = hand;
    }

    fn rope_end<'a>(&self, scene: &EntityScene<'a>, id: i32) -> Option<(End<'a>, &'a Entity)> {
        let entity = scene.world.entities.get(id)?;
        let name = scene.world.entity_name(id)?;
        let (feet, yaw) = match self.motions.sample(id) {
            Some(motion) if name != LEASH_KNOT => {
                (DVec3::from_array(motion.position), motion.body_yaw)
            }
            _ => (DVec3::from_array(scene.world.place_of(entity)), entity.yaw),
        };
        let yaw = Some(name)
            .filter(|name| is_boat(name))
            .and_then(|_| self.motions.sample_yaw(id))
            .unwrap_or(yaw);
        let scale = self.attribute_scale(entity);
        let body = body(name, entity, scale, self.leashes.game_time);
        let light = light(scene, feet, body.eye, burning(name, entity));
        Some((
            End {
                name,
                feet,
                yaw,
                body,
                light,
            },
            entity,
        ))
    }

    /// Where the local player holds the rope, and the light there.
    fn own_hold(&self, scene: &EntityScene<'_>) -> Option<(DVec3, [u8; 2])> {
        let hand = self.leashes.hand?;
        let size = hand.pose.scaled_dimensions(hand.scale);
        let feet = DVec3::from_array(hand.feet);
        let light = light(scene, feet, size.eye_height, hand.burning);
        let own = self.own.shown.then(|| self.own.motions.sample(hand.id));
        let hold = if let Some(motion) = own.flatten() {
            let body = Body {
                width: size.width,
                height: size.height,
                eye: size.eye_height,
                age: 1.0,
                part: hand.scale,
                down: 0.0,
            };
            player_hand(hand.pose, body, &motion, hand.crouching, hand.left_handed)
        } else {
            let aside = if hand.left_handed {
                VIEW_HAND.x
            } else {
                -VIEW_HAND.x
            };
            let [up, forward] = pitched(hand.pitch, VIEW_HAND.y, VIEW_HAND.z);
            turned(hand.yaw, [aside, size.eye_height + up, forward])
        };
        Some((feet + hold, light))
    }

    /// Draws the rope of every leashed entity whose holder is there.
    pub(super) fn draw_leashes(
        &mut self,
        scene: &EntityScene<'_>,
        frustum: &Frustum,
        max_distance: f32,
        mesh: &mut EntityMeshV774,
    ) {
        for entity in scene.world.entities.iter() {
            let Some(holder) = entity.leash_holder else {
                continue;
            };
            let Some((tied, _)) = self.rope_end(scene, entity.id) else {
                continue;
            };
            let [up, forward] = tie_point(tied.name, tied.body);
            let from = tied.feet + turned(tied.yaw, [0.0, up, forward]);
            if self.leashes.hand.is_some_and(|hand| hand.id == holder) {
                if let Some((to, light)) = self.own_hold(scene) {
                    let ends = [(from, tied.light), (to, light)];
                    self.draw_rope(scene, ends, true, frustum, max_distance, mesh);
                }
                continue;
            }
            let Some((held, by)) = self.rope_end(scene, holder) else {
                continue;
            };
            if let (Some(at), Some(to)) = (tied_corners(tied.name), holding_corners(held.name)) {
                for index in 0..4 {
                    let from = tied.feet + corner(tied.yaw, tied.body, at, index);
                    let to = held.feet + corner(held.yaw, held.body, to, index);
                    let ends = [(from, tied.light), (to, held.light)];
                    self.draw_rope(scene, ends, false, frustum, max_distance, mesh);
                }
                continue;
            }
            let hold = match held.name {
                LEASH_KNOT => turned(0.0, [0.0, KNOT_HOLD, 0.0]),
                "minecraft:villager" | "minecraft:wandering_trader" => turned(
                    held.yaw,
                    [0.0, held.body.height - BELOW_TOP, VILLAGER_FORWARD],
                ),
                "minecraft:player" => {
                    let Some(motion) = self.motions.sample(holder) else {
                        continue;
                    };
                    let pose = mako_physics_v774::pose::remote_pose(by);
                    let left_handed = matches!(
                        by.metadata.get(&super::AVATAR_MAIN_HAND),
                        Some(EntityDataValue::HumanoidArm(0))
                    );
                    let crouching = pose == Pose::Crouching;
                    player_hand(pose, held.body, &motion, crouching, left_handed)
                }
                _ => DVec3::Y * f64::from(EYE_HOLD * held.body.eye),
            };
            let ends = [(from, tied.light), (held.feet + hold, held.light)];
            self.draw_rope(scene, ends, true, frustum, max_distance, mesh);
        }
    }

    fn draw_rope(
        &self,
        scene: &EntityScene<'_>,
        ends: [(DVec3, [u8; 2]); 2],
        slack: bool,
        frustum: &Frustum,
        max_distance: f32,
        mesh: &mut EntityMeshV774,
    ) {
        let origin = scene.camera.render_origin().as_dvec3();
        let [from, to] = ends.map(|(at, _)| (at - origin).as_vec3());
        let eye = scene.camera.eye_offset();
        let near = from.distance_squared(eye).min(to.distance_squared(eye));
        let margin = Vec3::splat(0.05);
        if !from.is_finite()
            || !to.is_finite()
            || near > max_distance * max_distance
            || !frustum.intersects_aabb(from.min(to) - margin, from.max(to) + margin)
        {
            return;
        }
        let [[block, sky], [far_block, far_sky]] = ends.map(|(_, light)| light);
        let white = WHITE_AT.map(|at| at / 128.0);
        let mut last = None;
        for piece in rope_pieces(from, to, slack) {
            let levels = [
                rope_light(sky, far_sky, piece.lit_at),
                rope_light(block, far_block, piece.lit_at),
            ];
            let light = match last {
                Some((known, light)) if known == levels => light,
                _ => self.lighting.lighting.light(levels[0], levels[1]),
            };
            last = Some((levels, light));
            let [r, g, b] = [0, 1, 2].map(|i| piece.color[i] * light[i]);
            let quad = MobQuad {
                corners: piece.corners,
                uvs: [white; 4],
                normal: Vec3::Y,
                part: "rope",
                overlay: false,
                translucent: false,
            };
            mesh.push_flat(&[quad], beam_slot(), [128, 128], [r, g, b, 1.0]);
        }
    }

    /// Draws the knot whose entity is at `position` from the render origin.
    pub(super) fn draw_knot(
        &mut self,
        world: &mako_world_v774::World,
        absolute: DVec3,
        position: Vec3,
        mesh: &mut EntityMeshV774,
    ) {
        let eye = eye_fraction(LEASH_KNOT) * entity_size(LEASH_KNOT).map_or(0.5, |s| s.height);
        let (brightness, tint) = self.light_at(world, absolute.as_vec3(), eye);
        knot_quads(position, &mut self.leashes.quads);
        for quad in &mut self.leashes.quads {
            for uv in &mut quad.uvs {
                *uv = [0, 1].map(|i| (KNOT_AT[i] + uv[i] * KNOT_TEX_SIZE[i] as f32) / 128.0);
            }
        }
        mesh.set_light_tint(Some(tint));
        mesh.push(
            &self.leashes.quads,
            false,
            beam_slot(),
            [128, 128],
            brightness,
            false,
        );
        mesh.set_light_tint(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mako_protocol::v774::entities::LpVec3;
    use mako_protocol::v774::entities::clientbound::SpawnEntity;
    use mako_protocol::v774::metadata::{EntityDataEntry, clientbound::SetEntityData};
    use mako_world_v774::EntityStore;

    fn entity(entries: Vec<(u8, EntityDataValue)>) -> Entity {
        let mut store = EntityStore::new();
        store.spawn(&SpawnEntity {
            entity_id: 1,
            uuid: 1,
            kind: 0,
            position: [0.0; 3],
            velocity: LpVec3([0.0; 3]),
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: 0,
        });
        store.apply_metadata(&SetEntityData {
            entity_id: 1,
            entries: entries
                .into_iter()
                .map(|(index, value)| EntityDataEntry { index, value })
                .collect(),
        });
        store.get(1).unwrap().clone()
    }

    fn body_of(name: &str, baby: bool, sitting: bool, scale: f32) -> (String, Body) {
        let name = format!("minecraft:{name}");
        let mut entries = Vec::new();
        if baby {
            let index = baby_metadata_index(&name).unwrap();
            entries.push((index, EntityDataValue::Boolean(true)));
        }
        if sitting {
            entries.push((CAMEL_POSE_TICK, EntityDataValue::Long(-1)));
        }
        let body = body(&name, &entity(entries), scale, 1000.0);
        (name, body)
    }

    fn assert_close(what: &str, ours: DVec3, real: [f64; 3]) {
        let off = (ours - DVec3::from_array(real)).length();
        assert!(off < 2e-3, "{what}: {ours} against {real:?}");
    }

    /// Up and forward of the feet: grown, baby (`m1_types`, `m3_baby`), 1.6 times as big
    /// (`m4_scaled`) and sitting (`n1_more`).
    #[test]
    fn ropes_are_tied_where_the_real_client_ties_them() {
        for (name, baby, sitting, scale, up, forward) in [
            ("cow", false, false, 1.0, 1.3, 0.36),
            ("cow", true, false, 1.0, 0.665, 0.18),
            ("cow", false, false, 1.6, 2.08, 0.576),
            ("chicken", false, false, 1.0, 0.644, 0.16),
            ("chicken", true, false, 1.0, 0.2975, 0.08),
            ("fox", false, false, 1.0, 0.22, 0.24),
            ("fox", true, false, 1.0, 0.16363, 0.12),
            ("wolf", false, false, 1.0, 0.408, 0.24),
            ("wolf", true, false, 1.0, 0.204, 0.12),
            ("pig", false, false, 1.0, 0.459, 0.36),
            ("bee", false, false, 1.0, 0.15, 0.14),
            ("allay", false, false, 1.0, 0.216, 0.035),
            ("parrot", false, false, 1.0, 0.27, 0.2),
            ("copper_golem", false, false, 1.0, 0.60938, 0.0),
            ("iron_golem", false, false, 1.0, 2.00813, 0.56),
            ("snow_golem", false, false, 1.6, 2.04, 0.448),
            ("llama", true, false, 1.0, 0.66619, 0.225),
            ("strider", false, false, 1.0, 0.867, 0.36),
            ("creaking", false, false, 1.0, 2.3, 0.36),
            ("turtle", true, false, 1.0, 0.102, 0.144),
            ("camel", false, false, 1.0, 1.8, 0.952),
            ("camel", true, false, 1.0, 0.81, 0.4284),
            ("camel", false, false, 1.6, 3.225, 1.52313),
            ("camel", false, true, 1.0, 0.57, 0.952),
            ("camel", true, true, 1.0, 0.2565, 0.4284),
            ("camel", false, true, 1.6, 1.137, 1.5231),
            ("happy_ghast", false, false, 1.0, 0.0, 0.0),
            ("oak_boat", false, false, 1.0, 0.495, 0.88),
            ("bamboo_chest_raft", false, false, 1.0, 0.495, 0.88),
        ] {
            let (name, body) = body_of(name, baby, sitting, scale);
            let [ours_up, ours_forward] = tie_point(&name, body);
            assert!(
                (ours_up - up).abs() < 1e-3 && (ours_forward - forward).abs() < 1e-3,
                "{name} baby {baby} sitting {sitting} x{scale}: {ours_up}, {ours_forward}"
            );
        }
        // `m2_turned`: a boat that faces 130 degrees.
        let (name, body) = body_of("oak_boat", false, false, 1.0);
        let [up, forward] = tie_point(&name, body);
        let turned = turned(130.0, [0.0, up, forward]);
        assert_close("turned boat", turned, [-0.674161, 0.495, -0.565603]);
    }

    /// The height of the tie of a grown and a baby camel tick by tick as they sit down and get
    /// up. The recording names the age of the camel, not the tick its pose changed, which is taken
    /// as 29 and 98.6.
    #[test]
    fn a_camel_takes_its_rope_down_and_up_like_the_real_one() {
        let trace: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../mako-difftest/traces/1.21.11-model-lead-sit/heights.json"
        ))
        .unwrap();
        let mut compared = 0;
        for (name, sign, begun) in [("sit", -1.0, 29.0), ("rise", 1.0, 98.6)] {
            for point in trace[name].as_array().unwrap() {
                let [age, real] = [0, 1].map(|at| point[at].as_f64().unwrap());
                let body = Body {
                    width: 1.7,
                    height: 2.375,
                    eye: 2.275,
                    age: 1.0,
                    part: 1.0,
                    down: camel_down((sign * 1000.0) as i64, 1000.0 + age - begun),
                };
                let [up, _] = tie_point("minecraft:camel", body);
                assert!(
                    (f64::from(up) - real).abs() < 0.04,
                    "{name} at {age}: {up} against {real}"
                );
                compared += 1;
            }
        }
        assert!(compared > 80, "{compared}");
    }

    /// `m7_ghast2`, `m8_ghast_scaled` and `m9_big`: the corners at the front left.
    #[test]
    fn four_ropes_hold_the_corners_of_a_boat_and_a_horse() {
        let front_left = |name: &str, scale: f32| {
            let (name, body) = body_of(name, false, false, scale);
            let corners = tied_corners(&name).or(holding_corners(&name)).unwrap();
            corner(0.0, body, corners, 2)
        };
        for (name, scale, real) in [
            ("oak_boat", 1.0, [0.52525, 0.495, 0.88]),
            ("horse", 1.0, [0.32119, 1.392, 0.78203]),
            ("zombie_horse", 1.0, [0.25137, 1.168, 0.62842]),
            ("donkey", 1.4, [0.35191, 1.533, 0.87979]),
            ("camel", 1.0, [0.425, 1.9475, 0.85]),
            ("sniffer", 1.0, [0.722, 2.0125, 1.178]),
            ("happy_ghast", 1.0, [1.875, 0.125, 1.625]),
            ("happy_ghast", 0.5, [0.9375, 0.0625, 0.8125]),
            ("ghast", 1.0, [2.0, 0.0, 2.0]),
        ] {
            assert_close(name, front_left(name, scale), real);
        }
        assert!(tied_corners("minecraft:cow").is_none());
        assert!(holding_corners("minecraft:giant").is_none());
    }

    fn motion(body_yaw: f32, pitch: f32) -> EntityPose {
        let mut store = EntityStore::new();
        store.spawn(&SpawnEntity {
            entity_id: 1,
            uuid: 1,
            kind: 0,
            position: [0.0; 3],
            velocity: LpVec3([0.0; 3]),
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: 0,
        });
        let mut motions = mako_world_v774::Motions::default();
        motions.track_rules(&store, |_| {
            mako_world_v774::motion_rules("minecraft:player")
        });
        EntityPose {
            body_yaw,
            pitch,
            ..motions.sample(1).unwrap()
        }
    }

    /// `o1_own`, `o2_own_left`, `o7_own_big`, `o8_own_swim`, `o9_own_glide` and `o11_own_spin`,
    /// from the feet.
    #[test]
    fn a_player_holds_the_rope_in_the_lowered_hand() {
        let hand = |pose: Pose, scale: f32, motion: &EntityPose, crouching, left| {
            let size = pose.scaled_dimensions(scale);
            let body = Body {
                width: size.width,
                height: size.height,
                eye: size.eye_height,
                age: 1.0,
                part: 1.0,
                down: 0.0,
            };
            player_hand(pose, body, motion, crouching, left)
        };
        let still = motion(30.0, 10.0);
        let ours = hand(Pose::Standing, 1.0, &still, false, false);
        assert_close("standing", ours, [-0.22552, 0.8, -0.04937]);
        let ours = hand(Pose::Crouching, 1.0, &still, true, false);
        assert_close("crouching", ours, [-0.09052, 0.5, -0.28319]);
        let ours = hand(Pose::Standing, 1.0, &still, false, true);
        assert_close("left", ours, [0.15552, 0.8, 0.17061]);
        let ours = hand(Pose::Standing, 1.6, &motion(0.0, 10.0), false, false);
        assert_close("big", ours, [-0.22, 1.88, 0.07]);
        let ours = hand(Pose::Swimming, 1.0, &motion(0.0, 15.0), false, false);
        assert_close("swimming", ours, [-0.22, 0.232, -0.0931]);
        let glide = EntityPose {
            gliding: Some(20.0),
            ..motion(0.0, 0.0)
        };
        let ours = hand(Pose::FallFlying, 1.0, &glide, false, false);
        assert_close("gliding", ours, [-0.22, -0.11, 0.85]);
        let ours = hand(Pose::SpinAttack, 1.0, &motion(0.0, 15.0), false, false);
        assert_close("spinning", ours, [-0.22, -0.3262, 0.7926]);
    }

    /// `o1_own`: out of the eyes, at a pitch of 45 and at -50 with a yaw of -40.
    #[test]
    fn the_own_hand_turns_with_the_view() {
        for (yaw, pitch, real) in [
            (0.0, 0.0, [-0.39, 1.02, 0.3]),
            (0.0, 45.0, [-0.39, 0.98364, -0.21215]),
            (-40.0, -50.0, [0.12058, 1.46413, 0.75051]),
            (170.0, 85.0, [0.48335, 1.26886, 0.49514]),
        ] {
            let [up, forward] = pitched(pitch, VIEW_HAND.y, VIEW_HAND.z);
            let ours = turned(yaw, [-VIEW_HAND.x, 1.62 + up, forward]);
            assert_close("view", ours, real);
        }
    }

    #[test]
    fn the_cell_holds_the_beam_the_knot_and_white() {
        let beam = vec![1; (BEAM_CELL_SIZE[0] * BEAM_CELL_SIZE[1] * 4) as usize];
        let knot = vec![2; (KNOT_TEX_SIZE[0] * KNOT_TEX_SIZE[1] * 4) as usize];
        let cell = leash_cell(Some(&beam), Some(&knot));
        let at = |x: u32, y: u32| cell[((y * LEASH_CELL_SIZE[0] + x) * 4) as usize];
        assert_eq!([at(0, 0), at(31, 127), at(32, 0), at(63, 90)], [1, 1, 0, 0]);
        assert_eq!([at(64, 0), at(95, 31), at(64, 32)], [2, 2, 0]);
        assert_eq!(
            [at(64, 64), at(WHITE_AT[0] as u32, WHITE_AT[1] as u32)],
            [255, 255]
        );
        assert_eq!(leash_cell(None, None).len(), cell.len());
    }
}
