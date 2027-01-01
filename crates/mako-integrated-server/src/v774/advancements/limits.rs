//! How much of the player file the advancements may take. It may have 1 MiB, or it does not open any
//! more, and the data of the items takes up to 768 KiB of that.

use serde::Serialize;

use super::SavedAdvancements;

/// All 125 advancements of the game take about 20 KiB.
const MAX_BYTES: usize = 128 * 1024;

/// Takes criteria as long as there is room for them in the file.
#[derive(Debug)]
pub(super) struct Room {
    left: usize,
    pub saved: SavedAdvancements,
    pub left_out: usize,
}

impl Room {
    pub fn new() -> Self {
        Self::of(MAX_BYTES)
    }

    /// As much room as there is left here.
    pub fn rest(&self) -> Self {
        Self::of(self.left)
    }

    fn of(left: usize) -> Self {
        Self {
            left,
            saved: SavedAdvancements::new(),
            left_out: 0,
        }
    }

    pub fn add(&mut self, id: &str, criterion: &str, met: i64) {
        let mut takes = written(criterion) + written(met) + ":,".len();
        if !self.saved.contains_key(id) {
            takes += written(id) + ":{},".len();
        }
        let Some(left) = self.left.checked_sub(takes) else {
            self.left_out += 1;
            return;
        };
        self.left = left;
        let criteria = self.saved.entry(id.to_owned()).or_default();
        criteria.insert(criterion.to_owned(), met);
    }
}

/// The bytes of a value in the file.
fn written(value: impl Serialize) -> usize {
    serde_json::to_vec(&value).map_or(MAX_BYTES, |bytes| bytes.len())
}

#[cfg(test)]
mod tests {
    use super::super::super::save::{PlayerDataV774, read_player, write_player};
    use super::*;

    #[test]
    fn the_room_is_counted_as_it_is_written() {
        let mut room = Room::new();
        let strange = ["\u{1}", "\"", "\u{1f600}", "plain"];
        for number in 0..20_000 {
            let name = strange[number % 4].repeat(number % 9);
            room.add(&format!("{name}{}", number / 3), &name, i64::MIN);
        }
        let bytes = written(&room.saved);
        assert!(room.left_out > 0);
        assert!((MAX_BYTES - 1024..=MAX_BYTES).contains(&bytes), "{bytes}");
    }

    /// What an older Mako does with our field, and we with one of a newer Mako.
    #[test]
    fn a_player_file_with_an_unknown_field_or_without_ours_opens() {
        let dir = tempfile::tempdir().unwrap();
        let mut data = PlayerDataV774::new();
        data.experience = 5;
        write_player(dir.path(), 1, &data).unwrap();
        let file = std::fs::read_dir(dir.path().join("players")).unwrap();
        let file = file.map(|file| file.unwrap().path()).next().unwrap();
        let mut json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let fields = json.as_object_mut().unwrap();
        assert!(fields.remove("advancements").is_some());
        fields.insert(
            "of_tomorrow".into(),
            serde_json::json!({"a": [1, {"b": 2}]}),
        );
        std::fs::write(&file, json.to_string()).unwrap();
        assert_eq!(read_player(dir.path(), 1).unwrap(), Some(data));
    }
}
