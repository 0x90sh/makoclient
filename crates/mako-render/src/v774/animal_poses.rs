//! How animals of 1.21.11 move their parts beyond a plain walk and look, and how they sit, lie and
//! sleep: read off the parts of the real client's models as it drew them, frame by frame
//! (`record_model` of `1.21.11-model-mobs`, oracle run 52117287179).

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, FRAC_PI_6, PI};

use super::mob_models::MobPose;
use super::passive_models::{Look, PPart};
use crate::player_model::Joint;

pub type Act = fn(&mut Rig<'_>, &MobPose, &Look);

const LIMB_FREQUENCY: f32 = 0.6662;

/// The parts of one model, by name.
pub struct Rig<'a> {
    joints: &'a mut [Joint],
    parts: &'static [PPart],
    baby: bool,
}

impl<'a> Rig<'a> {
    pub(super) fn new(joints: &'a mut [Joint], parts: &'static [PPart], baby: bool) -> Self {
        Self {
            joints,
            parts,
            baby,
        }
    }

    fn with(&mut self, name: &str, act: impl FnOnce(&mut Joint)) {
        if let Some(i) = self.parts.iter().position(|part| part.name == name)
            && let Some(joint) = self.joints.get_mut(i)
        {
            act(joint);
        }
    }

    /// Both parts called `left_<name>` and `right_<name>`; `side` is 1 on the left, -1 on the right.
    fn pair(&mut self, name: &str, mut act: impl FnMut(&mut Joint, f32)) {
        self.with_side("left_", name, |joint| act(joint, 1.0));
        self.with_side("right_", name, |joint| act(joint, -1.0));
    }

    fn with_side(&mut self, side: &str, name: &str, act: impl FnOnce(&mut Joint)) {
        let at = self
            .parts
            .iter()
            .position(|part| part.name.strip_prefix(side) == Some(name));
        if let Some(joint) = at.and_then(|i| self.joints.get_mut(i)) {
            act(joint);
        }
    }

    /// Babies move their parts half as far.
    fn size(&self) -> f32 {
        if self.baby { 0.5 } else { 1.0 }
    }
}

pub fn wolf(rig: &mut Rig<'_>, pose: &MobPose, look: &Look) {
    let size = rig.size();
    let stride = pose.limb_swing * LIMB_FREQUENCY;
    rig.with("tail", |tail| {
        if look.tame {
            tail.angles.x = 1.7279;
        }
        if !look.angry {
            tail.angles.y = stride.cos() * 1.4 * pose.limb_amount;
        }
    });
    if !look.sitting {
        return;
    }
    rig.with("upper_body", |j| {
        j.pivot.y += 2.0 * size;
        j.angles.x = 1.2566;
    });
    rig.with("body", |j| {
        j.pivot.y += 4.0 * size;
        j.pivot.z -= 2.0 * size;
        j.angles.x = FRAC_PI_4;
    });
    rig.with("tail", |j| {
        j.pivot.y += 9.0 * size;
        j.pivot.z -= 2.0 * size;
    });
    rig.pair("hind_leg", |j, _| {
        j.pivot.y += 6.7 * size;
        j.pivot.z -= 5.0 * size;
        j.angles.x = 4.7124;
    });
    rig.pair("front_leg", |j, side| {
        j.pivot.x -= 0.01 * side * size;
        j.pivot.y += size;
        j.angles.x = 5.8119;
    });
}

pub fn cat(rig: &mut Rig<'_>, pose: &MobPose, look: &Look) {
    let size = rig.size();
    if !look.sitting {
        rig.with("tail2", |tail| {
            tail.angles.x += FRAC_PI_4 * pose.limb_swing.cos() * pose.limb_amount;
        });
        return;
    }
    rig.with("body", |j| {
        j.pivot.y -= 4.0 * size;
        j.pivot.z += 5.0 * size;
        j.angles.x = FRAC_PI_4;
    });
    rig.with("head", |j| {
        j.pivot.y -= 3.3 * size;
        j.pivot.z += size;
    });
    rig.with("tail1", |j| {
        j.pivot.y += 8.0 * size;
        j.pivot.z -= 2.0 * size;
        j.angles.x = 1.7279;
    });
    rig.with("tail2", |j| {
        j.pivot.y += 2.0 * size;
        j.pivot.z -= 0.8 * size;
        j.angles.x = 2.6704;
    });
    rig.pair("front_leg", |j, _| {
        j.pivot.y += 2.0 * size;
        j.pivot.z -= 2.0 * size;
        j.angles.x = -0.1571;
    });
    rig.pair("hind_leg", |j, _| {
        j.pivot.y += 3.0 * size;
        j.pivot.z -= 4.0 * size;
        j.angles.x = -FRAC_PI_2;
    });
}

pub fn fox(rig: &mut Rig<'_>, pose: &MobPose, look: &Look) {
    let size = rig.size();
    if look.sleeping {
        rig.with("body", |j| {
            j.pivot.y += 5.0 * size;
            j.angles.z = -FRAC_PI_2;
        });
        rig.with("head", |j| {
            j.pivot.x += 2.0 * size;
            j.pivot.y += 2.99 * size;
            j.angles.x = 0.0;
            j.angles.y = -2.0944;
            j.angles.z = (pose.age * 0.027).cos() / 22.0;
        });
        let (tail, back) = if rig.baby {
            (-2.1817, 2.0)
        } else {
            (-2.618, 0.0)
        };
        rig.with("tail", |j| j.angles.x = tail);
        rig.with("body", |j| j.pivot.z += back);
    } else if look.sitting {
        rig.with("body", |j| {
            j.pivot.y -= 7.0 * size;
            j.pivot.z += 3.0 * size;
            j.angles.x = FRAC_PI_6;
        });
        rig.with("tail", |j| {
            j.pivot.z -= size;
            j.angles.x = FRAC_PI_4;
        });
        let (up, back) = if rig.baby {
            (1.75, -0.375)
        } else {
            (6.5, 2.75)
        };
        rig.with("head", |j| {
            j.pivot.y -= up;
            j.pivot.z += back;
        });
        rig.pair("front_leg", |j, _| j.angles.x = -0.2618);
        rig.pair("hind_leg", |j, _| {
            j.pivot.y += 4.0 * size;
            j.pivot.z -= 0.25 * size;
            j.angles.x = -1.309;
        });
    }
}

pub fn parrot(rig: &mut Rig<'_>, pose: &MobPose, look: &Look) {
    const LEG: f32 = -0.0299;
    let stride = pose.limb_swing * LIMB_FREQUENCY;
    let perched = look.sitting;
    let airborne = !pose.on_ground && !perched;
    let flap = if airborne {
        (pose.age * 1.8).sin() + 1.0
    } else {
        0.0
    };
    let down = if perched { 1.9 } else { flap * 0.3 };
    for name in [
        "head",
        "body",
        "tail",
        "left_wing",
        "right_wing",
        "left_leg",
        "right_leg",
    ] {
        rig.with(name, |j| j.pivot.y += down);
    }
    rig.pair("wing", |j, side| j.angles.z = -side * (0.0873 + flap));
    if perched {
        rig.with("tail", |j| j.angles.x += FRAC_PI_6);
        rig.pair("leg", |j, _| j.angles.x += FRAC_PI_2);
        return;
    }
    rig.with("tail", |j| {
        j.angles.x += stride.cos() * 0.3 * pose.limb_amount;
    });
    rig.pair("leg", |j, side| {
        j.angles.x = LEG + side * stride.cos() * 1.4 * pose.limb_amount;
        if airborne {
            j.angles.x += 0.6981;
        }
    });
}

pub fn horse(rig: &mut Rig<'_>, pose: &MobPose, _: &Look) {
    let amount = pose.limb_amount;
    rig.with("head_parts", |j| {
        let nod = if amount > 0.2 {
            (pose.limb_swing * 0.8).cos() * 0.15 * amount
        } else {
            0.0
        };
        j.angles.x += pose.head_pitch.to_radians() + nod;
        j.angles.y = pose.head_yaw.clamp(-20.0, 20.0).to_radians();
    });
    let size = rig.size();
    rig.with("tail", |j| {
        j.pivot.y += amount * size;
        j.pivot.z += amount * 2.0 * size;
        j.angles.x += amount * 0.75;
    });
}

pub fn snow_golem(rig: &mut Rig<'_>, pose: &MobPose, _: &Look) {
    let turn = pose.head_yaw.to_radians() * 0.25;
    let (sin, cos) = turn.sin_cos();
    rig.with("upper_body", |j| j.angles.y = turn);
    rig.pair("arm", |j, side| {
        j.pivot.x = side * cos * 5.0;
        j.pivot.z = -side * sin * 5.0;
        j.angles.y = turn + if side < 0.0 { PI } else { 0.0 };
    });
}

pub fn turtle(rig: &mut Rig<'_>, pose: &MobPose, _: &Look) {
    let amount = pose.limb_amount;
    let stride = (pose.limb_swing * LIMB_FREQUENCY).cos() * 1.4 * amount;
    rig.pair("front_leg", |j, side| j.angles.x = side * stride);
    if !pose.swim_in_water {
        rig.pair("hind_leg", |j, side| j.angles.x = -side * stride);
        if pose.on_ground {
            // It also swings its flippers forward and back, more than a whole turn at a run.
            let step = (pose.limb_swing * 5.0).cos() * amount;
            rig.pair("front_leg", |j, side| j.angles.y = side * step * 8.0);
            rig.pair("hind_leg", |j, side| j.angles.y = side * step * 3.0);
        }
        return;
    }
    let slow = (pose.limb_swing * LIMB_FREQUENCY * 0.6).cos() * 0.5 * amount;
    rig.pair("hind_leg", |j, side| j.angles.x = -side * slow);
    rig.pair("front_leg", |j, side| j.angles.z = side * slow);
}

pub fn camel(rig: &mut Rig<'_>, _: &MobPose, look: &Look) {
    if !look.sitting {
        return;
    }
    rig.with("body", |j| j.pivot.y += 19.9);
    rig.with("tail", |j| j.angles.x = 0.9599);
    rig.pair("front_leg", |j, side| {
        j.pivot.y += 20.6;
        j.pivot.z += 12.0;
        j.angles.x = -FRAC_PI_2;
        j.angles.y = -side * 0.1745;
    });
    rig.pair("hind_leg", |j, side| {
        j.pivot.x += side;
        j.pivot.y += 20.5;
        j.pivot.z += 5.0;
        j.angles.x = -FRAC_PI_2;
        j.angles.y = -side * 0.2618;
    });
}
