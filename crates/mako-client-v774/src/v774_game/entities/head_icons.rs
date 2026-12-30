//! The skins of player heads in slots: a head carries a profile whose `textures` property names a
//! skin, which is downloaded (or read from the cache) and drawn on the head's icon.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

use mako_assets::Image;
use rustc_hash::FxHashMap;

use super::{Done, Job, RETRY_AFTER, cache_dir, parse_textures, spawn_worker, texture_hash};

/// Heads remembered at a time. A skin is a few kilobytes.
const MAX_HEADS: usize = 512;

enum State {
    Loading,
    Ready(Image),
    Missing(Instant),
}

pub struct HeadIcons {
    /// The skin's hash and address by the value of the `textures` property.
    named: FxHashMap<String, Option<(String, String)>>,
    states: FxHashMap<String, State>,
    jobs: Option<Sender<Job>>,
    done_tx: Sender<Done>,
    done: Receiver<Done>,
}

impl Default for HeadIcons {
    fn default() -> Self {
        let (done_tx, done) = channel();
        Self {
            named: FxHashMap::default(),
            states: FxHashMap::default(),
            jobs: None,
            done_tx,
            done,
        }
    }
}

impl HeadIcons {
    /// The hash and the picture of the skin in a `textures` property; `None` while it loads and
    /// when there is none.
    pub fn skin(&mut self, textures: &str) -> Option<(&str, &Image)> {
        self.take_loaded();
        if !self.named.contains_key(textures) {
            if self.named.len() >= MAX_HEADS {
                self.named.clear();
            }
            let named = parse_textures(textures)
                .and_then(|parsed| parsed.skin_url)
                .and_then(|url| Some((texture_hash(&url)?.to_string(), url)));
            self.named.insert(textures.to_string(), named);
        }
        let (hash, url) = self.named.get(textures)?.as_ref()?;
        let wanted = match self.states.get(hash) {
            Some(State::Loading | State::Ready(_)) => false,
            Some(State::Missing(at)) => at.elapsed() >= RETRY_AFTER,
            None => true,
        };
        if wanted {
            if self.states.len() >= MAX_HEADS {
                self.states
                    .retain(|_, state| matches!(state, State::Loading));
            }
            if self.states.len() >= MAX_HEADS {
                return None;
            }
            let jobs = match &self.jobs {
                Some(jobs) => Some(jobs),
                None => {
                    self.jobs = spawn_worker(cache_dir(), &self.done_tx);
                    self.jobs.as_ref()
                }
            };
            let job = Job {
                hash: hash.clone(),
                source: super::Source::Url(url.clone()),
                cape: false,
            };
            let state = if jobs.is_some_and(|jobs| jobs.send(job).is_ok()) {
                State::Loading
            } else {
                State::Missing(Instant::now())
            };
            self.states.insert(hash.clone(), state);
        }
        match self.states.get(hash) {
            Some(State::Ready(skin)) => Some((hash, skin)),
            _ => None,
        }
    }

    fn take_loaded(&mut self) {
        while let Ok(done) = self.done.try_recv() {
            let state = done
                .image
                .map_or_else(|| State::Missing(Instant::now()), State::Ready);
            self.states.insert(done.hash, state);
        }
    }
}

#[cfg(test)]
mod tests {
    use base64::Engine;

    use super::*;

    fn property(url: &str) -> String {
        let json = format!(r#"{{"textures":{{"SKIN":{{"url":"{url}"}}}}}}"#);
        base64::engine::general_purpose::STANDARD.encode(json)
    }

    #[test]
    fn a_loaded_skin_is_given_with_its_hash() {
        let mut heads = HeadIcons::default();
        // No worker: what is asked for stays asked for.
        let (jobs, asked) = channel();
        heads.jobs = Some(jobs);
        let value = property("http://textures.minecraft.net/texture/ab12");
        assert!(heads.skin(&value).is_none());
        assert!(heads.skin(&value).is_none());
        assert_eq!(asked.try_iter().count(), 1);
        let image = Image {
            width: 64,
            height: 64,
            rgba: vec![255; 64 * 64 * 4],
        };
        heads
            .done_tx
            .send(Done {
                hash: "ab12".into(),
                image: Some(image),
                cape: false,
            })
            .unwrap();
        let hash = heads.skin(&value).map(|(hash, _)| hash.to_string());
        assert_eq!(hash.as_deref(), Some("ab12"));
    }

    #[test]
    fn other_values_ask_for_nothing() {
        let mut heads = HeadIcons::default();
        let (jobs, asked) = channel();
        heads.jobs = Some(jobs);
        for value in ["", "%%%", &property("http://example.org/texture/ab12")] {
            assert!(heads.skin(value).is_none());
        }
        assert_eq!(asked.try_iter().count(), 0);
        for n in 0..MAX_HEADS * 2 {
            heads.skin(&n.to_string());
        }
        assert!(heads.named.len() <= MAX_HEADS);
    }

    /// A menu may change its heads every tick.
    #[test]
    fn nothing_new_is_asked_for_while_the_limit_waits() {
        let mut heads = HeadIcons::default();
        let (jobs, asked) = channel();
        heads.jobs = Some(jobs);
        let head = |n: usize| property(&format!("http://textures.minecraft.net/texture/{n:x}"));
        for n in 0..MAX_HEADS * 3 {
            assert!(heads.skin(&head(n)).is_none());
        }
        assert_eq!(asked.try_iter().count(), MAX_HEADS);
        assert_eq!(heads.states.len(), MAX_HEADS);
        let loaded = Done {
            hash: "0".into(),
            image: None,
            cape: false,
        };
        heads.done_tx.send(loaded).unwrap();
        assert!(heads.skin(&head(MAX_HEADS * 3)).is_none());
        assert_eq!(asked.try_iter().count(), 1);
        assert_eq!(heads.states.len(), MAX_HEADS);
    }
}
