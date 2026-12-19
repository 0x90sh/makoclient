//! A panic in the real client binary, run as a child process: the crash report lands in the config
//! folder and the client's log (what the launcher saves as `client.log`) shows the panic, for the
//! 1.8.9 and the 1.21.11 game alike. The panic is requested with `MAKO_TEST_PANIC=<stage>`, which
//! only debug and dev builds honour.
#![cfg(any(debug_assertions, feature = "dev"))]
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::process::{Command, Output};

fn run(stage: &str, extra: &[&str], config: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mako-client"))
        .args(extra)
        .args([
            "--headless",
            "--connect",
            "127.0.0.1:1",
            "--seconds",
            "1",
            "--no-crash-reports",
        ])
        .env("MAKO_CONFIG_DIR", config)
        .env("MAKO_TEST_PANIC", stage)
        .env_remove("RUST_LOG")
        .output()
        .unwrap()
}

/// The report's single file and the labels of its lines (everything before the first colon).
fn report(config: &Path) -> (String, Vec<String>) {
    let dir = config.join("crash-reports");
    let files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1, "one report in {}", dir.display());
    let name = files[0].file_name().unwrap().to_string_lossy().into_owned();
    assert!(
        name.starts_with("crash-") && name.ends_with("-client.txt"),
        "report name {name}"
    );
    let text = std::fs::read_to_string(&files[0]).unwrap();
    let labels = text
        .lines()
        .take_while(|line| !line.is_empty())
        .map(|line| line.split(':').next().unwrap().to_owned())
        .collect();
    (text, labels)
}

fn check(stage: &str, extra: &[&str], starting: &str) -> Vec<String> {
    let config = tempfile::tempdir().unwrap();
    let output = run(stage, extra, config.path());
    assert!(!output.status.success(), "a panic ends the process");
    let log = String::from_utf8_lossy(&output.stderr);
    // The log the launcher keeps: the line before the panic, the panic and where the report is.
    assert!(log.contains(starting), "log has the start line:\n{log}");
    assert!(
        log.contains(&format!(
            "test panic requested by MAKO_TEST_PANIC ({stage})"
        )),
        "log has the panic:\n{log}"
    );
    assert!(
        log.contains("Mako Client crashed. The report is saved in"),
        "log says where the report is:\n{log}"
    );
    let (text, labels) = report(config.path());
    assert!(text.starts_with("---- Mako Client crash report ----"));
    assert!(text.contains(&format!(
        "Message: test panic requested by MAKO_TEST_PANIC ({stage})"
    )));
    assert!(text.contains("Location: ") && text.contains("lib.rs"));
    assert!(text.contains("Thread: main"));
    assert!(text.contains("\nBacktrace:\n"));
    // The report carries the log lines written before the panic.
    let tail = text.split("Last client log lines:\n").nth(1).unwrap();
    assert!(tail.contains(starting), "report log tail:\n{tail}");
    assert!(tail.contains(&format!("test panic requested at stage {stage}")));
    // No environment, arguments or address leak into the report.
    assert!(!text.contains("127.0.0.1"));
    assert!(!text.contains("MAKO_CONFIG_DIR"));
    labels
}

#[test]
fn a_panic_in_the_1_8_9_game_writes_the_report_and_the_log() {
    check("1.8.9", &[], "starting the 1.8.9 headless game");
}

#[test]
fn a_panic_in_the_1_21_11_game_writes_the_report_and_the_log() {
    check(
        "1.21.11",
        &["--game-version", "1.21.11"],
        "starting the 1.21.11 headless game",
    );
}

#[test]
fn both_games_write_the_same_report_layout() {
    let old = check("1.8.9", &[], "starting the 1.8.9 headless game");
    let new = check(
        "1.21.11",
        &["--game-version", "1.21.11"],
        "starting the 1.21.11 headless game",
    );
    assert_eq!(old, new);
    assert_eq!(
        old,
        [
            "---- Mako Client crash report ----",
            "Time",
            "Client version",
            "Git commit",
            "OS",
            "GPU",
            "Thread",
            "Message",
            "Location"
        ]
    );
}
