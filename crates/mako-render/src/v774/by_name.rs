/// Models by the name of their entity: several are looked up for every mob in every frame.
pub(super) struct ByName<T: 'static>(Vec<(&'static str, &'static T)>);

/// Lengths first: most names differ in that already.
fn key(name: &str) -> (usize, &str) {
    (name.len(), name)
}

impl<T: 'static> ByName<T> {
    /// Of two models with one name the first counts.
    pub(super) fn new(models: impl Iterator<Item = (&'static str, &'static T)>) -> Self {
        let mut models: Vec<_> = models
            .filter_map(|(name, model)| Some((name.strip_prefix("minecraft:")?, model)))
            .collect();
        models.sort_by(|a, b| key(a.0).cmp(&key(b.0)));
        models.dedup_by(|later, first| later.0 == first.0);
        Self(models)
    }

    /// The model called `name` (`minecraft:` prefix optional).
    pub(super) fn get(&self, name: &str) -> Option<&'static T> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        let at = self
            .0
            .binary_search_by(|(other, _)| key(other).cmp(&key(name)))
            .ok()?;
        Some(self.0[at].1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_found_with_and_without_their_prefix() {
        static VALUES: [u8; 5] = [0, 1, 2, 3, 4];
        let names = [
            "minecraft:zombie",
            "minecraft:cow",
            "minecraft:zombie",
            "vehicle:boat",
            "minecraft:husk",
        ];
        let models = ByName::new(names.into_iter().zip(&VALUES));
        assert_eq!(models.get("minecraft:zombie"), Some(&0));
        assert_eq!(models.get("cow"), Some(&1));
        assert_eq!(models.get("minecraft:husk"), Some(&4));
        for unknown in ["", "boat", "vehicle:boat", "minecraft:pig", "zombies"] {
            assert_eq!(models.get(unknown), None, "{unknown}");
        }
    }
}
