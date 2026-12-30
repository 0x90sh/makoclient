//! Heads worn in the head slot (Set Equipment slot 5) of a humanoid mob, player or armor stand:
//! the six skulls and the dragon head are drawn from their block models (the player head with
//! the skin of its profile), anything else as the item with its `head` display.
//!
//! The head frame of a skull model is y up with its front at plus z in 16ths of a block, with
//! its origin at the middle of the bottom; the worn skull is the model turned into the head
//! part's frame (a half turn about x: y down, front at minus z) and scaled by [`SKULL_SCALE`].

use glam::{Mat3, Mat4, Vec3};
use mako_protocol::v774::slot::Slot;
use mako_render::v774::block_entities::{
    ShapeQuad, Skull, skull_of, worn_dragon_quads, worn_skull_quads,
};
use mako_render::v774::{ArmourPiece, EntityMeshV774, MobQuad};

use super::armour::asset_of;

/// The size of a worn skull against its block model, 19/16. Measured on the real client (run
/// 50586022973, `worn_close-a`, a husk 2.5 blocks away): a worn zombie head is 80 px high next
/// to the husk's own 8-unit head at 66 px, a ratio of 1.21 (about 1.19 once the nearer front
/// face is taken out); ours at this value is 80 px, to the pixel, so the value is good to
/// about 1.3 % (1 px of 80). The scaled stands of `worn_heads-e` (45 px high) agree within 1 px.
pub const SKULL_SCALE: f32 = 1.1875;
/// The jaw of a worn dragon head: the lower jaw edge falls 16 px over 80 px in the real
/// client's side view (`worn_close-c`), a slope of 0.2, so the jaw is turned by 0.2 radians
/// (ours measures the same 16 px over 80).
const DRAGON_JAW: f32 = 0.2;
/// How far a worn dragon head sits lower than the other skulls, in 1/16 block of the head
/// part: the real client's dragon head box is 15 px lower than ours without it (rows 115 to 243
/// against 100 to 228 in `worn_close-c`, 7.8 px to a unit), 1.9 units.
const DRAGON_DROP: f32 = 1.9;
/// How far a dragon head sits lower as an item, in pixels of the block model. The front of a horn
/// ends in row 413 of the real picture `special_main-dragon` (oracle run 52185731957); ours ended in
/// row 360 without this and in 425 with 1.6.
const DRAGON_SINK: f32 = 1.31;

/// The Set Equipment slot of the head.
pub const HEAD: u8 = 5;

/// Which skull an item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadKind {
    Player,
    Zombie,
    Creeper,
    Skeleton,
    WitherSkeleton,
    Piglin,
    Dragon,
}

impl HeadKind {
    pub const ALL: [Self; 7] = [
        Self::Player,
        Self::Zombie,
        Self::Creeper,
        Self::Skeleton,
        Self::WitherSkeleton,
        Self::Piglin,
        Self::Dragon,
    ];

    /// The skull of an item name (`minecraft:zombie_head`), `None` for anything else.
    pub fn of_item(name: &str) -> Option<Self> {
        let short = name.strip_prefix("minecraft:").unwrap_or(name);
        if short.contains("wall") {
            return None;
        }
        Some(match short {
            "player_head" => Self::Player,
            "zombie_head" => Self::Zombie,
            "creeper_head" => Self::Creeper,
            "skeleton_skull" => Self::Skeleton,
            "wither_skeleton_skull" => Self::WitherSkeleton,
            "piglin_head" => Self::Piglin,
            "dragon_head" => Self::Dragon,
            _ => return None,
        })
    }

    /// The skull a skull item's special model draws: `player_head` or `head:<kind>`.
    pub fn of_special(kind: &str) -> Option<Self> {
        Some(match kind {
            "player_head" => Self::Player,
            "head:zombie" => Self::Zombie,
            "head:creeper" => Self::Creeper,
            "head:skeleton" => Self::Skeleton,
            "head:wither_skeleton" => Self::WitherSkeleton,
            "head:piglin" => Self::Piglin,
            "head:dragon" => Self::Dragon,
            _ => return None,
        })
    }

    /// The mob whose texture a skull wears (the player head wears a skin, the dragon head its
    /// own texture).
    pub fn mob(self) -> Option<&'static str> {
        match self {
            Self::Zombie => Some("minecraft:zombie"),
            Self::Creeper => Some("minecraft:creeper"),
            Self::Skeleton => Some("minecraft:skeleton"),
            Self::WitherSkeleton => Some("minecraft:wither_skeleton"),
            Self::Piglin => Some("minecraft:piglin"),
            Self::Player | Self::Dragon => None,
        }
    }

    fn block(self) -> &'static str {
        match self {
            Self::Player => "player_head",
            Self::Zombie => "zombie_head",
            Self::Creeper => "creeper_head",
            Self::Skeleton => "skeleton_skull",
            Self::WitherSkeleton => "wither_skeleton_skull",
            Self::Piglin => "piglin_head",
            Self::Dragon => "dragon_head",
        }
    }
}

/// Whether the stack in the head slot is drawn as a flat or block item: not a skull, and not what
/// is worn there as armour. A helmet that lost its armour picture lies flat on the head
/// (`1.21.11-shots-wearable/01_heads`).
pub fn is_item_head(item: &str, stack: &Slot) -> bool {
    HeadKind::of_item(item).is_none() && asset_of(item, stack, ArmourPiece::Head).is_none()
}

pub struct WornHeads {
    models: [Vec<ShapeQuad>; 7],
    quads: Vec<MobQuad>,
}

impl Default for WornHeads {
    fn default() -> Self {
        let models = HeadKind::ALL.map(|kind| {
            if kind == HeadKind::Dragon {
                return worn_dragon_quads(DRAGON_JAW);
            }
            skull_of(kind.block())
                .map(|skull: Skull| worn_skull_quads(skull, kind == HeadKind::Player))
                .unwrap_or_default()
        });
        Self {
            models,
            quads: Vec::new(),
        }
    }
}

impl WornHeads {
    /// The lowest point of the skull `kind` as an item placed by `matrix`.
    pub fn lowest(&self, kind: HeadKind, matrix: &Mat4) -> f32 {
        let corners = self.models[kind as usize].iter().flat_map(|q| q.corners);
        let points = corners.map(|corner| Vec3::from(sunk(kind, corner)) / 16.0);
        super::dropped::lowest_point(matrix, points).unwrap_or_default()
    }

    /// Adds the skull `kind` on a head part with the matrix `head`; `tex` is the size of its
    /// texture cell.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        kind: HeadKind,
        head: Mat4,
        slot: u16,
        tex: [u32; 2],
        brightness: f32,
        hurt: bool,
        mesh: &mut EntityMeshV774,
    ) {
        let drop = if kind == HeadKind::Dragon {
            Vec3::Y * (DRAGON_DROP / 16.0)
        } else {
            Vec3::ZERO
        };
        let to_head = |p: [f32; 3]| {
            head.transform_point3(
                Vec3::new(p[0] - 8.0, -p[1], -(p[2] - 8.0)) * (SKULL_SCALE / 16.0) + drop,
            )
        };
        self.push(kind, &to_head, slot, tex, brightness, hurt, mesh);
    }

    /// Adds the skull `kind` as an item: its block model (16 pixels to the block, front at plus
    /// z) in the unit cube of the item, placed by `matrix`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_item(
        &mut self,
        kind: HeadKind,
        matrix: Mat4,
        slot: u16,
        tex: [u32; 2],
        brightness: f32,
        mesh: &mut EntityMeshV774,
    ) {
        let to_item = |p: [f32; 3]| matrix.transform_point3(Vec3::from(sunk(kind, p)) / 16.0);
        self.push(kind, &to_item, slot, tex, brightness, false, mesh);
    }

    /// The faces of the skull `kind` as an item in the first-person hand, `light` turning them to
    /// the lamps.
    pub fn hand_quads(
        &self,
        kind: HeadKind,
        matrix: Mat4,
        light: Mat3,
        tex: [u32; 2],
        out: &mut Vec<MobQuad>,
    ) {
        let to_item = |p| matrix.transform_point3(Vec3::from(sunk(kind, p)) / 16.0);
        let model = &self.models[kind as usize];
        let start = out.len();
        faces(model, &to_item, tex, out);
        for quad in &mut out[start..] {
            quad.normal = light * quad.normal;
        }
    }

    /// The lowest and the highest point of the skull `kind` as an item, in blocks of its block model.
    pub fn reach(&self, kind: HeadKind) -> [f32; 2] {
        self.models[kind as usize]
            .iter()
            .flat_map(|quad| quad.corners)
            .map(|corner| sunk(kind, corner)[1] / 16.0)
            .fold([f32::MAX, f32::MIN], |[low, high], y| {
                [low.min(y), high.max(y)]
            })
    }

    /// The faces of the skull `kind` mapped by `to` (a point of the block model to the world of
    /// the mesh).
    #[allow(clippy::too_many_arguments)]
    fn push(
        &mut self,
        kind: HeadKind,
        to: &dyn Fn([f32; 3]) -> Vec3,
        slot: u16,
        tex: [u32; 2],
        brightness: f32,
        hurt: bool,
        mesh: &mut EntityMeshV774,
    ) {
        self.quads.clear();
        faces(&self.models[kind as usize], to, tex, &mut self.quads);
        mesh.push(&self.quads, false, slot, tex, brightness, hurt);
    }
}

/// A point of the block model where the item has it.
fn sunk(kind: HeadKind, [x, y, z]: [f32; 3]) -> [f32; 3] {
    match kind {
        HeadKind::Dragon => [x, y - DRAGON_SINK, z],
        _ => [x, y, z],
    }
}

/// The faces of `model` mapped by `to`. Seen from outside, the corners of a [`ShapeQuad`] go round
/// against the clock, and the other way in a mapping that mirrors (y down).
fn faces(
    model: &[ShapeQuad],
    to: &dyn Fn([f32; 3]) -> Vec3,
    tex: [u32; 2],
    out: &mut Vec<MobQuad>,
) {
    let unit = [tex[0] as f32, tex[1] as f32];
    let [x, y, z] =
        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|p| to(p) - to([0.0; 3]));
    let mirrored = x.cross(y).dot(z) < 0.0;
    let order = if mirrored { [1, 2, 3, 0] } else { [0, 3, 2, 1] };
    for q in model {
        let c = q.corners.map(to);
        let uv = q.uvs.map(|uv| [uv[0] / unit[0], uv[1] / unit[1]]);
        let normal = (c[order[3]] - c[order[0]]).cross(c[order[2]] - c[order[0]]);
        out.push(MobQuad {
            corners: order.map(|i| c[i]),
            uvs: order.map(|i| uv[i]),
            normal: normal.normalize_or_zero(),
            part: "head",
            overlay: false,
            translucent: false,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skulls_are_found_by_item_name() {
        assert_eq!(
            HeadKind::of_item("minecraft:player_head"),
            Some(HeadKind::Player)
        );
        assert_eq!(
            HeadKind::of_item("minecraft:wither_skeleton_skull"),
            Some(HeadKind::WitherSkeleton)
        );
        assert_eq!(HeadKind::of_item("minecraft:carved_pumpkin"), None);
    }

    /// A shelf places a head by its reach (`1.21.11-shots-shelf-heights`, run 52198569246).
    #[test]
    fn a_heads_reach_is_that_of_the_drawn_item() {
        let heads = WornHeads::default();
        for kind in HeadKind::ALL {
            let mut quads = Vec::new();
            heads.hand_quads(kind, Mat4::IDENTITY, Mat3::IDENTITY, [64, 64], &mut quads);
            let ys = || quads.iter().flat_map(|quad| quad.corners).map(|c| c.y);
            let drawn = [ys().fold(f32::MAX, f32::min), ys().fold(f32::MIN, f32::max)];
            assert_eq!(heads.reach(kind), drawn, "{kind:?}");
        }
    }

    /// A zombie head on a head part at the origin, facing the way a zombie's front does.
    fn drawn(kind: HeadKind) -> Vec<MobQuad> {
        let mut heads = WornHeads::default();
        let mut mesh = EntityMeshV774::default();
        heads.draw(kind, Mat4::IDENTITY, 0, [64, 64], 1.0, false, &mut mesh);
        assert_eq!(mesh.quad_count(), heads.quads.len());
        heads.quads
    }

    /// Helmets are drawn as armour; they must not take a cell from the held items.
    #[test]
    fn a_helmet_is_an_item_on_the_head_only_without_its_component() {
        let plain = Slot {
            count: 1,
            ..Slot::empty()
        };
        let bare = Slot {
            removed: vec![32],
            ..plain.clone()
        };
        for name in ["iron_helmet", "turtle_helmet"].map(|name| format!("minecraft:{name}")) {
            assert!(!is_item_head(&name, &plain), "{name}");
            assert!(is_item_head(&name, &bare), "{name}");
        }
        for stack in [plain, bare] {
            assert!(!is_item_head("minecraft:player_head", &stack));
            assert!(is_item_head("minecraft:carved_pumpkin", &stack));
        }
    }

    #[test]
    fn a_worn_skull_sits_on_the_neck_a_hair_wider_than_the_head() {
        let quads = drawn(HeadKind::Zombie);
        assert_eq!(quads.len(), 6);
        let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
        for q in &quads {
            for c in q.corners {
                low = low.min(c);
                high = high.max(c);
            }
        }
        // 8 pixels of model, 1.1875 times larger, y down in the part frame: from the neck up.
        let side = 8.0 * SKULL_SCALE / 16.0;
        assert!((high.x - low.x - side).abs() < 1e-4, "{low} {high}");
        assert!((high.z - low.z - side).abs() < 1e-4);
        assert!(high.y.abs() < 1e-4, "{low} {high}");
        assert!((low.y + side).abs() < 1e-4, "top {}", low.y);
        // The front (the 8 by 8 face at u 8 to 16, v 8 to 16) looks along minus z, like a mob's.
        let front = quads
            .iter()
            .find(|q| {
                q.uvs
                    .iter()
                    .all(|uv| (0.125..=0.25).contains(&uv[0]) && (0.125..=0.25).contains(&uv[1]))
            })
            .expect("a front face");
        assert!(
            (front.normal - Vec3::NEG_Z).length() < 1e-4,
            "{:?}",
            front.normal
        );
        // Every face looks away from the middle of the head.
        for q in &quads {
            let middle = (q.corners[0] + q.corners[2]) * 0.5;
            assert!(q.normal.dot(middle - Vec3::new(0.0, -side / 2.0, 0.0)) > 0.0);
        }
    }

    /// The inner side of an ear and the top of a tusk look at the middle of the head. Each box is
    /// closed: its six faces look away from its own middle.
    #[test]
    fn every_box_of_a_head_is_seen_from_outside() {
        for kind in HeadKind::ALL {
            let quads = drawn(kind);
            for closed in quads.chunks(6) {
                let corners = closed.iter().flat_map(|q| q.corners);
                let middle = corners.sum::<Vec3>() / 24.0;
                for q in closed {
                    let out = (q.corners[0] + q.corners[2]) * 0.5 - middle;
                    assert!(q.normal.dot(out) > 0.0, "{:?} {out}", kind.block());
                }
            }
        }
    }

    #[test]
    fn a_worn_player_head_has_its_hat_layer_outside_the_head() {
        let quads = drawn(HeadKind::Player);
        assert_eq!(quads.len(), 12);
        let width = |quads: &[MobQuad]| {
            let xs = quads.iter().flat_map(|q| q.corners.map(|c| c.x));
            xs.clone().fold(f32::MIN, f32::max) - xs.fold(f32::MAX, f32::min)
        };
        let (head, hat) = quads.split_at(6);
        // A quarter pixel on each side, scaled: the hat layer of a skull is 0.25 pixels out.
        let grow = 0.5 * SKULL_SCALE / 16.0;
        assert!((width(hat) - width(head) - grow).abs() < 1e-4);
    }

    #[test]
    fn special_model_kinds_name_the_skulls() {
        assert_eq!(HeadKind::of_special("player_head"), Some(HeadKind::Player));
        assert_eq!(HeadKind::of_special("head:piglin"), Some(HeadKind::Piglin));
        assert_eq!(HeadKind::of_special("head:dragon"), Some(HeadKind::Dragon));
        assert_eq!(HeadKind::of_special("head:nope"), None);
    }

    #[test]
    fn a_skull_item_fills_the_unit_cube_of_its_model() {
        let mut heads = WornHeads::default();
        let mut mesh = EntityMeshV774::default();
        heads.draw_item(
            HeadKind::Zombie,
            Mat4::IDENTITY,
            0,
            [64, 64],
            1.0,
            &mut mesh,
        );
        assert_eq!(heads.quads.len(), 6);
        let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
        for q in &heads.quads {
            for c in q.corners {
                low = low.min(c);
                high = high.max(c);
            }
            // Every face looks away from the middle of the head, which sits at (0.5, 0.25, 0.5).
            let middle = (q.corners[0] + q.corners[2]) * 0.5;
            assert!(q.normal.dot(middle - Vec3::new(0.5, 0.25, 0.5)) > 0.0);
        }
        // An 8 pixel box in the middle of the block, standing on its floor.
        assert!((low - Vec3::new(0.25, 0.0, 0.25)).length() < 1e-5, "{low}");
        assert!(
            (high - Vec3::new(0.75, 0.5, 0.75)).length() < 1e-5,
            "{high}"
        );
    }

    #[test]
    fn every_skull_has_a_model() {
        let heads = WornHeads::default();
        for kind in HeadKind::ALL {
            let faces = heads.models[kind as usize].len();
            assert!(faces >= 6, "{kind:?} {faces}");
        }
        // The player head has its hat layer, the zombie head none.
        assert_eq!(heads.models[HeadKind::Player as usize].len(), 12);
        assert_eq!(heads.models[HeadKind::Zombie as usize].len(), 6);
    }
}
