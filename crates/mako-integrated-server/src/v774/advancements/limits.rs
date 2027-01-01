//! What the player file may hold. All 125 advancements of the game take about 20 KiB there.

use super::SavedAdvancements;

const MAX_ENTRIES: usize = 4096;
const MAX_CRITERIA: usize = 4096;
const MAX_NAME_CHARS: usize = 256;

/// Leaves out what is too much or has too long a name. The rest of the player file is fine.
pub fn keep_within_limits(saved: &mut SavedAdvancements) {
    let fits = |name: &str| name.chars().count() <= MAX_NAME_CHARS;
    let mut left_out = 0;
    saved.retain(|id, criteria| {
        let before = criteria.len();
        criteria.retain(|name, _| fits(name));
        while criteria.len() > MAX_CRITERIA {
            criteria.pop_last();
        }
        left_out += before - criteria.len();
        let keep = fits(id);
        left_out += usize::from(!keep);
        keep
    });
    while saved.len() > MAX_ENTRIES {
        saved.pop_last();
        left_out += 1;
    }
    if left_out > 0 {
        log::warn!("the player file has too much about advancements: {left_out} are left out");
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::save::{PlayerDataV774, read_player, write_player};
    use super::*;

    #[test]
    fn a_player_file_with_too_much_still_opens() {
        let entry = |id: String, criteria: usize| {
            let criteria = (0..criteria).map(|number| (format!("{number:05}"), 1));
            (id, criteria.collect())
        };
        let mut saved = SavedAdvancements::from([
            entry("a".repeat(MAX_NAME_CHARS), 1),
            entry("a".repeat(MAX_NAME_CHARS + 1), 1),
            entry("a:many".into(), MAX_CRITERIA + 1),
        ]);
        let long = ("c".repeat(MAX_NAME_CHARS + 1), 1);
        saved.insert("a:long".into(), [long, ("c".into(), 1)].into());
        saved.extend((0..MAX_ENTRIES).map(|number| entry(format!("b:{number:05}"), 1)));

        let dir = tempfile::tempdir().unwrap();
        let mut data = PlayerDataV774::new();
        data.advancements = Some(saved);
        data.experience = 5;
        write_player(dir.path(), 1, &data).unwrap();
        let data = read_player(dir.path(), 1).unwrap().unwrap();
        assert_eq!(data.experience, 5);
        let saved = data.advancements.unwrap();
        assert_eq!(saved.len(), MAX_ENTRIES);
        assert!(saved.contains_key(&"a".repeat(MAX_NAME_CHARS)));
        assert!(!saved.contains_key(&"a".repeat(MAX_NAME_CHARS + 1)));
        assert_eq!(saved["a:many"].len(), MAX_CRITERIA);
        assert_eq!(saved["a:long"], [("c".to_owned(), 1)].into());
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
