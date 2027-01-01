//! What a save could not write is kept here and tried again until it works.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use mako_protocol::packet::Packet;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::clientbound::SystemChat;

use super::super::commands::{compound, string};
use super::super::session::Phase;
use super::State;
use crate::failed_saves::{FIRST_RETRY, SAVED_AGAIN, TOO_LARGE, failed_line, next_pause};
use crate::save::{SaveError, write_atomic};

/// A file of a world and what it is to hold.
#[derive(Debug)]
pub(in crate::v774) struct WorldFile {
    path: PathBuf,
    what: &'static str,
    /// It lies in a folder of the world that may not be there yet.
    folder: Option<&'static str>,
    content: Content,
}

#[derive(Debug)]
enum Content {
    Bytes(Vec<u8>),
    /// A file that would be empty goes away.
    Nothing,
    /// The reason why there is nothing to write.
    Impossible(&'static str),
}

impl WorldFile {
    pub fn new(path: PathBuf, what: &'static str, bytes: Result<Vec<u8>, SaveError>) -> Self {
        let content = match bytes {
            Ok(bytes) => Content::Bytes(bytes),
            Err(SaveError::Damaged { reason, .. }) => Content::Impossible(reason),
            Err(_) => Content::Impossible("it cannot be written"),
        };
        Self {
            path,
            what,
            folder: None,
            content,
        }
    }

    pub fn empty(path: PathBuf, what: &'static str) -> Self {
        Self {
            path,
            what,
            folder: None,
            content: Content::Nothing,
        }
    }

    pub fn in_folder(self, what: &'static str) -> Self {
        Self {
            folder: Some(what),
            ..self
        }
    }

    /// Refuses more bytes than are read again.
    pub fn at_most(mut self, bytes: u64) -> Self {
        if matches!(&self.content, Content::Bytes(content) if content.len() as u64 > bytes) {
            self.content = Content::Impossible(TOO_LARGE);
        }
        self
    }

    pub fn write(&self) -> Result<(), SaveError> {
        match &self.content {
            Content::Bytes(bytes) => {
                if let (Some(what), Some(folder)) = (self.folder, self.path.parent())
                    && let Err(error) = fs::create_dir(folder)
                    && error.kind() != ErrorKind::AlreadyExists
                {
                    return Err(SaveError::io(what)(error));
                }
                write_atomic(&self.path, bytes, self.what)
            }
            Content::Nothing => match fs::remove_file(&self.path) {
                Err(error) if error.kind() != ErrorKind::NotFound => {
                    Err(SaveError::io(self.what)(error))
                }
                _ => Ok(()),
            },
            Content::Impossible(reason) => Err(SaveError::damaged(self.what, reason)),
        }
    }
}

#[derive(Debug)]
struct Failing {
    /// What the player reads about it.
    line: String,
    /// When it is tried again.
    due: Instant,
    /// A try of its own has failed as well. What works a second later is not worth a line.
    lasts: bool,
}

#[derive(Debug)]
struct Kept {
    file: WorldFile,
    /// The save that tried it last.
    round: u64,
}

/// The files that are not written yet, each with the content of the save that failed: a newer one
/// for one file alone would not fit the others.
#[derive(Debug, Default)]
pub(in crate::v774) struct Unsaved {
    files: Vec<Kept>,
    round: u64,
    /// The first error of this round.
    error: Option<SaveError>,
    /// Since the last round failed.
    failing: Option<Failing>,
    /// How long it waited last, or waits now.
    pause: Duration,
}

impl Unsaved {
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// What `path` will hold.
    pub fn bytes(&self, path: &Path) -> Option<&[u8]> {
        let kept = self.files.iter().find(|kept| kept.file.path == path)?;
        match &kept.file.content {
            Content::Bytes(bytes) => Some(bytes),
            Content::Nothing | Content::Impossible(_) => None,
        }
    }

    /// Writes a file, in place of what was kept for it. Every save ends with [`Self::finish`].
    pub fn write(&mut self, file: WorldFile) {
        self.files.retain(|kept| kept.file.path != file.path);
        if let Err(error) = file.write() {
            self.error.get_or_insert(error);
            let round = self.round;
            self.files.push(Kept { file, round });
        }
    }

    /// Tries again what is left of earlier saves. Hands back why something is still missing.
    pub fn finish(&mut self) -> Option<SaveError> {
        let round = self.round;
        let older: Vec<Kept> = self
            .files
            .extract_if(.., |kept| kept.round != round)
            .collect();
        for kept in older {
            self.write(kept.file);
        }
        self.round += 1;
        let Some(error) = self.error.take() else {
            if self.failing.take().is_some() {
                log::info!("the 1.21.11 world is saved again");
            }
            return None;
        };
        let line = failed_line(&error);
        if let Some(failing) = &mut self.failing {
            failing.line = line;
        } else {
            log::error!("the 1.21.11 world is not fully saved: {error}");
            self.pause = FIRST_RETRY;
            self.failing = Some(Failing {
                line,
                due: Instant::now() + FIRST_RETRY,
                lasts: false,
            });
        }
        Some(error)
    }

    /// Tries again when it is time, while the world waits for it.
    fn retry(&mut self) -> Option<SaveError> {
        let begun = Instant::now();
        let failed = self.finish();
        if let Some(failing) = &mut self.failing {
            self.pause = next_pause(self.pause, begun.elapsed());
            failing.due = Instant::now() + self.pause;
            failing.lasts = true;
        }
        failed
    }

    /// How long until the next try.
    #[cfg(test)]
    pub fn next_try(&self) -> Option<Duration> {
        let due = self.failing.as_ref()?.due;
        Some(due.saturating_duration_since(Instant::now()))
    }
}

impl State {
    /// Tries again what could not be saved, when it is time, and tells the player whose world it is.
    /// A guest can do nothing about it.
    pub(super) fn look_after_the_save(&mut self) {
        let Some(target) = &mut self.save else {
            return;
        };
        let due = |failing: &Failing| failing.due <= Instant::now();
        if target.unsaved.failing.as_ref().is_some_and(due) {
            self.save_error = target.unsaved.retry();
        }
        let lasts = target.unsaved.failing.as_ref().filter(|it| it.lasts);
        let told = lasts.map_or(SAVED_AGAIN, |failing| &failing.line);
        for peer in self.peers.values_mut() {
            if peer.session.is_guest()
                || peer.session.phase() != Phase::Play
                || peer.told_unsaved == lasts.is_some()
            {
                continue;
            }
            peer.told_unsaved = lasts.is_some();
            let line = SystemChat {
                content: of_mako(told),
                action_bar: false,
            };
            if let Ok(payload) = line.encode() {
                let _ = peer.tx.send(payload);
            }
        }
    }
}

fn of_mako(line: &str) -> Nbt {
    let name = compound(vec![
        ("text", string("[Mako]")),
        ("color", string("yellow")),
    ]);
    let line = compound(vec![("text", string(&format!(" {line}")))]);
    compound(vec![
        ("text", string("")),
        ("extra", Nbt::List(vec![name, line])),
    ])
}
