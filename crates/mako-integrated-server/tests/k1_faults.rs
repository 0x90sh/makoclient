//! Trial only: which tests notice which built in fault.

use std::process::Command;

const FAULTS: &[u32] = &[
    26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 37, 38, 40, 42, 44, 45, 47,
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
