//! The clock and the compass in a slot: their item definitions pick one of 64 (clock) or 32
//! (compass) frames from the time of day or the direction of the world spawn.
//!
//! The frame choice was measured on the real 1.21.11 client (oracle run 50586978229, scenarios
//! `1.21.11-items-dynamic`): the clock frame for 48 times of day, the compass frame for ten
//! spawn positions. The jar's item definitions give the frame counts and the order of the
//! compass frames (`range_dispatch` on `time` and `compass`).

use std::f64::consts::{PI, TAU};
use std::sync::LazyLock;

/// Frames of `item/clock_NN`.
pub const CLOCK_FRAMES: usize = 64;
/// Frames of `item/compass_NN`.
pub const COMPASS_FRAMES: usize = 32;

/// The angle (0 to 1) the clock's needle aims at for `day_time` ticks (the world's time of day).
///
/// It is the sun's angle: 0 at noon round to 1, eased so that it dwells at noon and midnight
/// (the wiki's "celestial angle"). Frame `round(angle * 64)` is what the real client drew at all
/// 48 measured times of day.
pub fn clock_angle(day_time: f64) -> f64 {
    let x = (day_time / 24000.0 - 0.25).rem_euclid(1.0);
    let eased = 0.5 - (PI * x).cos() / 2.0;
    x + (eased - x) / 3.0
}

/// The frame of the clock needle at `angle` (0 to 1).
pub fn clock_frame(angle: f64) -> usize {
    ((angle * CLOCK_FRAMES as f64 + 0.5).floor() as usize) % CLOCK_FRAMES
}

/// The angle (0 to 1) the compass needle aims at, for a player at `player` (x, z) facing `yaw`
/// degrees and a target block at `target` (x, z): 0.5 points straight ahead, 0.25 to the left,
/// 0.75 to the right and 0 straight behind.
pub fn compass_angle(player: (f64, f64), yaw_degrees: f32, target: (i32, i32)) -> f64 {
    let dx = f64::from(target.0) + 0.5 - player.0;
    let dz = f64::from(target.1) + 0.5 - player.1;
    let yaw = f64::from(yaw_degrees).to_radians();
    // Facing south (yaw 0) east is to the left.
    let ahead = -yaw.sin() * dx + yaw.cos() * dz;
    let left = yaw.cos() * dx + yaw.sin() * dz;
    (0.5 - left.atan2(ahead) / TAU).rem_euclid(1.0)
}

/// The frame of the compass needle at `angle` (0 to 1).
pub fn compass_frame(angle: f64) -> usize {
    ((angle * COMPASS_FRAMES as f64 + 0.5).floor() as usize) % COMPASS_FRAMES
}

/// A needle that swings after its target like a damped spring, once per game tick: its speed
/// gains `pull` of the way to the target, then keeps `keep` of itself. Fitted to the real client
/// (oracle run 50590864812: 60 frames, one per tick, after a jump of the time of day and after a
/// quarter turn): the clock with 0.1 and 0.9 matches 59 of 60 frames, the compass with 0.1 and
/// 0.8 matches 54 of 60 (the rest within two frames).
#[derive(Debug, Clone, Copy, Default)]
pub struct Needle {
    angle: f64,
    speed: f64,
    started: bool,
    ticks: f64,
}

/// Spring constants of the clock.
pub const CLOCK_SPRING: (f64, f64) = (0.1, 0.9);
/// Spring constants of the compass.
pub const COMPASS_SPRING: (f64, f64) = (0.1, 0.8);

impl Needle {
    /// Moves the needle towards `target` over `ticks` game ticks (fractions are carried over).
    /// The first call, and a call after [`Self::reset`], puts it on the target.
    pub fn advance(&mut self, ticks: f64, target: f64, (pull, keep): (f64, f64)) -> f64 {
        if !self.started {
            self.started = true;
            self.angle = target;
            self.speed = 0.0;
            self.ticks = 0.0;
        }
        self.ticks += ticks.clamp(0.0, 20.0);
        while self.ticks >= 1.0 {
            self.ticks -= 1.0;
            let delta = (target - self.angle + 0.5).rem_euclid(1.0) - 0.5;
            self.speed = (self.speed + delta * pull) * keep;
            self.angle = (self.angle + self.speed).rem_euclid(1.0);
        }
        self.angle
    }

    /// The needle jumps to its target at the next call (a new dimension).
    pub fn reset(&mut self) {
        self.started = false;
    }
}

/// Reads a `minecraft:compass|lode:<dimension>:<x>:<z>` icon key: the target's dimension and
/// block column.
pub fn parse_lodestone_key(key: &str) -> Option<(&str, i32, i32)> {
    let rest = key.strip_prefix("minecraft:compass|lode:")?;
    let (rest, z) = rest.rsplit_once(':')?;
    let (dimension, x) = rest.rsplit_once(':')?;
    Some((dimension, x.parse().ok()?, z.parse().ok()?))
}

/// Lodestone compasses followed at a time; one not looked at for a while makes room.
const MAX_LODESTONES: usize = 64;
/// Ticks a lodestone's needle is kept without being drawn.
const LODESTONE_TICKS: f64 = 100.0;

/// Where the player stands and what the dials follow there.
#[derive(Debug, Clone, Copy)]
pub struct DialView<'a> {
    pub dimension: &'a str,
    /// x and z.
    pub player: (f64, f64),
    pub yaw: f32,
    pub day_time: f64,
    /// The world spawn and the place of the last death, by dimension and block column.
    pub spawn: Option<(&'a str, i32, i32)>,
    pub death: Option<(&'a str, i32, i32)>,
}

impl DialView<'_> {
    fn towards(&self, target: Option<(&str, i32, i32)>) -> Option<f64> {
        target
            .filter(|(dimension, ..)| *dimension == self.dimension)
            .map(|(_, x, z)| compass_angle(self.player, self.yaw, (x, z)))
    }
}

struct Lodestone {
    dimension: String,
    at: (i32, i32),
    needle: Needle,
    idle: f64,
}

/// A dial's item and the frame it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dial {
    item: &'static str,
    frame: usize,
}

impl Dial {
    /// The texture, as the icon key and texture id.
    pub fn texture(self) -> String {
        format!("item/{}_{:02}", self.item, self.frame)
    }

    /// The item model of the frame, for the hand and the world.
    pub fn model(self) -> &'static str {
        let names = models(self.item);
        &names[self.frame % names.len()]
    }
}

/// The names of the models of `item`'s frames.
fn models(item: &str) -> &'static [String] {
    static NAMES: LazyLock<[Vec<String>; 3]> = LazyLock::new(|| {
        [
            (CLOCK, CLOCK_FRAMES),
            (COMPASS, COMPASS_FRAMES),
            (RECOVERY, COMPASS_FRAMES),
        ]
        .map(|(item, frames)| {
            (0..frames)
                .map(|frame| format!("minecraft:{item}_{frame:02}"))
                .collect()
        })
    });
    &NAMES[match item {
        CLOCK => 0,
        COMPASS => 1,
        _ => 2,
    }]
}

/// The models of all frames of the dial that `name` ([`Dial::model`]) is one frame of.
pub fn sibling_models(name: &str) -> &'static [String] {
    match frame_of(name) {
        Some((item, _)) => models(item),
        None => &[],
    }
}

const CLOCK: &str = "clock";
const COMPASS: &str = "compass";
const RECOVERY: &str = "recovery_compass";

/// The needles of the clock and of every compass, moved once a frame.
#[derive(Default)]
pub struct Dials {
    clock: Needle,
    compass: Needle,
    recovery: Needle,
    /// A compass with nothing to point at: its needle swings after a new random direction every
    /// tick (60 frames of a recovery compass without a death, oracle run 52136582654).
    lost: Needle,
    lost_ticks: f64,
    seed: u64,
    shown: [Option<usize>; 3],
    lodestones: Vec<Lodestone>,
    now: Option<f32>,
}

/// The model file of a [`Dial::model`], `None` for any other item.
pub fn frame_model(name: &str) -> Option<String> {
    let (item, frame) = frame_of(name)?;
    Some(format!("item/{item}_{frame}"))
}

/// Whether the item's picture depends on the time or on a place.
pub fn is_dial(name: &str) -> bool {
    name.strip_prefix("minecraft:")
        .is_some_and(|item| [CLOCK, COMPASS, RECOVERY].contains(&item))
}

fn frame_of(name: &str) -> Option<(&str, &str)> {
    let (item, frame) = name.strip_prefix("minecraft:")?.rsplit_once('_')?;
    ([CLOCK, COMPASS, RECOVERY].contains(&item) && frame.parse::<usize>().is_ok())
        .then_some((item, frame))
}

/// The clocks and compasses of the world: in frames, on the ground, in the hands of others. All clocks
/// swing as the one in a slot does. The needle of a compass jumps to its target, for one who looks at
/// the item (`1.21.11-shots-dials`, oracle run 52340442486).
#[derive(Debug, Default)]
pub struct WorldDials {
    dimension: String,
    spawn: Option<(i32, i32)>,
    death: Option<(i32, i32)>,
    clock: usize,
    lost: usize,
}

impl WorldDials {
    pub fn update(&mut self, dials: &Dials, view: &DialView<'_>) {
        if self.dimension != view.dimension {
            self.dimension = view.dimension.to_string();
        }
        let here = |target: Option<(&str, i32, i32)>| {
            target
                .filter(|(dimension, ..)| *dimension == view.dimension)
                .map(|(_, x, z)| (x, z))
        };
        self.spawn = here(view.spawn);
        self.death = here(view.death);
        self.clock = dials.shown[0].unwrap_or(0);
        self.lost = compass_frame(dials.lost.angle);
    }

    /// The model of `item`, if it is a dial, for one who stands at `reader` (x, z) and looks along the
    /// yaw there. `bound`: the lodestone of a compass that has one, `None` inside when it is gone.
    pub fn model<'a>(
        &self,
        item: &str,
        bound: impl FnOnce() -> Option<Option<(&'a str, i32, i32)>>,
        (reader, yaw): ((f64, f64), f32),
    ) -> Option<&'static str> {
        let towards = |target: Option<(i32, i32)>| {
            target.map(|target| compass_frame(compass_angle(reader, yaw, target)))
        };
        let (item, frame) = match item.strip_prefix("minecraft:")? {
            CLOCK => (CLOCK, self.clock),
            COMPASS => {
                let frame = match bound() {
                    Some(target) => towards(
                        target
                            .filter(|(dimension, ..)| *dimension == self.dimension)
                            .map(|(_, x, z)| (x, z)),
                    )
                    .unwrap_or(self.lost),
                    None => towards(self.spawn).unwrap_or(NO_SPAWN),
                };
                (COMPASS, frame)
            }
            RECOVERY => (RECOVERY, towards(self.death).unwrap_or(self.lost)),
            _ => return None,
        };
        Some(Dial { item, frame }.model())
    }
}

/// What a compass shows in a dimension without a spawn (80 ticks in the Nether and the End, oracle run
/// 50613421111).
const NO_SPAWN: usize = 8;

impl Dials {
    /// The dials as of `now`, in the player's ticks.
    pub fn advance_to(&mut self, now: f32, view: &DialView<'_>) {
        let before = self.now.replace(now).unwrap_or(now);
        self.advance(f64::from(now - before), view);
    }

    pub fn advance(&mut self, ticks: f64, view: &DialView<'_>) {
        let ticks = ticks.clamp(0.0, 20.0);
        self.shown[0] = Some(if view.dimension == "minecraft:overworld" {
            let target = clock_angle(view.day_time.rem_euclid(24000.0));
            clock_frame(self.clock.advance(ticks, target, CLOCK_SPRING))
        } else {
            // Measured (run 50613421111, 80 ticks in the Nether and the End): frame 0.
            self.clock.reset();
            0
        });
        self.shown[1] = Some(match view.towards(view.spawn) {
            Some(target) => compass_frame(self.compass.advance(ticks, target, COMPASS_SPRING)),
            None => {
                self.compass.reset();
                NO_SPAWN
            }
        });
        self.lost_ticks += ticks;
        while self.lost_ticks >= 1.0 {
            self.lost_ticks -= 1.0;
            let target = self.random();
            self.lost.advance(1.0, target, COMPASS_SPRING);
        }
        self.shown[2] = Some(match view.towards(view.death) {
            Some(target) => compass_frame(self.recovery.advance(ticks, target, COMPASS_SPRING)),
            None => {
                self.recovery.reset();
                compass_frame(self.lost.angle)
            }
        });
        for lodestone in &mut self.lodestones {
            lodestone.idle += ticks;
            let (x, z) = lodestone.at;
            if let Some(target) = view.towards(Some((&lodestone.dimension, x, z))) {
                lodestone.needle.advance(ticks, target, COMPASS_SPRING);
            }
        }
        self.lodestones
            .retain(|lodestone| lodestone.idle < LODESTONE_TICKS);
    }

    fn random(&mut self) -> f64 {
        // Xorshift; the needle only has to look aimless.
        let mut x = self.seed | 1;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.seed = x;
        (x >> 11) as f64 / (1u64 << 53) as f64
    }

    /// What `item` shows, or `None` when it is no dial.
    pub fn dial(&self, item: &str) -> Option<Dial> {
        let (item, slot) = match item.strip_prefix("minecraft:")? {
            CLOCK => (CLOCK, 0),
            COMPASS => (COMPASS, 1),
            RECOVERY => (RECOVERY, 2),
            _ => return None,
        };
        let frame = self.shown[slot]?;
        Some(Dial { item, frame })
    }

    /// What a compass bound to the block column `at` of `dimension` shows. In another dimension
    /// its needle is lost.
    pub fn lodestone(&mut self, view: &DialView<'_>, dimension: &str, at: (i32, i32)) -> Dial {
        let Some(target) = view.towards(Some((dimension, at.0, at.1))) else {
            return Dial {
                item: COMPASS,
                frame: compass_frame(self.lost.angle),
            };
        };
        let known = self
            .lodestones
            .iter_mut()
            .find(|known| known.at == at && known.dimension == dimension);
        let angle = if let Some(known) = known {
            known.idle = 0.0;
            known.needle.advance(0.0, target, COMPASS_SPRING)
        } else {
            if self.lodestones.len() < MAX_LODESTONES {
                let mut needle = Needle::default();
                needle.advance(0.0, target, COMPASS_SPRING);
                self.lodestones.push(Lodestone {
                    dimension: dimension.to_string(),
                    at,
                    needle,
                    idle: 0.0,
                });
            }
            target
        };
        Dial {
            item: COMPASS,
            frame: compass_frame(angle),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The clock frames the real client drew at these times of day (measured).
    const CLOCK: [(i64, usize); 25] = [
        (0, 50),
        (500, 52),
        (1000, 53),
        (2000, 55),
        (3000, 58),
        (4000, 60),
        (5000, 62),
        (6000, 0),
        (7000, 2),
        (8000, 4),
        (9000, 6),
        (10000, 9),
        (11000, 11),
        (12000, 14),
        (13000, 17),
        (14000, 20),
        (15000, 23),
        (16000, 26),
        (17000, 29),
        (18000, 32),
        (19000, 35),
        (20000, 38),
        (21000, 41),
        (22000, 44),
        (23500, 49),
    ];

    #[test]
    fn the_clock_matches_the_real_client() {
        for (time, frame) in CLOCK {
            assert_eq!(clock_frame(clock_angle(time as f64)), frame, "time {time}");
        }
    }

    #[test]
    fn the_compass_points_at_the_spawn() {
        // Player at 0.5, 0.5 facing south; spawn blocks as in the real run.
        let at = |x, z| compass_frame(compass_angle((0.5, 0.5), 0.0, (x, z)));
        assert_eq!(at(0, 20), 16);
        assert_eq!(at(20, 20), 12);
        assert_eq!(at(20, 0), 8);
        assert_eq!(at(20, -20), 4);
        assert_eq!(at(0, -20), 0);
        assert_eq!(at(-20, 20), 20);
        assert_eq!(at(3, 3), 12);
        // Turning to face the spawn points the needle ahead again.
        let turned = |yaw, x, z| compass_frame(compass_angle((0.5, 0.5), yaw, (x, z)));
        assert_eq!(turned(-90.0, 20, 0), 16);
        assert_eq!(turned(90.0, -20, 0), 16);
        // Spawn to the south, measured at these yaws of the player.
        assert_eq!(turned(90.0, 0, 20), 8);
        assert_eq!(turned(-180.0, 0, 20), 0);
        assert_eq!(turned(45.0, 0, 20), 12);
        assert_eq!(turned(-45.0, 0, 20), 20);
        assert_eq!(turned(135.0, 0, 20), 4);
    }

    /// The needle frames the real client showed in the ticks after the time jumped from 0 to
    /// 12000 (frame at tick 3 onwards), compared at some ticks.
    #[test]
    fn the_clock_needle_swings_like_the_real_one() {
        let mut needle = Needle::default();
        needle.advance(1.0, clock_angle(0.0), CLOCK_SPRING);
        let target = clock_angle(12000.0);
        let mut frames = Vec::new();
        for _ in 0..60 {
            let angle = needle.advance(1.0, target, CLOCK_SPRING);
            frames.push(clock_frame(angle));
        }
        // Real run (three ticks after the jump): 53, 57, 63, 6, 12, 19, 24, 27, 30, 30, 29 ...,
        // an overshoot to 19 and a rest around 14.
        assert_eq!(&frames[..8], &[53, 57, 63, 6, 12, 19, 24, 27]);
        assert!(frames[8..11].iter().all(|f| (27..=30).contains(f)));
        assert!(frames[52..].iter().all(|f| (13..=16).contains(f)));
    }

    #[test]
    fn a_needle_takes_the_short_way_round() {
        let mut needle = Needle::default();
        needle.advance(1.0, 0.95, COMPASS_SPRING);
        let mut last = needle.advance(1.0, 0.05, COMPASS_SPRING);
        // Moving forward across 1.0 to 0.05 rather than all the way back.
        assert!(last > 0.95 || last < 0.2);
        for _ in 0..200 {
            last = needle.advance(1.0, 0.05, COMPASS_SPRING);
        }
        assert!((last - 0.05).abs() < 1e-3, "{last}");
    }

    #[test]
    fn lodestone_keys_parse() {
        assert_eq!(
            parse_lodestone_key("minecraft:compass|lode:minecraft:overworld:-20:7"),
            Some(("minecraft:overworld", -20, 7))
        );
        assert_eq!(parse_lodestone_key("minecraft:compass"), None);
    }

    fn view<'a>(yaw: f32, death: Option<(&'a str, i32, i32)>) -> DialView<'a> {
        DialView {
            dimension: "minecraft:overworld",
            player: (0.5, 8.5),
            yaw,
            day_time: 6000.0,
            spawn: Some(("minecraft:overworld", 0, 8)),
            death,
        }
    }

    #[test]
    fn dials_name_their_textures_and_models() {
        let mut dials = Dials::default();
        assert_eq!(dials.dial("minecraft:clock"), None);
        dials.advance(1.0, &view(0.0, None));
        let clock = dials.dial("minecraft:clock").unwrap();
        assert_eq!(clock.texture(), "item/clock_00");
        assert_eq!(clock.model(), "minecraft:clock_00");
        assert_eq!(dials.dial("minecraft:stone"), None);
        assert_eq!(dials.dial("clock"), None);
    }

    /// Oracle run 52136582654: the player died at 0.5, 0.5, stood 8 blocks south of it facing
    /// south (frame 0), then 3 blocks further east (frame 30).
    #[test]
    fn the_recovery_compass_points_at_the_last_death() {
        let death = Some(("minecraft:overworld", 0, 0));
        let shown = |player| {
            let mut dials = Dials::default();
            let view = DialView {
                player,
                ..view(0.0, death)
            };
            dials.advance(1.0, &view);
            dials.dial("minecraft:recovery_compass").unwrap().frame
        };
        assert_eq!(shown((0.5, 8.5)), 0);
        assert_eq!(shown((3.5, 8.5)), 30);
    }

    /// The same run: without a death the needle wandered over 24 of the 32 frames in 60 ticks and
    /// moved at most two frames a tick.
    #[test]
    fn a_lost_needle_wanders() {
        let mut dials = Dials::default();
        let mut frames = Vec::new();
        for _ in 0..2000 {
            dials.advance(1.0, &view(0.0, Some(("minecraft:the_nether", 0, 0))));
            frames.push(dials.dial("minecraft:recovery_compass").unwrap().frame);
        }
        let step = |pair: &[usize]| {
            let moved = pair[0].abs_diff(pair[1]);
            moved.min(COMPASS_FRAMES - moved)
        };
        let largest = frames.windows(2).map(step).max().unwrap();
        assert!((2..=5).contains(&largest), "{largest}");
        assert!((0..COMPASS_FRAMES).all(|frame| frames.contains(&frame)));
    }

    #[test]
    fn the_hand_loads_the_frames_of_the_dials() {
        let model = Dial {
            item: RECOVERY,
            frame: 7,
        }
        .model();
        assert_eq!(
            frame_model(model).as_deref(),
            Some("item/recovery_compass_07")
        );
        assert_eq!(frame_model("minecraft:bow_pulling_0"), None);
        assert_eq!(frame_model("minecraft:clock"), None);
    }

    /// The frames of every tick after a turn from yaw 0 to 90 and to 135 in the real client (oracle
    /// run 52139258582, `lodestone_turn` and `recovery_turn`; one picture there was taken twice).
    #[test]
    fn the_needles_swing_like_the_real_ones() {
        let place = |yaw, player, death| DialView {
            player,
            ..view(yaw, death)
        };
        let world = "minecraft:overworld";
        let at = (20, 0);
        let mut dials = Dials::default();
        let start = place(0.0, (0.5, 0.5), None);
        dials.advance(1.0, &start);
        assert_eq!(dials.lodestone(&start, world, at).frame, 8);
        let turned = place(90.0, (0.5, 0.5), None);
        let lodestone: Vec<usize> = (0..25)
            .map(|_| {
                dials.advance(1.0, &turned);
                dials.lodestone(&turned, world, at).frame
            })
            .collect();
        assert_eq!(
            lodestone,
            [
                7, 6, 5, 3, 2, 1, 31, 31, 30, 30, 30, 30, 30, 30, 31, 31, 0, 0, 0, 1, 1, 1, 1, 1, 0
            ]
        );
        let death = Some((world, 0, 0));
        let mut dials = Dials::default();
        dials.advance(1.0, &place(0.0, (0.5, 8.5), death));
        let recovery: Vec<usize> = (0..23)
            .map(|_| {
                dials.advance(1.0, &place(135.0, (0.5, 8.5), death));
                dials.dial("minecraft:recovery_compass").unwrap().frame
            })
            .collect();
        assert_eq!(
            recovery,
            [
                31, 29, 27, 25, 23, 21, 19, 18, 17, 17, 17, 17, 17, 18, 18, 19, 20, 20, 20, 21, 21,
                21, 21
            ]
        );
    }

    #[test]
    fn a_lodestone_compass_swings_to_its_block_and_is_lost_elsewhere() {
        let mut dials = Dials::default();
        let south = view(0.0, None);
        let at = (20, 8);
        dials.advance(1.0, &south);
        let first = dials.lodestone(&south, "minecraft:overworld", at);
        assert_eq!(first.texture(), "item/compass_08");
        let turned = view(-90.0, None);
        dials.advance(1.0, &turned);
        let moving = dials.lodestone(&turned, "minecraft:overworld", at).frame;
        assert!(moving > 8 && moving < 16, "{moving}");
        for _ in 0..200 {
            dials.advance(1.0, &turned);
            dials.lodestone(&turned, "minecraft:overworld", at);
        }
        assert_eq!(
            dials.lodestone(&turned, "minecraft:overworld", at).frame,
            16
        );
        dials.lodestone(&turned, "minecraft:the_nether", at);
        assert_eq!(dials.lodestones.len(), 1);
        for x in 0..200 {
            dials.lodestone(&turned, "minecraft:overworld", (x, 0));
        }
        assert_eq!(dials.lodestones.len(), MAX_LODESTONES);
        for _ in 0..200 {
            dials.advance(1.0, &turned);
        }
        assert!(dials.lodestones.is_empty());
    }
}
