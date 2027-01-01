//! What a save could not write is kept here and tried again until it works, also after the world is
//! closed.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use mako_protocol::packet::Packet;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::clientbound::SystemChat;

use super::super::commands::{compound, string};
use super::super::save::{SaveTarget, read_meta};
use super::super::session::Phase;
use super::State;
use crate::failed_saves::{
    FIRST_RETRY, LastSave, NEXT_RETRY, SAVED_AGAIN, StillSaving, TOO_LARGE, failed_line,
    forget_ended, next_pause,
};
use crate::save::{SaveError, SaveLock, write_atomic};

/// A file of a world and what it is to hold.
#[derive(Debug)]
pub(in crate::v774) struct WorldFile {
    path: PathBuf,
    what: &'static str,
    /// It lies in a folder of the world that may not be there yet.
    folder: Option<&'static str>,
    /// In the world file, the time that tells this save from all others.
    played: Option<i64>,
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
            played: None,
            content,
        }
    }

    pub fn empty(path: PathBuf, what: &'static str) -> Self {
        Self {
            path,
            what,
            folder: None,
            played: None,
            content: Content::Nothing,
        }
    }

    pub fn in_folder(self, what: &'static str) -> Self {
        Self {
            folder: Some(what),
            ..self
        }
    }

    pub fn played(self, last_played: i64) -> Self {
        Self {
            played: Some(last_played),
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
    /// `last_played` in the world file as this game read or wrote it last.
    played: Option<i64>,
}

impl Unsaved {
    /// For a world that was opened with this `last_played` in its file.
    pub fn of_world(last_played: i64) -> Self {
        Self {
            played: Some(last_played),
            ..Self::default()
        }
    }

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
        match file.write() {
            Ok(()) => self.played = file.played.or(self.played),
            Err(error) => {
                self.error.get_or_insert(error);
                let round = self.round;
                self.files.push(Kept { file, round });
            }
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

    /// Tries again while the world is open and waits for it.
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

    /// Tries again when the world is closed. Before each file it looks whose save is in the folder:
    /// meanwhile the drive can have been at another PC, or a backup was copied back.
    fn retry_closed(&mut self, dir: &Path, created: i64) -> Result<(), Stopped> {
        self.error = None;
        let trying = self.files.iter().find_map(|kept| kept.file.played);
        let mut files = std::mem::take(&mut self.files).into_iter();
        while let Some(kept) = files.next() {
            let ours = [self.played, trying];
            let found = match whose(dir, created, ours) {
                Ok(()) => kept.file.write(),
                Err(stopped) => {
                    self.files.push(kept);
                    self.files.extend(files);
                    return Err(stopped);
                }
            };
            match found {
                Ok(()) => self.played = kept.file.played.or(self.played),
                Err(error) => {
                    self.error.get_or_insert(error);
                    self.files.push(kept);
                }
            }
        }
        self.error
            .take()
            .map_or(Ok(()), |error| Err(Stopped::Failed(error)))
    }

    /// Looks whether the folder still holds the world made at `created` as it was saved last.
    fn is_ours(&self, dir: &Path, created: i64) -> Result<(), Stopped> {
        let trying = self.files.iter().find_map(|kept| kept.file.played);
        whose(dir, created, [self.played, trying])
    }

    /// How long until the next try.
    #[cfg(test)]
    pub fn next_try(&self) -> Option<Duration> {
        let due = self.failing.as_ref()?.due;
        Some(due.saturating_duration_since(Instant::now()))
    }

    fn can_work(&self) -> bool {
        let impossible = |kept: &Kept| matches!(kept.file.content, Content::Impossible(_));
        !self.files.iter().all(impossible)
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

/// Answers how the last save of a closed world went. What it could not write lives on here, with
/// the lock of the world, until it is written.
pub(super) fn close(
    save: Option<SaveTarget>,
    error: Option<SaveError>,
    answer: &Sender<Option<SaveError>>,
) {
    let Some(target) = save else {
        let _ = answer.send(None);
        return;
    };
    let Some(error) = error else {
        forget_ended(target.dir());
        drop(target);
        let _ = answer.send(None);
        return;
    };
    let (mut unsaved, mut lock, dir, meta) = target.into_unsaved();
    let world = StillSaving::new(&meta.name, &dir, &error);
    if !unsaved.can_work() {
        drop(lock);
        world.end(LastSave::GivenUp);
        let _ = answer.send(Some(error));
        return;
    }
    log::error!("the world {} is closed but not saved yet", meta.name);
    let _ = answer.send(Some(error));
    let mut wait = FIRST_RETRY;
    let mut state = LastSave::Saved;
    while unsaved.can_work() {
        std::thread::sleep(wait);
        wait = NEXT_RETRY;
        let tried = unsaved
            .is_ours(&dir, meta.created)
            .and_then(|()| lock_again(&mut lock, &dir).map_err(Stopped::Failed))
            .and_then(|()| unsaved.retry_closed(&dir, meta.created));
        match tried {
            Ok(()) => {}
            Err(Stopped::Failed(error)) => world.failed(&error),
            Err(Stopped::NotOurs) => {
                log::error!("the world {} was changed or deleted meanwhile", meta.name);
                state = LastSave::Overtaken;
                break;
            }
        }
    }
    if state == LastSave::Saved && !unsaved.is_empty() {
        state = LastSave::GivenUp;
    }
    drop(lock);
    world.end(state);
}

enum Stopped {
    Failed(SaveError),
    /// The folder is gone or holds the save of somebody else. The old files must not get into it.
    NotOurs,
}

/// `ours` are the times of the saves that this game made or is making. The clock of a PC can be set
/// back, so whether another time is later says nothing.
fn whose(dir: &Path, created: i64, ours: [Option<i64>; 2]) -> Result<(), Stopped> {
    match read_meta(dir) {
        Ok(meta) if meta.created == created && ours.contains(&Some(meta.last_played)) => Ok(()),
        Err(error @ SaveError::Io { .. }) => {
            let gone = matches!(&error, SaveError::Io { source, .. }
                if source.kind() == ErrorKind::NotFound);
            // A whole drive that is gone can come back.
            if gone && dir.parent().is_some_and(Path::is_dir) {
                return Err(Stopped::NotOurs);
            }
            Err(Stopped::Failed(error))
        }
        Ok(_) | Err(_) => Err(Stopped::NotOurs),
    }
}

/// The lock of a drive that was pulled out is gone with it, and the world can be open elsewhere.
fn lock_again(lock: &mut SaveLock, dir: &Path) -> Result<(), SaveError> {
    if !lock.still_holds(dir) {
        *lock = SaveLock::acquire(dir)?;
    }
    Ok(())
}
