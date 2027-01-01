//! Worlds whose last save failed: the words for the player, the times between the tries and the list
//! of worlds that are closed but not saved yet. Both versions use it.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::save::SaveError;

/// How long after the first failure a save is tried again, and how long after each later one.
pub const FIRST_RETRY: Duration = Duration::from_secs(1);
pub const NEXT_RETRY: Duration = Duration::from_secs(5);
/// A try that the running world had to wait for is made less and less often, down to this.
const LONGEST_PAUSE: Duration = Duration::from_secs(45);
/// What nobody notices: one tick.
const SHORT_TRY: Duration = Duration::from_millis(50);
/// How long the end of the process waits for worlds that are not saved yet.
pub const WAIT_AT_END: Duration = Duration::from_secs(10);

pub(crate) const TOO_LARGE: &str = "it would be too large";

/// Another program has the file open, or a part of it locked.
const SHARING_VIOLATION: i32 = 32;
const LOCK_VIOLATION: i32 = 33;

/// The pause after a try that `took` so long and came after the pause `last`.
pub fn next_pause(last: Duration, took: Duration) -> Duration {
    if took < SHORT_TRY || last < NEXT_RETRY {
        NEXT_RETRY
    } else {
        (last * 2).min(LONGEST_PAUSE)
    }
}

/// Why a save failed, in words that do not change with the language of the PC.
pub fn save_reason(error: &SaveError) -> String {
    match error {
        SaveError::Io { what, source } => {
            let shared = cfg!(windows)
                && matches!(
                    source.raw_os_error(),
                    Some(SHARING_VIOLATION | LOCK_VIOLATION)
                );
            match source.kind() {
                ErrorKind::StorageFull | ErrorKind::QuotaExceeded => "the disk is full".into(),
                ErrorKind::PermissionDenied
                | ErrorKind::ResourceBusy
                | ErrorKind::ReadOnlyFilesystem => in_use(what),
                _ if shared => in_use(what),
                _ => format!("cannot access the {what} ({source})"),
            }
        }
        SaveError::Damaged { what, reason } if *reason == TOO_LARGE => {
            format!("the {what} would be too large")
        }
        SaveError::Damaged { what, reason } => format!("cannot access the {what} ({reason})"),
        other => other.to_string(),
    }
}

fn in_use(what: &str) -> String {
    format!("another program uses the {what}, or the folder is write-protected")
}

/// The line in the chat when a save works again after [`failed_line`].
pub const SAVED_AGAIN: &str = "This world is saved again.";

/// The line in the chat when a save fails for longer than a moment.
pub fn failed_line(error: &SaveError) -> String {
    let too_large = matches!(error, SaveError::Damaged { reason, .. } if *reason == TOO_LARGE);
    let goes_on = if too_large { "" } else { " Mako keeps trying." };
    format!(
        "This world could not be saved: {}.{goes_on}",
        save_reason(error)
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastSave {
    Trying,
    Saved,
    /// Trying again cannot help.
    GivenUp,
    /// The folder is gone or holds another save, which must not be replaced.
    Overtaken,
}

/// A closed world whose last save failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsavedWorld {
    id: u64,
    pub name: String,
    pub dir: PathBuf,
    pub reason: String,
    pub state: LastSave,
    /// The player was asked whether to quit without it.
    asked: bool,
}

impl UnsavedWorld {
    /// The line for the list of worlds.
    pub fn notice(&self) -> String {
        let Self { name, reason, .. } = self;
        match self.state {
            LastSave::Saved => format!("'{name}' is saved now."),
            _ if self.asked => {
                format!("'{name}' is not saved: {reason}. Close again to quit anyway.")
            }
            LastSave::Trying => {
                format!("'{name}' could not be saved: {reason}. Mako keeps trying.")
            }
            LastSave::GivenUp => format!("'{name}' could not be saved: {reason}."),
            LastSave::Overtaken => format!(
                "'{name}' was changed or deleted by something else before it was saved. \
                 Some or all of what was played here last is missing."
            ),
        }
    }
}

struct List {
    worlds: Vec<UnsavedWorld>,
    next_id: u64,
    /// The process ends as soon as everything is saved.
    hurry: bool,
}

impl List {
    fn tries(&self) -> bool {
        let mut worlds = self.worlds.iter();
        worlds.any(|world| world.state == LastSave::Trying)
    }
}

static LIST: Mutex<List> = Mutex::new(List {
    worlds: Vec::new(),
    next_id: 0,
    hurry: false,
});
static CHANGED: Condvar = Condvar::new();

fn list() -> MutexGuard<'static, List> {
    LIST.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The place in the list of a world that somebody still tries to save. It leaves the list with its
/// owner, unless that said how it ended.
#[derive(Debug)]
pub struct StillSaving {
    id: u64,
    ended: bool,
}

impl StillSaving {
    pub fn new(name: &str, dir: &Path, error: &SaveError) -> Self {
        let mut list = list();
        let id = list.next_id;
        list.next_id += 1;
        list.worlds.retain(|world| world.dir != dir);
        list.worlds.push(UnsavedWorld {
            id,
            name: name.to_owned(),
            dir: dir.to_owned(),
            reason: save_reason(error),
            state: LastSave::Trying,
            asked: false,
        });
        Self { id, ended: false }
    }

    /// Sleeps until the next try. Somebody who waits in [`wait_for_unsaved`] cuts it short.
    pub fn wait(&self, time: Duration) {
        let list = list();
        let hurry = list.hurry;
        let time = if hurry { time.min(FIRST_RETRY) } else { time };
        drop(CHANGED.wait_timeout_while(list, time, |list| list.hurry == hurry));
    }

    fn change(&self, change: impl FnOnce(&mut UnsavedWorld)) {
        if let Some(world) = list().worlds.iter_mut().find(|world| world.id == self.id) {
            change(world);
        }
        CHANGED.notify_all();
    }

    pub fn failed(&self, error: &SaveError) {
        let reason = save_reason(error);
        self.change(|world| world.reason = reason);
    }

    /// Call it when the world can be opened again.
    pub fn end(mut self, state: LastSave) {
        self.ended = true;
        self.change(|world| {
            world.state = state;
            if state == LastSave::Overtaken {
                world.reason = "something else changed or deleted it".into();
            }
        });
    }
}

impl Drop for StillSaving {
    fn drop(&mut self) {
        if !self.ended {
            list().worlds.retain(|world| world.id != self.id);
            CHANGED.notify_all();
        }
    }
}

/// The closed worlds that are not saved, and those that no [`told`] came for.
pub fn unsaved_worlds() -> Vec<UnsavedWorld> {
    list().worlds.clone()
}

/// The player has seen how the save of `world` ended.
pub fn told(world: &UnsavedWorld) {
    let ended = |other: &UnsavedWorld| other.id == world.id && other.state != LastSave::Trying;
    list().worlds.retain(|other| !ended(other));
}

/// The world in `dir` is open again or saved: how an earlier save of it ended counts no more.
pub fn forget_ended(dir: &Path) {
    let ended = |world: &UnsavedWorld| world.dir == dir && world.state != LastSave::Trying;
    list().worlds.retain(|world| !ended(world));
}

/// Whether the end of the process has to wait for a world.
pub fn saves_go_on() -> bool {
    list().tries()
}

/// A world that would not be saved if the game ended now. Asks only once: who quits again knows.
pub fn ask_before_quit() -> Option<UnsavedWorld> {
    let mut list = list();
    let unsaved = |world: &&mut UnsavedWorld| world.state != LastSave::Saved && !world.asked;
    let mut first = None;
    for world in list.worlds.iter_mut().filter(unsaved) {
        world.asked = true;
        first.get_or_insert_with(|| world.clone());
    }
    first
}

/// Waits at most `time` until every closed world is saved, before the process ends and with it all
/// that is not. True when nothing is lost.
pub fn wait_for_unsaved(time: Duration) -> bool {
    let mut list = list();
    if !list.tries() {
        return true;
    }
    list.hurry = true;
    CHANGED.notify_all();
    let (mut list, _) = CHANGED
        .wait_timeout_while(list, time, |list| list.tries())
        .unwrap_or_else(PoisonError::into_inner);
    list.hurry = false;
    let trying = list.worlds.iter().filter(|w| w.state == LastSave::Trying);
    for world in trying {
        log::error!("the world {} is not saved: {}", world.name, world.reason);
    }
    !list.tries()
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    fn reason(source: io::Error) -> String {
        save_reason(&SaveError::io("chunk file")(source))
    }

    #[test]
    fn a_failed_save_has_a_reason_that_the_player_can_read() {
        const IN_USE: &str =
            "another program uses the chunk file, or the folder is write-protected";
        for (kind, words) in [
            (ErrorKind::StorageFull, "the disk is full"),
            (ErrorKind::QuotaExceeded, "the disk is full"),
            (ErrorKind::PermissionDenied, IN_USE),
            (ErrorKind::ResourceBusy, IN_USE),
            (ErrorKind::ReadOnlyFilesystem, IN_USE),
        ] {
            assert_eq!(reason(kind.into()), words, "{kind:?}");
        }
        assert_eq!(
            reason(io::Error::other("a loose cable")),
            "cannot access the chunk file (a loose cable)"
        );
        let too_large = SaveError::damaged("container file", TOO_LARGE);
        assert_eq!(
            failed_line(&too_large),
            "This world could not be saved: the container file would be too large."
        );
        assert_eq!(
            failed_line(&SaveError::io("chunk file")(ErrorKind::StorageFull.into())),
            "This world could not be saved: the disk is full. Mako keeps trying."
        );
        assert_eq!(
            save_reason(&too_large),
            "the container file would be too large"
        );
        assert_eq!(
            save_reason(&SaveError::damaged(
                "chunk file",
                "a block state has no name"
            )),
            "cannot access the chunk file (a block state has no name)"
        );
    }

    #[test]
    fn long_tries_are_made_less_often() {
        let (long, short) = (Duration::from_millis(120), Duration::from_millis(3));
        let mut pauses = vec![FIRST_RETRY];
        for _ in 0..6 {
            pauses.push(next_pause(pauses[pauses.len() - 1], long));
        }
        let pauses: Vec<u64> = pauses.iter().map(Duration::as_secs).collect();
        assert_eq!(pauses, [1, 5, 10, 20, 40, 45, 45]);
        assert_eq!(next_pause(LONGEST_PAUSE, short), NEXT_RETRY);
    }

    /// The numbers of the system itself, as a full or busy disk gives them.
    #[test]
    fn the_errors_of_the_system_have_the_same_reasons() {
        #[cfg(windows)]
        let (full, busy) = ([112, 39, 1295], [5, 19, 32, 33]);
        #[cfg(target_os = "linux")]
        let (full, busy) = ([28, 122], [13, 1, 16, 30]);
        #[cfg(any(windows, target_os = "linux"))]
        {
            for code in full {
                let words = reason(io::Error::from_raw_os_error(code));
                assert_eq!(words, "the disk is full", "error {code}");
            }
            for code in busy {
                let words = reason(io::Error::from_raw_os_error(code));
                assert!(words.starts_with("another program uses"), "{code}: {words}");
            }
        }
    }
}
