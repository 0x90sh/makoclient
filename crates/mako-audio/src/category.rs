use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    Master,
    Music,
    Record,
    Weather,
    Block,
    Hostile,
    Neutral,
    Player,
    Ambient,
}

impl Category {
    pub const ALL: [Category; 9] = [
        Category::Master,
        Category::Music,
        Category::Record,
        Category::Weather,
        Category::Block,
        Category::Hostile,
        Category::Neutral,
        Category::Player,
        Category::Ambient,
    ];

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "master" => Self::Master,
            "music" => Self::Music,
            "record" => Self::Record,
            "weather" => Self::Weather,
            "block" => Self::Block,
            "hostile" => Self::Hostile,
            "neutral" => Self::Neutral,
            "player" => Self::Player,
            "ambient" => Self::Ambient,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Master => "master",
            Self::Music => "music",
            Self::Record => "record",
            Self::Weather => "weather",
            Self::Block => "block",
            Self::Hostile => "hostile",
            Self::Neutral => "neutral",
            Self::Player => "player",
            Self::Ambient => "ambient",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Master => "Master Volume",
            Self::Music => "Music",
            Self::Record => "Jukebox/Note Blocks",
            Self::Weather => "Weather",
            Self::Block => "Blocks",
            Self::Hostile => "Hostile Creatures",
            Self::Neutral => "Friendly Creatures",
            Self::Player => "Players",
            Self::Ambient => "Ambient/Environment",
        }
    }

    fn index(self) -> usize {
        self as usize
    }

    /// Belongs to the world, unlike the music and the clicks of the menus.
    pub fn of_world(self) -> bool {
        !matches!(self, Self::Master | Self::Music)
    }
}

#[derive(Debug)]
pub struct Volumes {
    values: [AtomicU32; 9],
    music_gain: AtomicU32,
    world_held: AtomicBool,
}

impl Default for Volumes {
    fn default() -> Self {
        Self {
            values: std::array::from_fn(|_| AtomicU32::new(1.0f32.to_bits())),
            music_gain: AtomicU32::new(1.0f32.to_bits()),
            world_held: AtomicBool::new(false),
        }
    }
}

impl Volumes {
    pub fn get(&self, category: Category) -> f32 {
        f32::from_bits(self.values[category.index()].load(Ordering::Relaxed))
    }

    pub fn set(&self, category: Category, volume: f32) {
        let volume = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.values[category.index()].store(volume.to_bits(), Ordering::Relaxed);
    }

    /// The fade multiplier of the music category, on top of its slider.
    pub fn music_gain(&self) -> f32 {
        f32::from_bits(self.music_gain.load(Ordering::Relaxed))
    }

    pub fn set_music_gain(&self, gain: f32) {
        let gain = if gain.is_finite() {
            gain.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.music_gain.store(gain.to_bits(), Ordering::Relaxed);
    }

    /// Whether the sounds of the world wait where they are, because the world stands still.
    pub fn world_held(&self) -> bool {
        self.world_held.load(Ordering::Relaxed)
    }

    pub fn hold_world(&self, held: bool) {
        self.world_held.store(held, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> [f32; 9] {
        Category::ALL.map(|c| self.get(c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for category in Category::ALL {
            assert_eq!(Category::from_name(category.name()), Some(category));
        }
        assert_eq!(Category::from_name("nope"), None);
    }

    #[test]
    fn volumes_clamp_and_default_to_full() {
        let volumes = Volumes::default();
        assert_eq!(volumes.get(Category::Block), 1.0);
        volumes.set(Category::Block, 3.0);
        assert_eq!(volumes.get(Category::Block), 1.0);
        volumes.set(Category::Block, -1.0);
        assert_eq!(volumes.get(Category::Block), 0.0);
        volumes.set(Category::Block, f32::NAN);
        assert_eq!(volumes.get(Category::Block), 1.0);
        volumes.set(Category::Music, 0.25);
        assert_eq!(volumes.snapshot()[1], 0.25);
        assert_eq!(volumes.music_gain(), 1.0);
        volumes.set_music_gain(0.5);
        assert_eq!(volumes.music_gain(), 0.5);
        volumes.set_music_gain(7.0);
        assert_eq!(volumes.music_gain(), 1.0);
    }
}
