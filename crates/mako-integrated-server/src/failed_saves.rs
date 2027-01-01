//! Worlds whose last save failed: the words for the player and the times between the
//! tries. Both versions use it.

use std::io::ErrorKind;
use std::time::Duration;

use crate::save::SaveError;

/// How long after the first failure a save is tried again, and how long after each later one.
pub const FIRST_RETRY: Duration = Duration::from_secs(1);
pub const NEXT_RETRY: Duration = Duration::from_secs(5);
/// A try that the running world had to wait for is made less and less often, down to this.
const LONGEST_PAUSE: Duration = Duration::from_secs(45);
/// What nobody notices: one tick.
const SHORT_TRY: Duration = Duration::from_millis(50);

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
