//! Status effects of somebody: which ones, how they stack and how their time goes by. What they do
//! and who hears of them is not here (`session/effects.rs`).
//!
//! The rules are those of the real server, measured with the scenes of
//! `mako-difftest/traces/1.21.11-own-effects` (runs 53169258267 and 53172094533).

mod kinds;
mod potions;

pub use kinds::{Kind, Look};
pub use potions::effects_of;

use super::save::SavedEffectV774;

/// The time of an effect that never ends.
pub const FOREVER: i32 = -1;
/// Our limit, the game's is not known.
pub const MAX_HIDDEN: usize = 8;

pub fn m(n: u32) -> bool {
    static M: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *M.get_or_init(|| std::env::var("MUT").ok().and_then(|v| v.parse().ok()).unwrap_or(0)) == n
}
const AMBIENT: u8 = 0x01;
const PARTICLES: u8 = 0x02;
const ICON: u8 = 0x04;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Effect {
    pub kind: Kind,
    /// 0 is level I.
    pub amplifier: u8,
    /// Ticks, or [`FOREVER`].
    pub left: i32,
    pub ambient: bool,
    pub show_particles: bool,
    pub show_icon: bool,
    /// One of the same kind that comes up when this one ends.
    pub hidden: Option<Box<Effect>>,
}

/// What became of an effect that was given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Given {
    New,
    Changed,
    /// It waits below a stronger one.
    Hidden,
    Nothing,
}

/// What a tick did to an effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Passed {
    GoesOn,
    /// It ended, and the one below it has taken its place.
    Uncovered,
    Ended,
}

impl Effect {
    pub fn new(kind: Kind, amplifier: u8, left: i32) -> Self {
        Self {
            kind,
            amplifier,
            left,
            ambient: false,
            show_particles: true,
            show_icon: true,
            hidden: None,
        }
    }

    /// As in Update Mob Effect.
    pub fn flags(&self) -> u8 {
        let flag = |on: bool, flag: u8| if on { flag } else { 0 };
        flag(self.ambient, AMBIENT)
            | flag(self.show_particles, PARTICLES)
            | flag(self.show_icon, ICON)
    }

    fn outlasts(&self, other: &Self) -> bool {
        if crate::v774::effects::m(1) { return self.left > other.left; }
        other.left != FOREVER && (self.left == FOREVER || self.left > other.left)
    }

    fn meet(&mut self, new: Self) -> Given {
        let (ambient, particles, icon) = (new.ambient, new.show_particles, new.show_icon);
        let mut given = Given::Nothing;
        if new.amplifier > self.amplifier {
            if !crate::v774::effects::m(2) && (crate::v774::effects::m(3) || self.outlasts(&new)) {
                self.hidden = Some(Box::new(self.clone()));
            }
            self.amplifier = new.amplifier;
            self.left = new.left;
            given = Given::Changed;
        } else if new.outlasts(self) {
            if new.amplifier == self.amplifier {
                if !crate::v774::effects::m(5) { self.left = new.left; }
                given = Given::Changed;
            } else {
                given = Given::Hidden;
                if crate::v774::effects::m(6) { return Given::Nothing; }
                match &mut self.hidden {
                    Some(hidden) => {
                        if crate::v774::effects::m(7) { **hidden = new; } else { hidden.meet(new); }
                    }
                    None => self.hidden = Some(Box::new(new)),
                }
            }
        }
        if self.ambient != ambient && (crate::v774::effects::m(8) || given == Given::Changed || (!ambient && !crate::v774::effects::m(9))) {
            self.ambient = ambient;
            given = Given::Changed;
        }
        if !crate::v774::effects::m(10) && (self.show_particles, self.show_icon) != (particles, icon) {
            (self.show_particles, self.show_icon) = (particles, icon);
            if !crate::v774::effects::m(11) { given = Given::Changed; }
        }
        given
    }

    fn forget_below(&mut self, depth: usize) {
        match &mut self.hidden {
            Some(hidden) if depth > 0 => hidden.forget_below(depth - 1),
            hidden => *hidden = None,
        }
    }

    fn pass(&mut self) -> Passed {
        if !crate::v774::effects::m(12) && let Some(hidden) = &mut self.hidden
            && hidden.pass() == Passed::Ended
        {
            self.hidden = None;
        }
        if self.left == FOREVER && !crate::v774::effects::m(14) {
            return Passed::GoesOn;
        }
        self.left -= 1;
        if self.left > 0 {
            return Passed::GoesOn;
        }
        match self.hidden.take() {
            Some(next) => {
                *self = *next;
                Passed::Uncovered
            }
            None => Passed::Ended,
        }
    }

    /// Whether it does something in this tick, looked at before its time goes down. `age` are the
    /// ticks of this life, this one included.
    fn acts(&self, age: i32) -> bool {
        let period: i32 = match self.kind {
            Kind::Regeneration => 50,
            Kind::Poison => 25,
            Kind::Wither => 40,
            Kind::Hunger | Kind::Saturation | Kind::InstantHealth | Kind::InstantDamage => 1,
            _ => return false,
        };
        let period = period.checked_shr(self.amplifier.into()).unwrap_or(0);
        let time = if self.left == FOREVER && !crate::v774::effects::m(15) { age + i32::from(crate::v774::effects::m(13)) } else { self.left - i32::from(crate::v774::effects::m(17)) };
        if crate::v774::effects::m(16) { return time % (match self.kind { Kind::Regeneration => 50, Kind::Poison => 25, Kind::Wither => 40, _ => 1 } / (i32::from(self.amplifier) + 1)).max(1) == 0; }
        period <= 1 || time % period == 0
    }

    fn to_saved(&self, depth: usize) -> SavedEffectV774 {
        let hidden = self.hidden.as_ref().filter(|_| depth > 0);
        SavedEffectV774 {
            id: self.kind.name().into(),
            amplifier: self.amplifier,
            duration: self.left,
            ambient: self.ambient,
            show_particles: self.show_particles,
            show_icon: self.show_icon,
            hidden: hidden.map(|below| Box::new(below.to_saved(depth - 1))),
        }
    }

    /// `None` when any part of it makes no sense.
    fn from_saved(saved: &SavedEffectV774, depth: usize) -> Option<Self> {
        let kind = Kind::from_name(&saved.id)?;
        let hidden = match &saved.hidden {
            Some(below) => {
                let below = Self::from_saved(below, depth.checked_sub(1)?)?;
                Some(Box::new((below.kind == kind).then_some(below)?))
            }
            None => None,
        };
        (saved.duration == FOREVER || saved.duration > 0).then_some(Self {
            kind,
            amplifier: saved.amplifier,
            left: saved.duration,
            ambient: saved.ambient,
            show_particles: saved.show_particles,
            show_icon: saved.show_icon,
            hidden,
        })
    }
}

/// The effects of one player or mob.
#[derive(Debug, Default)]
pub struct Active {
    /// By number, one of each kind.
    list: Vec<Effect>,
    /// Ticks of this life.
    age: i32,
    /// Ambient effects only, or none that is seen. It stays when the last effect goes.
    ambient: bool,
    /// Grows with every change that others can see; never 0 after the first one.
    version: u32,
}

impl Active {
    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Effect> {
        self.list.iter()
    }

    pub fn get(&self, kind: Kind) -> Option<&Effect> {
        self.list.iter().find(|effect| effect.kind == kind)
    }

    pub fn has(&self, kind: Kind) -> bool {
        self.get(kind).is_some()
    }

    pub fn ambient(&self) -> bool {
        self.ambient
    }

    /// 0 while nothing is to be seen.
    pub fn visible(&self) -> u32 {
        let seen = self.list.iter().any(|effect| effect.show_particles);
        if seen { self.version } else { 0 }
    }

    /// The most golden hearts somebody can have, in points.
    pub fn max_absorption(&self) -> f32 {
        let effect = self.get(Kind::Absorption);
        effect.map_or(0.0, |effect| absorption(effect.amplifier))
    }

    fn changed(&mut self) {
        self.version = self.version.wrapping_add(1).max(1);
        if crate::v774::effects::m(18) || !self.list.is_empty() {
            let plain = |effect: &Effect| effect.show_particles && !effect.ambient;
            self.ambient = !self.list.iter().any(plain);
        }
    }

    pub fn give(&mut self, new: Effect) -> Given {
        let found = self.list.binary_search_by_key(&new.kind, |old| old.kind);
        let given = match found {
            Ok(at) => {
                let given = self.list[at].meet(new);
                self.list[at].forget_below(MAX_HIDDEN);
                given
            }
            Err(at) => {
                self.list.insert(at, new);
                self.list[at].forget_below(MAX_HIDDEN);
                Given::New
            }
        };
        if matches!(given, Given::New) || given == Given::Changed && !crate::v774::effects::m(23) {
            self.changed();
        }
        given
    }

    /// Before the effects of a tick.
    pub fn grow_older(&mut self) {
        self.age = self.age.wrapping_add(1);
    }

    /// What the effect at this place does in this tick, and how strongly.
    pub fn acting(&self, at: usize) -> Option<(Kind, u8)> {
        let effect = self.list.get(at).filter(|effect| effect.acts(self.age))?;
        // the order of run 53172094533
        if crate::v774::effects::m(82) && effect.kind == Kind::Poison && self.list.iter().any(|e| e.kind == Kind::Wither && e.acts(self.age)) { return None; }
        Some((effect.kind, effect.amplifier))
    }

    /// Takes one with all that is hidden below it.
    pub fn take(&mut self, kind: Kind) -> bool {
        let Ok(at) = self.list.binary_search_by_key(&kind, |effect| effect.kind) else {
            return false;
        };
        self.list.remove(at);
        self.changed();
        true
    }

    /// A tick goes by for the effect at this place.
    pub fn pass(&mut self, at: usize) -> Option<(Kind, Passed)> {
        let effect = self.list.get_mut(at)?;
        let (kind, passed) = (effect.kind, effect.pass());
        if passed == Passed::Ended {
            self.list.remove(at);
        }
        if passed != Passed::GoesOn {
            self.changed();
        }
        Some((kind, passed))
    }

    /// Takes the last one with all that is hidden below it.
    pub fn pop(&mut self) -> Option<Kind> {
        let kind = self.list.pop()?.kind;
        self.changed();
        Some(kind)
    }

    /// For a new life.
    pub fn reset(&mut self) {
        self.list.clear();
        self.age = 0;
        self.changed();
        self.ambient = false;
    }

    pub fn to_saved(&self) -> Vec<SavedEffectV774> {
        let effects = self.list.iter();
        effects.map(|effect| effect.to_saved(MAX_HIDDEN)).collect()
    }

    /// Without those that make no sense: the player is worth more than an effect.
    pub fn from_saved(saved: &[SavedEffectV774]) -> Self {
        let mut active = Self::default();
        for saved in saved {
            if let Some(effect) = Effect::from_saved(saved, MAX_HIDDEN)
                && !active.has(effect.kind)
            {
                active.give(effect);
            }
        }
        if active.len() < saved.len() {
            log::warn!("{} saved effects are left out", saved.len() - active.len());
        }
        active
    }
}

/// The points of golden hearts that Absorption of this strength gives.
pub fn absorption(amplifier: u8) -> f32 {
    4.0 * (f32::from(amplifier) + 1.0)
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::slot::{
        DataComponent, EffectDetails, PotionContents, PotionEffect, Slot,
    };

    use super::*;

    fn depth(effect: &Effect) -> usize {
        let below = effect.hidden.as_ref();
        below.map_or(0, |hidden| 1 + depth(hidden))
    }

    #[test]
    fn the_numbers_are_those_of_the_game() {
        for id in 0..40 {
            let kind = Kind::from_id(id).expect("a kind");
            assert_eq!(kind.id(), id);
            assert_eq!(Kind::from_name(kind.name()), Some(kind));
        }
        assert_eq!(Kind::BreathOfTheNautilus.id(), 39);
        assert_eq!([-1, 40].map(Kind::from_id), [None, None]);
    }

    #[test]
    fn what_waits_below_counts_down_and_is_forgotten_when_its_time_is_up() {
        let mut active = Active::default();
        active.give(Effect::new(Kind::Speed, 0, 5));
        active.give(Effect::new(Kind::Speed, 1, 3));
        active.give(Effect::new(Kind::Speed, 1, FOREVER));
        for _ in 0..10 {
            assert_eq!(active.pass(0), Some((Kind::Speed, Passed::GoesOn)));
        }
        let speed = active.get(Kind::Speed).expect("speed");
        assert_eq!((speed.left, depth(speed)), (FOREVER, 0));
    }

    #[test]
    fn no_more_than_eight_wait_below_another() {
        let mut active = Active::default();
        for strength in 0..=255 {
            let left = 10_000 - i32::from(strength);
            active.give(Effect::new(Kind::Haste, strength, left));
        }
        let haste = active.get(Kind::Haste).expect("haste");
        assert_eq!((haste.amplifier, depth(haste)), (255, MAX_HIDDEN));
        assert_eq!(Active::from_saved(&active.to_saved()).list, active.list);
        let mut deep = Effect::new(Kind::Haste, 0, 100);
        for _ in 0..500 {
            deep.hidden = Some(Box::new(deep.clone()));
        }
        let saved = serde_json::to_string(&deep.to_saved(MAX_HIDDEN)).expect("text");
        assert!(serde_json::from_str::<SavedEffectV774>(&saved).is_ok());
    }

    #[test]
    fn saved_effects_that_make_no_sense_are_left_out() {
        let good = Effect::new(Kind::Luck, 2, 40).to_saved(MAX_HIDDEN);
        let with = |id: &str, duration: i32, hidden: Option<SavedEffectV774>| SavedEffectV774 {
            id: id.into(),
            duration,
            hidden: hidden.map(Box::new),
            ..good.clone()
        };
        let mut deep = with("minecraft:speed", 9, None);
        for _ in 0..=MAX_HIDDEN {
            deep = with("minecraft:speed", 9, Some(deep));
        }
        let haste = with("minecraft:haste", 9, None);
        let saved = [
            with("minecraft:nothing", 9, None),
            with("minecraft:poison", 0, None),
            with("minecraft:wither", -2, None),
            with("minecraft:jump_boost", 9, Some(haste)),
            deep,
            good.clone(),
            with("minecraft:luck", 7, None),
        ];
        assert_eq!(Active::from_saved(&saved).to_saved(), [good]);
    }

    /// A guest in Creative sends the stacks it makes, with any numbers in them.
    #[test]
    fn absurd_potions_are_cut_to_size() {
        let custom = |id: i32, amplifier: i32, duration: i32| PotionEffect {
            id,
            details: EffectDetails {
                amplifier,
                duration,
                ambient: false,
                show_particles: true,
                show_icon: true,
                hidden_effect: None,
            },
        };
        let potion = |potion_id, custom_effects, scale| Slot {
            count: 1,
            item_id: 1,
            added: vec![
                DataComponent::PotionContents(Box::new(PotionContents {
                    potion_id,
                    custom_color: None,
                    custom_effects,
                    custom_name: None,
                })),
                DataComponent::PotionDurationScale(scale),
            ],
            removed: Vec::new(),
        };
        let wild = vec![
            custom(-1, 0, 100),
            custom(40, 0, 100),
            custom(0, -7, i32::MAX),
            custom(1, i32::MAX, FOREVER),
            custom(2, 0, 0),
            custom(3, 0, i32::MIN),
        ];
        let given = effects_of(&potion(Some(-5), wild.clone(), 1.0));
        let given: Vec<_> = given
            .iter()
            .map(|effect| (effect.kind, effect.amplifier, effect.left))
            .collect();
        let speed = (Kind::Speed, 0, i32::MAX);
        assert_eq!(given, [speed, (Kind::Slowness, 255, FOREVER)]);
        for scale in [f32::NAN, f32::NEG_INFINITY, -1.0, 0.0] {
            let left = effects_of(&potion(Some(13), wild.clone(), scale));
            assert!(left.iter().all(|effect| effect.left == FOREVER), "{scale}");
        }
        // Scene `eat_potion_scaled`: a quarter of the time of swiftness.
        let swift = effects_of(&potion(Some(13), Vec::new(), 0.25));
        assert_eq!(swift, [Effect::new(Kind::Speed, 0, 900)]);
        let many = (0..5000).map(|time| custom(0, 0, time + 1)).collect();
        assert_eq!(effects_of(&potion(None, many, 1.0)).len(), 256);
        assert!(effects_of(&Slot::empty()).is_empty());
    }
}
