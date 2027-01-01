//! The list of closed worlds that are not saved. It belongs to the process, so this is one test in
//! a process of its own.
#![allow(clippy::unwrap_used)]

use std::io::ErrorKind;
use std::path::Path;
use std::time::{Duration, Instant};

use mako_integrated_server::{
    LastSave, NEXT_RETRY, SaveError, StillSaving, ask_before_quit, told, unsaved_worlds,
    wait_for_unsaved,
};

fn error(kind: ErrorKind) -> SaveError {
    SaveError::Io {
        what: "chunk file",
        source: kind.into(),
    }
}

fn notices() -> Vec<String> {
    unsaved_worlds().iter().map(|w| w.notice()).collect()
}

#[test]
fn closed_worlds_are_listed_asked_about_and_waited_for() {
    const SHORT: Duration = Duration::from_millis(50);
    assert!(ask_before_quit().is_none());
    assert!(wait_for_unsaved(NEXT_RETRY), "nothing to wait for");

    let first = StillSaving::new("A", Path::new("a"), &error(ErrorKind::StorageFull));
    let second = StillSaving::new("B", Path::new("b"), &error(ErrorKind::StorageFull));
    first.failed(&error(ErrorKind::PermissionDenied));
    let in_use = "another program uses the chunk file, or the folder is write-protected";
    let trying = [
        format!("'A' could not be saved: {in_use}. Mako keeps trying."),
        "'B' could not be saved: the disk is full. Mako keeps trying.".into(),
    ];
    assert_eq!(notices(), trying);

    // One question for all of them, and a new one for a world that fails later.
    let asked = ask_before_quit().unwrap().notice();
    let question = format!("'A' is not saved: {in_use}. Close again to quit anyway.");
    assert_eq!(asked, question);
    assert!(ask_before_quit().is_none());
    let third = StillSaving::new("C", Path::new("c"), &error(ErrorKind::StorageFull));
    assert_eq!(ask_before_quit().unwrap().name, "C");

    assert!(!wait_for_unsaved(SHORT), "three are not saved");
    for world in unsaved_worlds() {
        told(&world);
    }
    assert_eq!(unsaved_worlds().len(), 3, "still trying");

    first.end(LastSave::Saved);
    third.end(LastSave::GivenUp);
    assert_eq!(notices()[0], "'A' is saved now.");
    for world in unsaved_worlds() {
        told(&world);
    }
    assert_eq!(unsaved_worlds().len(), 1);

    // Who waits for the end does not wait for the next try as well.
    let begun = Instant::now();
    let saver = std::thread::spawn(move || {
        second.wait(NEXT_RETRY * 4);
        second.end(LastSave::Saved);
    });
    std::thread::sleep(SHORT);
    assert!(wait_for_unsaved(NEXT_RETRY * 4));
    assert!(begun.elapsed() < NEXT_RETRY);
    saver.join().unwrap();

    // The same world failed once more; a thread that dies takes its entry along.
    let again = StillSaving::new("B", Path::new("b"), &error(ErrorKind::StorageFull));
    assert_eq!(unsaved_worlds().len(), 1);
    assert_eq!(unsaved_worlds()[0].state, LastSave::Trying);
    drop(again);
    assert!(unsaved_worlds().is_empty());
}
