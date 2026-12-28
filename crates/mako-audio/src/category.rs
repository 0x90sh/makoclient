use std::sync::atomic::{AtomicU32, Ordering};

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
}

#[derive(Debug)]
pub struct Volumes {
    values: [AtomicU32; 9],
    music_gain: AtomicU32,
    /// Samples and streams the mixer played last, for a debug screen.
    playing: [AtomicU32; 2],
}

impl Default for Volumes {
    fn default() -> Self {
        Self {
            values: std::array::from_fn(|_| AtomicU32::new(1.0f32.to_bits())),
            music_gain: AtomicU32::new(1.0f32.to_bits()),
            playing: Default::default(),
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

    /// How many samples and streams play now.
    pub fn playing(&self) -> [u32; 2] {
        [0, 1].map(|i| self.playing[i].load(Ordering::Relaxed))
    }

    pub(crate) fn set_playing(&self, samples: usize, streams: usize) {
        for (playing, count) in self.playing.iter().zip([samples, streams]) {
            playing.store(count as u32, Ordering::Relaxed);
        }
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
