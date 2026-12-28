//! How the real 1.21.11 client makes babies out of the grown models: every part is moved, then made
//! smaller, by the group it belongs to. Read off the recorded models of `1.21.11-model-mobs`
//! (`a4_baby`, `c3_water_baby`, oracle run 52117287179).

use glam::Vec3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Group {
    pub scale: [f32; 3],
    /// Added to the part's place before the scale, in pixels.
    pub shift: [f32; 3],
}

const fn group(scale: f32, shift: [f32; 3]) -> Group {
    Group {
        scale: [scale; 3],
        shift,
    }
}

const SAME: Group = group(1.0, [0.0; 3]);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Young {
    /// The scale of the whole baby, in place of the grown model's.
    pub whole: f32,
    pub head: Group,
    pub body: Group,
    pub rest: Group,
}

impl Young {
    const fn new(whole: f32, head: Group, body: Group) -> Self {
        Self {
            whole,
            head,
            body,
            rest: body,
        }
    }

    /// The grown model made smaller as a whole.
    const fn even(whole: f32) -> Self {
        Self::new(whole, SAME, SAME)
    }

    pub(super) fn group(&self, name: &str, head: bool) -> &Group {
        match name {
            _ if head => &self.head,
            "body" | "saddle" => &self.body,
            _ => &self.rest,
        }
    }
}

impl Group {
    pub fn place(&self, pivot: Vec3) -> Vec3 {
        (pivot + Vec3::from(self.shift)) * Vec3::from(self.scale)
    }
}

const HALF: Group = group(0.5, [0.0, 24.0, 0.0]);

const fn feline(whole: f32) -> Young {
    Young::new(whole, group(0.75, [0.0, 10.0, 4.0]), HALF)
}

const fn equine(whole: f32) -> Young {
    Young::new(
        whole,
        group(0.55, [0.0, 16.2, 1.36]),
        group(0.5, [0.0, 20.0, 0.0]),
    )
}

pub static CAT: Young = feline(0.8);
pub static OCELOT: Young = feline(1.0);
pub static RABBIT: Young = Young::new(
    1.0,
    group(0.566_04, [0.0, 22.0, 2.0]),
    group(0.4, [0.0, 36.0, 0.0]),
);
pub static FOX: Young = Young::new(1.0, group(0.75, [0.0, 8.0, 3.35]), HALF);
pub static WOLF: Young = Young::new(1.0, group(1.0, [0.0, 5.0, 2.0]), HALF);
pub static HORSE: Young = equine(1.1);
pub static DONKEY: Young = equine(0.87);
pub static MULE: Young = equine(0.92);
pub static UNDEAD_HORSE: Young = equine(1.0);
pub static LLAMA: Young = Young {
    whole: 1.0,
    head: Group {
        scale: [0.7143, 0.6494, 0.7937],
        shift: [0.0, 21.0, 3.52],
    },
    body: Group {
        scale: [0.625, 0.4545, 0.4545],
        shift: [0.0, 33.0, 0.0],
    },
    rest: Group {
        scale: [0.4545, 0.4132, 0.4545],
        shift: [0.0, 33.0, 0.0],
    },
};
pub static POLAR_BEAR: Young = Young::new(1.2, group(0.6667, [0.0, 16.0, 4.0]), HALF);
pub static PANDA: Young = Young::new(
    1.0,
    group(0.5556, [0.0, 23.0, 4.8]),
    group(0.3333, [0.0, 49.0, 0.0]),
);
pub static GOAT: Young = Young::new(1.0, group(0.6, [0.0, 19.0, 1.0]), HALF);
pub static MOOSHROOM: Young = Young::new(1.0, group(1.0, [0.0, 8.0, 6.0]), HALF);
pub static COW: Young = Young::new(1.0, group(1.0, [0.0, 8.0, 6.0]), HALF);
pub static SHEEP: Young = Young::new(1.0, group(1.0, [0.0, 8.0, 4.0]), HALF);
pub static CHICKEN: Young = Young::new(
    1.0,
    group(1.0, [0.0, 5.0, 2.0]),
    group(0.5025, [0.0, 24.0, 0.0]),
);
pub static PIG: Young = Young::new(1.0, group(1.0, [0.0, 4.0, 4.0]), HALF);
pub static TURTLE: Young = Young::new(
    1.0,
    group(0.166_67, [0.0, 120.0, 0.0]),
    group(0.166_67, [0.0, 120.0, 0.0]),
);
pub static CAMEL: Young = Young::even(0.45);
pub static ARMADILLO: Young = Young::even(0.6);
/// Its head hangs from its body and grows there (`1.21.11-model-animals/06_walks`, oracle run
/// 52182148409).
pub static SNIFFER: Young = Young::new(0.5, group(1.2, [0.0, -1.9167, 4.08]), SAME);
