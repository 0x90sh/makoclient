use super::Species;

const VOLUME: f32 = 1.0;
const ADULT_PITCH: f32 = 1.0;
const BABY_PITCH: f32 = 1.5;
const PITCH_SPREAD: f32 = 0.2;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MobSound {
    pub event: &'static str,
    pub at: [f64; 3],
    pub volume: f32,
    pub pitch: f32,
}

pub fn hurt_event(species: Species) -> &'static str {
    match species {
        Species::Pig => "mob.pig.say",
        Species::Cow => "mob.cow.hurt",
        Species::Sheep => "mob.sheep.say",
        Species::Chicken => "mob.chicken.hurt",
        Species::Zombie => "mob.zombie.hurt",
        Species::Skeleton => "mob.skeleton.hurt",
        Species::Creeper => "mob.creeper.say",
        Species::Spider => "mob.spider.say",
        Species::Squid => "mob.squid.hurt",
        Species::Wolf => "mob.wolf.hurt",
        Species::Mooshroom => "mob.cow.hurt",
        Species::Ocelot => "mob.cat.hitt",
        Species::Horse => "mob.horse.hit",
        Species::Rabbit => "mob.rabbit.hurt",
    }
}

pub fn death_event(species: Species) -> &'static str {
    match species {
        Species::Pig => "mob.pig.death",
        Species::Cow => "mob.cow.hurt",
        Species::Sheep => "mob.sheep.say",
        Species::Chicken => "mob.chicken.hurt",
        Species::Zombie => "mob.zombie.death",
        Species::Skeleton => "mob.skeleton.death",
        Species::Creeper => "mob.creeper.death",
        Species::Spider => "mob.spider.death",
        Species::Squid => "mob.squid.death",
        Species::Wolf => "mob.wolf.death",
        Species::Mooshroom => "mob.cow.hurt",
        Species::Ocelot => "mob.cat.hitt",
        Species::Horse => "mob.horse.death",
        Species::Rabbit => "mob.rabbit.death",
    }
}

pub fn pitch(baby: bool, first: f32, second: f32) -> f32 {
    let base = if baby { BABY_PITCH } else { ADULT_PITCH };
    (first - second) * PITCH_SPREAD + base
}

pub fn sound(event: &'static str, at: [f64; 3], baby: bool, first: f32, second: f32) -> MobSound {
    MobSound {
        event,
        at,
        volume: VOLUME,
        pitch: pitch(baby, first, second),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_species_has_the_vanilla_hurt_and_death_names() {
        let expected = [
            (Species::Pig, "mob.pig.say", "mob.pig.death"),
            (Species::Cow, "mob.cow.hurt", "mob.cow.hurt"),
            (Species::Sheep, "mob.sheep.say", "mob.sheep.say"),
            (Species::Chicken, "mob.chicken.hurt", "mob.chicken.hurt"),
            (Species::Zombie, "mob.zombie.hurt", "mob.zombie.death"),
            (Species::Skeleton, "mob.skeleton.hurt", "mob.skeleton.death"),
            (Species::Creeper, "mob.creeper.say", "mob.creeper.death"),
            (Species::Spider, "mob.spider.say", "mob.spider.death"),
            (Species::Squid, "mob.squid.hurt", "mob.squid.death"),
            (Species::Wolf, "mob.wolf.hurt", "mob.wolf.death"),
            (Species::Mooshroom, "mob.cow.hurt", "mob.cow.hurt"),
            (Species::Ocelot, "mob.cat.hitt", "mob.cat.hitt"),
            (Species::Horse, "mob.horse.hit", "mob.horse.death"),
            (Species::Rabbit, "mob.rabbit.hurt", "mob.rabbit.death"),
        ];
        assert_eq!(expected.len(), Species::ALL.len());
        for (species, hurt, death) in expected {
            assert_eq!(hurt_event(species), hurt);
            assert_eq!(death_event(species), death);
        }
    }

    #[test]
    fn adult_pitch_spreads_around_one_and_babies_sit_half_higher() {
        assert_eq!(pitch(false, 0.5, 0.5), 1.0);
        assert!((pitch(false, 1.0, 0.0) - 1.2).abs() < 1e-6);
        assert!((pitch(false, 0.0, 1.0) - 0.8).abs() < 1e-6);
        assert_eq!(pitch(true, 0.5, 0.5), 1.5);
        assert!((pitch(true, 1.0, 0.0) - 1.7).abs() < 1e-6);
    }
}
