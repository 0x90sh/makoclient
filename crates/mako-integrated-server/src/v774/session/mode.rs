//! The game mode of one player, which a command can change while the world keeps its own.

use crate::save::GameMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerMode {
    Survival,
    Creative,
    Adventure,
    Spectator,
}

impl From<GameMode> for PlayerMode {
    fn from(mode: GameMode) -> Self {
        match mode {
            GameMode::Survival => Self::Survival,
            GameMode::Creative => Self::Creative,
        }
    }
}

impl PlayerMode {
    pub const ALL: [Self; 4] = [
        Self::Survival,
        Self::Creative,
        Self::Adventure,
        Self::Spectator,
    ];

    pub fn id(self) -> u8 {
        self as u8
    }

    pub fn from_id(id: i32) -> Option<Self> {
        Self::ALL.get(usize::try_from(id).ok()?).copied()
    }

    /// As commands and language keys (`gameMode.survival`) call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Survival => "survival",
            Self::Creative => "creative",
            Self::Adventure => "adventure",
            Self::Spectator => "spectator",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.name() == name)
    }

    /// Has health and hunger and uses items up.
    pub fn mortal(self) -> bool {
        matches!(self, Self::Survival | Self::Adventure)
    }

    /// Player Abilities: not to be hurt 1, flying 2, able to fly 4, breaks at once 8.
    pub fn abilities(self, flying: bool) -> i8 {
        match self {
            Self::Survival | Self::Adventure => 0,
            Self::Creative => 0x0d | if flying { 2 } else { 0 },
            Self::Spectator => 0x07,
        }
    }
}
