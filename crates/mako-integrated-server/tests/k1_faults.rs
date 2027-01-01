//! Trial only: which tests notice which built in fault.

use std::process::Command;

const FAULTS: &[u32] = &[
    0, 1, 2, 3, 4, 5, 7, 8, 9, 10, 11, 13, 14, 15, 16, 17, 20, 23, 24, 25,
];

#[test]
fn k1_every_fault() {
    let mut found = String::new();
    for fault in FAULTS {
        let run = Command::new("cargo")
            .args(["nextest", "run", "-p", "mako-integrated-server"])
            .args(["--no-fail-fast", "--color", "never", "-E"])
            .arg("not binary(k1_faults) & not test(/x[0-9]_/) & not test(water_hurts_only)")
            .env("K1_FAULT", fault.to_string())
            .env_remove("LD_LIBRARY_PATH")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&run.stderr);
        let mut failed: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("FAIL") || line.starts_with("Summary"))
            .collect();
        failed.sort_unstable();
        failed.dedup();
        found += &format!("FAULT {fault}: {failed:#?}\n");
    }
    panic!("RESULT\n{found}");
}
