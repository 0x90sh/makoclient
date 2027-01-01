//! One template of a structure, set into the world.
//!
//! How position, pivot, mirror and rotation go together was measured on the boxes the vanilla
//! server saved: 24 igloos and 132 shipwrecks (run 52830105094), 413 ruined portals (run
//! 53170116238).

use super::template::Rotation;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub template: String,
    pub rotation: Rotation,
    /// Turns X around before the rotation.
    pub mirrored: bool,
    pub position: [i32; 3],
    pub pivot: [i32; 3],
}

impl Piece {
    pub fn world(&self, local: [i32; 3]) -> [i32; 3] {
        let [x, y, z] = local;
        let x = if self.mirrored { -x } else { x };
        let turned = self.rotation.apply([x, y, z], self.pivot);
        std::array::from_fn(|i| self.position[i] + turned[i])
    }

    /// Lowest and highest corner.
    pub fn bounds(&self, size: [i32; 3]) -> ([i32; 3], [i32; 3]) {
        let a = self.world([0; 3]);
        let b = self.world(size.map(|n| n - 1));
        (
            std::array::from_fn(|i| a[i].min(b[i])),
            std::array::from_fn(|i| a[i].max(b[i])),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Boxes from run 53170116238.
    #[test]
    fn mirror_comes_before_the_rotation() {
        let mut piece = Piece {
            template: String::new(),
            rotation: Rotation::Clockwise180,
            mirrored: true,
            position: [16, 55, 208],
            pivot: [5, 0, 4],
        };
        let size = [10, 8, 9];
        assert_eq!(piece.bounds(size), ([26, 55, 208], [35, 62, 216]));
        piece.rotation = Rotation::Clockwise90;
        piece.mirrored = false;
        piece.position = [3328, 62, -2448];
        assert_eq!(piece.bounds(size), ([3329, 62, -2449], [3337, 69, -2440]));
    }
}
