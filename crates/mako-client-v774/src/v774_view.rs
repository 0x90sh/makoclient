//! The F5 views of the 1.21.11 client: first person, third person from behind and third person
//! from the front. The camera backs off from the eye along the view and stops short of blocks
//! it would sit in. Nothing here changes what the player does or sends: the view only moves where
//! the picture is taken from.

use mako_physics_v774::{Aabb, CollisionWorld, raycast_block_in, view_vector};

/// How far the third-person camera sits from the eye in the open.
pub const THIRD_PERSON_DISTANCE: f64 = 4.0;
/// The camera is clipped with a ray from each corner of a box this far around the eye.
const CORNER: f64 = 0.1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Perspective {
    #[default]
    First,
    Back,
    Front,
}

impl Perspective {
    /// What F5 does: first person, behind, in front, first person again.
    pub fn next(self) -> Self {
        match self {
            Self::First => Self::Back,
            Self::Back => Self::Front,
            Self::Front => Self::First,
        }
    }

    pub fn is_first(self) -> bool {
        self == Self::First
    }
}

/// Where the camera is and where it looks, in the player's yaw and pitch degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub eye: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
}

/// The distance the camera may back off along `back` (a unit vector from the eye) before a
/// block is in the way: the shortest of the eight rays that start a corner of a small box
/// around the eye.
pub fn clipped_distance(
    world: &impl CollisionWorld,
    eye: [f64; 3],
    back: [f64; 3],
    boxes: &mut Vec<Aabb>,
) -> f64 {
    let mut distance = THIRD_PERSON_DISTANCE;
    for corner in 0..8u32 {
        let offset = |bit: u32| (f64::from((corner >> bit) & 1) * 2.0 - 1.0) * CORNER;
        let start = [eye[0] + offset(0), eye[1] + offset(1), eye[2] + offset(2)];
        let Some(hit) = raycast_block_in(world, start, back, THIRD_PERSON_DISTANCE, boxes) else {
            continue;
        };
        let reach = (0..3)
            .map(|axis| (hit.hit[axis] - eye[axis]).powi(2))
            .sum::<f64>()
            .sqrt();
        distance = distance.min(reach);
    }
    distance
}

/// The view for `perspective` from the player's eye and look. First person is the eye itself.
pub fn view_for(
    perspective: Perspective,
    world: &impl CollisionWorld,
    eye: [f64; 3],
    yaw: f32,
    pitch: f32,
    boxes: &mut Vec<Aabb>,
) -> View {
    let (yaw, pitch) = match perspective {
        Perspective::First | Perspective::Back => (yaw, pitch),
        Perspective::Front => (yaw + 180.0, -pitch),
    };
    if perspective.is_first() {
        return View { eye, yaw, pitch };
    }
    let look = view_vector(yaw, pitch);
    let back = [-look[0], -look[1], -look[2]];
    let distance = clipped_distance(world, eye, back, boxes);
    View {
        eye: [
            eye[0] + back[0] * distance,
            eye[1] + back[1] * distance,
            eye[2] + back[2] * distance,
        ],
        yaw,
        pitch,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use mako_physics_v774::BlockPhysics;

    use super::*;

    #[derive(Default)]
    struct Blocks(HashSet<(i32, i32, i32)>);

    impl CollisionWorld for Blocks {
        fn block_physics(&self, _x: i32, _y: i32, _z: i32) -> BlockPhysics {
            BlockPhysics::AIR
        }

        fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
            if self.0.contains(&(x, y, z)) {
                out.push(Aabb::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(z),
                    f64::from(x + 1),
                    f64::from(y + 1),
                    f64::from(z + 1),
                ));
            }
        }

        fn is_loaded(&self, _chunk_x: i32, _chunk_z: i32) -> bool {
            true
        }
    }

    #[test]
    fn f5_cycles_back_front_first() {
        let mut view = Perspective::First;
        let mut seen = Vec::new();
        for _ in 0..4 {
            view = view.next();
            seen.push(view);
        }
        assert_eq!(
            seen,
            [
                Perspective::Back,
                Perspective::Front,
                Perspective::First,
                Perspective::Back
            ]
        );
    }

    #[test]
    fn the_camera_backs_off_four_blocks_in_the_open() {
        let world = Blocks::default();
        let mut boxes = Vec::new();
        let eye = [0.5, 5.62, 0.5];
        // Yaw 0 looks along +z, so the camera sits at -z.
        let back = view_for(Perspective::Back, &world, eye, 0.0, 0.0, &mut boxes);
        assert!((back.eye[2] - (0.5 - 4.0)).abs() < 1e-9);
        assert_eq!((back.yaw, back.pitch), (0.0, 0.0));
        let front = view_for(Perspective::Front, &world, eye, 0.0, 20.0, &mut boxes);
        assert!((front.eye[2] - (0.5 + 4.0 * 20f64.to_radians().cos())).abs() < 1e-4);
        assert_eq!((front.yaw, front.pitch), (180.0, -20.0));
        let first = view_for(Perspective::First, &world, eye, 10.0, 5.0, &mut boxes);
        assert_eq!(first.eye, eye);
    }

    #[test]
    fn a_wall_behind_the_player_stops_the_camera_at_its_face() {
        let mut world = Blocks::default();
        for x in -3..4 {
            for y in 4..9 {
                world.0.insert((x, y, -2));
            }
        }
        let mut boxes = Vec::new();
        let view = view_for(
            Perspective::Back,
            &world,
            [0.5, 5.62, 0.5],
            0.0,
            0.0,
            &mut boxes,
        );
        // The wall's face is at z -1, 1.5 blocks behind the eye.
        assert!((view.eye[2] - -1.0).abs() < 1e-6, "{view:?}");
    }
}
