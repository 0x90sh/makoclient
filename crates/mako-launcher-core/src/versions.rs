use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub struct GameVersion {
    pub id: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
    pub protocol: Option<i32>,
    pub available: bool,
}

pub const DEFAULT: &str = "1.8.9";

macro_rules! upcoming {
    ($id:literal) => {
        GameVersion {
            id: $id,
            name: concat!("Minecraft ", $id),
            summary: "",
            protocol: None,
            available: false,
        }
    };
}

pub const VERSIONS: &[GameVersion] = &[
    upcoming!("26.3"),
    upcoming!("26.2"),
    upcoming!("26.1.2"),
    upcoming!("26.1.1"),
    upcoming!("26.1"),
    GameVersion {
        id: "1.21.11",
        name: "Minecraft 1.21.11",
        summary: "Modern SMP",
        protocol: Some(774),
        available: true,
    },
    upcoming!("1.21.10"),
    upcoming!("1.21.9"),
    upcoming!("1.21.8"),
    upcoming!("1.21.7"),
    upcoming!("1.21.6"),
    upcoming!("1.21.5"),
    upcoming!("1.21.4"),
    upcoming!("1.21.3"),
    upcoming!("1.21.2"),
    upcoming!("1.21.1"),
    upcoming!("1.21"),
    GameVersion {
        id: "1.8.9",
        name: "Minecraft 1.8.9",
        summary: "Legacy PvP",
        protocol: Some(47),
        available: true,
    },
];

pub fn find(id: &str) -> Option<&'static GameVersion> {
    VERSIONS.iter().find(|version| version.id == id)
}

pub fn playable(id: &str) -> Option<&'static GameVersion> {
    find(id).filter(|version| version.available)
}

/// The family a version belongs to: "1.8.9" is in "1.8", "1.21" and "1.21.11" are in "1.21", "26.1.2" is in "26".
pub fn line(id: &str) -> &str {
    let dots = if id.starts_with("1.") { 2 } else { 1 };
    id.match_indices('.')
        .nth(dots - 1)
        .map_or(id, |(at, _)| &id[..at])
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn versions_belong_to_a_line() {
        for (id, expected) in [
            ("1.8.9", "1.8"),
            ("1.21", "1.21"),
            ("1.21.11", "1.21"),
            ("26.3", "26"),
            ("26.1.2", "26"),
            ("27", "27"),
        ] {
            assert_eq!(line(id), expected, "{id}");
        }
    }

    #[test]
    fn registry_has_unique_ids_and_a_playable_default() {
        let ids: HashSet<_> = VERSIONS.iter().map(|version| version.id).collect();
        assert_eq!(ids.len(), VERSIONS.len());
        assert_eq!(
            playable(DEFAULT).map(|version| version.protocol),
            Some(Some(47))
        );
        assert!(find("1.21.11").is_some());
        assert_eq!(
            playable("1.21.11").map(|version| version.protocol),
            Some(Some(774))
        );
        assert_eq!(
            VERSIONS.iter().filter(|version| version.available).count(),
            2
        );
        assert!(find("26.3").is_some());
        assert!(playable("26.3").is_none());
        assert!(find("1.20.6").is_none());
        assert!(find("--help").is_none());
    }
}
