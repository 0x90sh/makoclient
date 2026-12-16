use mako_integrated_server::SavedVitals;

use super::difficulty::{PEACEFUL, starve_floor};

const MAX_HEALTH: f32 = 20.0;
const MAX_FOOD: i32 = 20;
const MAX_AIR: i32 = 300;
const VOID_Y: f64 = -64.0;

const START_SATURATION: f32 = 5.0;
const AIR_DAMAGE_AT: i32 = -20;
const INVULNERABLE_TICKS: i32 = 20;
const INVULNERABLE_HALF: i32 = 10;
const EXHAUSTION_STEP: f32 = 4.0;
const REGEN_FOOD: i32 = 18;
const REGEN_INTERVAL: u32 = 80;
const STARVE_INTERVAL: u32 = 80;
const REGEN_EXHAUSTION: f32 = 3.0;
const IN_FIRE_TICKS: i32 = 160;
const IN_LAVA_TICKS: i32 = 300;
const BURN_INTERVAL: i32 = 20;
const MAX_ARMOR: i32 = 20;
const ARMOR_SCALE: f32 = 25.0;
const PEACEFUL_HEAL_INTERVAL: u32 = 20;
const PEACEFUL_FOOD_INTERVAL: u32 = 10;
const RESISTANCE_PER_LEVEL: i32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Damage {
    Fall,
    Drown,
    Lava,
    InFire,
    OnFire,
    Void,
    Starve,
    Mob,
    Arrow,
    Explosion,
    Magic,
    Wither,
    InWall,
    Cactus,
}

impl Damage {
    fn bypasses_armor(self) -> bool {
        matches!(
            self,
            Self::Fall
                | Self::Drown
                | Self::Void
                | Self::Starve
                | Self::Magic
                | Self::Wither
                | Self::InWall
        )
    }

    fn resisted(self) -> bool {
        !matches!(self, Self::Void | Self::Starve)
    }

    fn is_fire(self) -> bool {
        matches!(self, Self::Lava | Self::InFire | Self::OnFire)
    }

    fn exhaustion(self) -> f32 {
        match self {
            Self::Fall => 0.3,
            Self::Lava | Self::InFire | Self::OnFire => 0.1,
            Self::Mob | Self::Arrow | Self::Explosion | Self::Cactus => 0.3,
            Self::Drown | Self::Void | Self::Starve | Self::Magic | Self::Wither | Self::InWall => {
                0.0
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Surroundings {
    pub head_in_water: bool,
    pub in_water: bool,
    pub in_lava: bool,
    pub in_fire: bool,
    pub in_wall: bool,
    pub on_cactus: bool,
    pub y: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Guard {
    pub resistance: i32,
    pub fire_immune: bool,
    pub water_breathing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Exertion {
    Jump,
    SprintJump,
    Sprint(f32),
    Swim(f32),
    Attack,
    BreakBlock,
}

impl Exertion {
    fn cost(self) -> f32 {
        match self {
            Self::Jump => 0.2,
            Self::SprintJump => 0.8,
            Self::Sprint(meters) => 0.1 * meters,
            Self::Swim(meters) => 0.015 * meters,
            Self::Attack => 0.3,
            Self::BreakBlock => 0.025,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Vitals {
    health: f32,
    food: i32,
    saturation: f32,
    exhaustion: f32,
    food_timer: u32,
    air: i32,
    burning: i32,
    invulnerable: i32,
    last_damage: f32,
    peace_timer: u32,
    absorption: f32,
    guard: Guard,
}

impl Default for Vitals {
    fn default() -> Self {
        Self {
            health: MAX_HEALTH,
            food: MAX_FOOD,
            saturation: START_SATURATION,
            exhaustion: 0.0,
            food_timer: 0,
            air: MAX_AIR,
            burning: 0,
            invulnerable: 0,
            last_damage: 0.0,
            peace_timer: 0,
            absorption: 0.0,
            guard: Guard::default(),
        }
    }
}

impl Vitals {
    pub fn health(&self) -> f32 {
        self.health
    }

    pub fn food(&self) -> i32 {
        self.food
    }

    pub fn saturation(&self) -> f32 {
        self.saturation
    }

    pub fn air(&self) -> i32 {
        self.air
    }

    pub fn is_burning(&self) -> bool {
        self.burning > 0
    }

    pub fn absorption(&self) -> f32 {
        self.absorption
    }

    pub fn set_guard(&mut self, guard: Guard) {
        self.guard = guard;
    }

    pub fn refresh_absorption(&mut self, old: f32, new: f32) {
        self.absorption = (self.absorption - old).max(0.0) + new;
    }

    pub fn lose_absorption(&mut self, amount: f32) {
        self.absorption = (self.absorption - amount).max(0.0);
    }

    pub fn is_dead(&self) -> bool {
        self.health <= 0.0
    }

    pub fn exert(&mut self, effort: Exertion) {
        self.exhaust(effort.cost());
    }

    pub fn exhaust(&mut self, amount: f32) {
        self.exhaustion = (self.exhaustion + amount).min(40.0);
    }

    pub fn eat(&mut self, food: i32, saturation: f32) {
        self.food = (self.food + food).clamp(0, MAX_FOOD);
        self.saturation = (self.saturation + saturation).min(self.food as f32);
    }

    pub fn heal(&mut self, amount: f32) {
        if self.health > 0.0 {
            self.health = (self.health + amount).min(MAX_HEALTH);
        }
    }

    pub fn hurt(&mut self, source: Damage, amount: f32, armor: i32) -> bool {
        if self.is_dead() || amount <= 0.0 || (self.guard.fire_immune && source.is_fire()) {
            return false;
        }
        let amount = if source.bypasses_armor() {
            amount
        } else {
            amount * (ARMOR_SCALE - armor.clamp(0, MAX_ARMOR) as f32) / ARMOR_SCALE
        };
        let dealt = if self.invulnerable > INVULNERABLE_HALF {
            if amount <= self.last_damage {
                return false;
            }
            let extra = amount - self.last_damage;
            self.last_damage = amount;
            extra
        } else {
            self.last_damage = amount;
            self.invulnerable = INVULNERABLE_TICKS;
            amount
        };
        let dealt = self.resist(source, dealt);
        let absorbed = dealt.min(self.absorption);
        self.absorption -= absorbed;
        self.health = (self.health - (dealt - absorbed)).max(0.0);
        self.exhaust(source.exhaustion());
        true
    }

    fn resist(&self, source: Damage, amount: f32) -> f32 {
        let levels = self.guard.resistance.max(0);
        if levels == 0 || !source.resisted() {
            return amount;
        }
        let kept = (ARMOR_SCALE as i32 - levels * RESISTANCE_PER_LEVEL).max(0);
        amount * kept as f32 / ARMOR_SCALE
    }

    pub fn tick(&mut self, around: Surroundings, armor: i32, difficulty: u8) {
        if self.is_dead() {
            return;
        }
        self.invulnerable = (self.invulnerable - 1).max(0);
        self.tick_peaceful(difficulty);
        self.tick_food(armor, difficulty);
        self.tick_environment(around, armor);
    }

    fn tick_peaceful(&mut self, difficulty: u8) {
        if difficulty != PEACEFUL {
            self.peace_timer = 0;
            return;
        }
        self.peace_timer = self.peace_timer.wrapping_add(1);
        if self.peace_timer.is_multiple_of(PEACEFUL_HEAL_INTERVAL) && self.health < MAX_HEALTH {
            self.heal(1.0);
        }
        if self.peace_timer.is_multiple_of(PEACEFUL_FOOD_INTERVAL) && self.food < MAX_FOOD {
            self.food += 1;
        }
    }

    fn tick_food(&mut self, armor: i32, difficulty: u8) {
        if self.exhaustion > EXHAUSTION_STEP {
            self.exhaustion -= EXHAUSTION_STEP;
            if self.saturation > 0.0 {
                self.saturation = (self.saturation - 1.0).max(0.0);
            } else if difficulty != PEACEFUL {
                self.food = (self.food - 1).max(0);
            }
        }
        if self.food >= REGEN_FOOD && self.health > 0.0 && self.health < MAX_HEALTH {
            self.food_timer += 1;
            if self.food_timer >= REGEN_INTERVAL {
                self.heal(1.0);
                self.exhaust(REGEN_EXHAUSTION);
                self.food_timer = 0;
            }
        } else if self.food <= 0 {
            self.food_timer += 1;
            if self.food_timer >= STARVE_INTERVAL {
                if self.health > starve_floor(difficulty) {
                    self.hurt(Damage::Starve, 1.0, armor);
                }
                self.food_timer = 0;
            }
        } else {
            self.food_timer = 0;
        }
    }

    fn tick_environment(&mut self, around: Surroundings, armor: i32) {
        if around.head_in_water {
            if !self.guard.water_breathing {
                self.air -= 1;
                if self.air <= AIR_DAMAGE_AT {
                    self.air = 0;
                    self.hurt(Damage::Drown, 2.0, armor);
                }
            }
        } else {
            self.air = MAX_AIR;
        }
        if around.in_wall {
            self.hurt(Damage::InWall, 1.0, armor);
        }
        if around.on_cactus {
            self.hurt(Damage::Cactus, 1.0, armor);
        }
        if around.y < VOID_Y as i64 {
            self.hurt(Damage::Void, 4.0, armor);
        }
        if around.in_lava {
            self.burning = IN_LAVA_TICKS;
            self.hurt(Damage::Lava, 4.0, armor);
        }
        if around.in_fire {
            self.burning = self.burning.max(IN_FIRE_TICKS);
            self.hurt(Damage::InFire, 1.0, armor);
        }
        if around.in_water && !around.in_lava {
            self.burning = 0;
        }
        if self.burning > 0 {
            if self.burning % BURN_INTERVAL == 0 {
                self.hurt(Damage::OnFire, 1.0, armor);
            }
            self.burning -= 1;
        }
    }

    pub fn respawn(&mut self) {
        *self = Self::default();
    }

    pub fn kill(&mut self) {
        self.health = 0.0;
    }

    pub fn saved(&self) -> SavedVitals {
        SavedVitals {
            health: f64::from(self.health),
            food: i64::from(self.food),
            saturation: f64::from(self.saturation),
            exhaustion: f64::from(self.exhaustion),
            food_timer: i64::from(self.food_timer),
            air: i64::from(self.air),
            burning: i64::from(self.burning),
        }
    }

    pub fn restored(saved: &SavedVitals) -> Self {
        let defaults = Self::default();
        let number = |value: f64, low: f64, high: f64, fallback: f64| {
            if value.is_finite() {
                value.clamp(low, high)
            } else {
                fallback
            }
        };
        let food = saved.food.clamp(0, i64::from(MAX_FOOD)) as i32;
        Self {
            health: number(
                saved.health,
                0.5,
                f64::from(MAX_HEALTH),
                f64::from(MAX_HEALTH),
            ) as f32,
            food,
            saturation: number(
                saved.saturation,
                0.0,
                f64::from(food),
                f64::from(START_SATURATION),
            ) as f32,
            exhaustion: number(saved.exhaustion, 0.0, 40.0, 0.0) as f32,
            food_timer: saved.food_timer.clamp(0, i64::from(REGEN_INTERVAL)) as u32,
            air: saved
                .air
                .clamp(i64::from(AIR_DAMAGE_AT), i64::from(MAX_AIR)) as i32,
            burning: saved.burning.clamp(0, i64::from(IN_LAVA_TICKS)) as i32,
            ..defaults
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::difficulty::{EASY, HARD, NORMAL};
    use super::*;

    fn run(vitals: &mut Vitals, ticks: u32, around: Surroundings) {
        run_at(vitals, ticks, around, NORMAL);
    }

    fn run_at(vitals: &mut Vitals, ticks: u32, around: Surroundings, difficulty: u8) {
        for _ in 0..ticks {
            vitals.tick(around, 0, difficulty);
        }
    }

    #[test]
    fn a_new_player_is_full() {
        let vitals = Vitals::default();
        assert_eq!(vitals.health(), 20.0);
        assert_eq!(vitals.food(), 20);
        assert_eq!(vitals.saturation(), 5.0);
        assert_eq!(vitals.air(), MAX_AIR);
    }

    #[test]
    fn exhaustion_eats_saturation_before_food() {
        let mut vitals = Vitals::default();
        vitals.exhaust(4.5);
        vitals.tick(Surroundings::default(), 0, NORMAL);
        assert_eq!(vitals.saturation(), 4.0);
        assert_eq!(vitals.food(), 20);
        let mut empty = Vitals {
            saturation: 0.0,
            ..Vitals::default()
        };
        empty.exhaust(4.5);
        empty.tick(Surroundings::default(), 0, NORMAL);
        assert_eq!(empty.food(), 19);
    }

    #[test]
    fn exertion_costs_follow_the_wiki_numbers() {
        let mut vitals = Vitals::default();
        vitals.exert(Exertion::SprintJump);
        vitals.exert(Exertion::Jump);
        vitals.exert(Exertion::Attack);
        vitals.exert(Exertion::BreakBlock);
        vitals.exert(Exertion::Sprint(10.0));
        assert!((vitals.exhaustion - 2.325).abs() < 1e-5);
    }

    #[test]
    fn health_returns_one_point_every_four_seconds_while_food_is_high() {
        let mut vitals = Vitals {
            health: 10.0,
            ..Vitals::default()
        };
        run(&mut vitals, 79, Surroundings::default());
        assert_eq!(vitals.health(), 10.0);
        run(&mut vitals, 1, Surroundings::default());
        assert_eq!(vitals.health(), 11.0);
        assert!(vitals.exhaustion >= 3.0 - 1e-6);
    }

    #[test]
    fn no_regeneration_below_eighteen_food() {
        let mut vitals = Vitals {
            health: 10.0,
            food: 17,
            ..Vitals::default()
        };
        run(&mut vitals, 400, Surroundings::default());
        assert_eq!(vitals.health(), 10.0);
    }

    #[test]
    fn regeneration_stops_at_full_health() {
        let mut vitals = Vitals {
            health: 19.0,
            ..Vitals::default()
        };
        run(&mut vitals, 80, Surroundings::default());
        assert_eq!(vitals.health(), 20.0);
        vitals.saturation = 20.0;
        run(&mut vitals, 400, Surroundings::default());
        assert_eq!(vitals.health(), 20.0);
        assert_eq!(vitals.food(), 20);
    }

    #[test]
    fn starvation_hurts_every_four_seconds_but_leaves_half_a_heart() {
        let mut vitals = Vitals {
            food: 0,
            saturation: 0.0,
            ..Vitals::default()
        };
        run(&mut vitals, 79, Surroundings::default());
        assert_eq!(vitals.health(), 20.0);
        run(&mut vitals, 1, Surroundings::default());
        assert_eq!(vitals.health(), 19.0);
        run(&mut vitals, 80 * 40, Surroundings::default());
        assert_eq!(vitals.health(), 1.0);
        assert!(!vitals.is_dead());
    }

    #[test]
    fn eating_fills_food_and_caps_saturation_at_food() {
        let mut vitals = Vitals {
            food: 10,
            saturation: 0.0,
            ..Vitals::default()
        };
        vitals.eat(8, 12.8);
        assert_eq!(vitals.food(), 18);
        assert_eq!(vitals.saturation(), 12.8_f32.min(18.0));
        vitals.eat(8, 12.8);
        assert_eq!(vitals.food(), 20);
        assert_eq!(vitals.saturation(), 20.0);
    }

    #[test]
    fn a_second_hit_inside_the_grace_window_only_counts_the_difference() {
        let mut vitals = Vitals::default();
        assert!(vitals.hurt(Damage::Fall, 3.0, 0));
        assert!(!vitals.hurt(Damage::Fall, 2.0, 0));
        assert!(vitals.hurt(Damage::Fall, 5.0, 0));
        assert_eq!(vitals.health(), 15.0);
        run(&mut vitals, 10, Surroundings::default());
        assert!(vitals.hurt(Damage::Fall, 1.0, 0));
        assert_eq!(vitals.health(), 14.0);
    }

    #[test]
    fn armor_softens_fire_but_not_falls() {
        let mut fire = Vitals::default();
        fire.hurt(Damage::InFire, 10.0, 10);
        assert_eq!(fire.health(), 14.0);
        let mut fall = Vitals::default();
        fall.hurt(Damage::Fall, 10.0, 10);
        assert_eq!(fall.health(), 10.0);
    }

    #[test]
    fn drowning_starts_after_fifteen_seconds_plus_one_more() {
        let mut vitals = Vitals::default();
        let under = Surroundings {
            head_in_water: true,
            in_water: true,
            ..Surroundings::default()
        };
        run(&mut vitals, 319, under);
        assert_eq!(vitals.health(), 20.0);
        run(&mut vitals, 1, under);
        assert_eq!(vitals.health(), 18.0);
        assert_eq!(vitals.air(), 0);
        run(&mut vitals, 1, Surroundings::default());
        assert_eq!(vitals.air(), MAX_AIR);
    }

    #[test]
    fn lava_hurts_every_half_second_and_sets_the_player_on_fire() {
        let mut vitals = Vitals::default();
        let lava = Surroundings {
            in_lava: true,
            ..Surroundings::default()
        };
        run(&mut vitals, 1, lava);
        assert_eq!(vitals.health(), 16.0);
        assert!(vitals.burning > 0);
        run(&mut vitals, 9, lava);
        assert_eq!(vitals.health(), 16.0);
        run(&mut vitals, 1, lava);
        assert_eq!(vitals.health(), 12.0);
    }

    #[test]
    fn burning_ticks_one_point_a_second_until_water_puts_it_out() {
        let mut vitals = Vitals::default();
        let fire = Surroundings {
            in_fire: true,
            ..Surroundings::default()
        };
        run(&mut vitals, 1, fire);
        assert_eq!(vitals.health(), 19.0);
        run(&mut vitals, 40, Surroundings::default());
        assert!(vitals.health() < 19.0);
        assert!(vitals.burning > 0);
        let wet = Surroundings {
            in_water: true,
            ..Surroundings::default()
        };
        run(&mut vitals, 1, wet);
        assert_eq!(vitals.burning, 0);
    }

    #[test]
    fn the_void_kills_below_minus_sixty_four() {
        let mut vitals = Vitals::default();
        let void = Surroundings {
            y: -65,
            ..Surroundings::default()
        };
        run(&mut vitals, 1, void);
        assert_eq!(vitals.health(), 16.0);
        run(&mut vitals, 10 * 4, void);
        assert!(vitals.is_dead());
        let mut safe = Vitals::default();
        run(
            &mut safe,
            100,
            Surroundings {
                y: -64,
                ..Surroundings::default()
            },
        );
        assert_eq!(safe.health(), 20.0);
    }

    #[test]
    fn suffocation_hurts_one_point_every_half_second_through_armor() {
        let mut vitals = Vitals::default();
        let wall = Surroundings {
            in_wall: true,
            ..Surroundings::default()
        };
        for _ in 0..20 {
            vitals.tick(wall, 20, NORMAL);
        }
        assert_eq!(vitals.health(), 18.0);
        assert_eq!(vitals.exhaustion, 0.0);
    }

    #[test]
    fn cactus_hurts_one_point_every_half_second_and_armor_softens_it() {
        let mut vitals = Vitals::default();
        let cactus = Surroundings {
            on_cactus: true,
            ..Surroundings::default()
        };
        run(&mut vitals, 20, cactus);
        assert_eq!(vitals.health(), 18.0);
        let mut armored = Vitals::default();
        armored.tick(cactus, 10, NORMAL);
        assert_eq!(armored.health(), 19.4);
    }

    #[test]
    fn fire_resistance_blocks_fire_and_lava_but_keeps_other_damage() {
        let mut vitals = Vitals::default();
        vitals.set_guard(Guard {
            fire_immune: true,
            ..Guard::default()
        });
        let lava = Surroundings {
            in_lava: true,
            in_fire: true,
            ..Surroundings::default()
        };
        run(&mut vitals, 60, lava);
        assert_eq!(vitals.health(), 20.0);
        assert!(vitals.hurt(Damage::Fall, 2.0, 0));
        assert_eq!(vitals.health(), 18.0);
    }

    #[test]
    fn water_breathing_keeps_the_air_bar_full() {
        let mut vitals = Vitals::default();
        vitals.set_guard(Guard {
            water_breathing: true,
            ..Guard::default()
        });
        let under = Surroundings {
            head_in_water: true,
            in_water: true,
            ..Surroundings::default()
        };
        run(&mut vitals, 600, under);
        assert_eq!(vitals.air(), MAX_AIR);
        assert_eq!(vitals.health(), 20.0);
    }

    #[test]
    fn resistance_takes_a_fifth_per_level_except_void_and_starvation() {
        let mut vitals = Vitals::default();
        vitals.set_guard(Guard {
            resistance: 1,
            ..Guard::default()
        });
        vitals.hurt(Damage::Mob, 10.0, 0);
        assert_eq!(vitals.health(), 12.0);
        let mut void = Vitals::default();
        void.set_guard(Guard {
            resistance: 1,
            ..Guard::default()
        });
        void.hurt(Damage::Void, 10.0, 0);
        assert_eq!(void.health(), 10.0);
        let mut immune = Vitals::default();
        immune.set_guard(Guard {
            resistance: 5,
            ..Guard::default()
        });
        immune.hurt(Damage::Magic, 10.0, 0);
        assert_eq!(immune.health(), 20.0);
    }

    #[test]
    fn absorption_soaks_damage_first_and_does_not_stack() {
        let mut vitals = Vitals::default();
        vitals.refresh_absorption(0.0, 4.0);
        vitals.hurt(Damage::Mob, 3.0, 0);
        assert_eq!(vitals.absorption(), 1.0);
        assert_eq!(vitals.health(), 20.0);
        vitals.refresh_absorption(4.0, 4.0);
        assert_eq!(vitals.absorption(), 4.0);
        run(&mut vitals, 20, Surroundings::default());
        vitals.hurt(Damage::Mob, 6.0, 0);
        assert_eq!(vitals.absorption(), 0.0);
        assert_eq!(vitals.health(), 18.0);
        vitals.refresh_absorption(0.0, 4.0);
        vitals.lose_absorption(4.0);
        assert_eq!(vitals.absorption(), 0.0);
    }

    #[test]
    fn the_dead_take_no_more_damage_and_respawn_restores_everything() {
        let mut vitals = Vitals::default();
        assert!(vitals.hurt(Damage::Void, 100.0, 0));
        assert!(vitals.is_dead());
        assert!(!vitals.hurt(Damage::Void, 1.0, 0));
        vitals.heal(5.0);
        assert!(vitals.is_dead());
        vitals.respawn();
        assert_eq!(vitals, Vitals::default());
    }

    fn starving() -> Vitals {
        Vitals {
            food: 0,
            saturation: 0.0,
            ..Vitals::default()
        }
    }

    #[test]
    fn starvation_stops_at_five_hearts_on_easy_and_kills_on_hard() {
        let mut easy = starving();
        run_at(&mut easy, 80 * 40, Surroundings::default(), EASY);
        assert_eq!(easy.health(), 10.0);
        let mut hard = starving();
        run_at(&mut hard, 80 * 40, Surroundings::default(), HARD);
        assert!(hard.is_dead());
    }

    #[test]
    fn peaceful_heals_every_second_and_refills_food_without_draining_it() {
        let mut vitals = Vitals {
            health: 10.0,
            food: 10,
            saturation: 0.0,
            ..Vitals::default()
        };
        run_at(&mut vitals, 19, Surroundings::default(), PEACEFUL);
        assert_eq!(vitals.health(), 10.0);
        assert_eq!(vitals.food(), 11);
        run_at(&mut vitals, 1, Surroundings::default(), PEACEFUL);
        assert_eq!(vitals.health(), 11.0);
        assert_eq!(vitals.food(), 12);
        let mut full = Vitals {
            saturation: 0.0,
            ..Vitals::default()
        };
        full.exhaust(30.0);
        run_at(&mut full, 20, Surroundings::default(), PEACEFUL);
        assert_eq!(full.food(), 20);
    }
}
