#![allow(warnings, clippy::all)]

#[test]
fn zz_mutants() {
    if std::env::var("MUT").is_ok() {
        return;
    }
    let run = |fault: u32| {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["v774::effects", "v774::session::effects", "v774::session::food", "v774::vitals", "v774::damage_types", "v774::save", "v774::server::players"])
            .args(["--skip", "zz_mutants", "--test-threads", "4"])
            .env("MUT", fault.to_string())
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let mut failed: Vec<String> = text
            .lines()
            .filter(|line| line.starts_with("test ") && line.ends_with("FAILED"))
            .map(|line| line.rsplit("::").next().unwrap().trim_start_matches("test ").replace(" ... FAILED", ""))
            .collect();
        if !out.status.success() && failed.is_empty() {
            failed.push("CRASH".into());
        }
        failed
    };
    println!("MUTREPORT lib without: {:?}", run(0));
    for fault in [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 55, 56, 57, 58, 59, 61, 62, 63, 64, 65, 66, 69, 70, 72, 73, 76, 77, 78, 79, 80, 81, 82] {
        println!("MUTREPORT lib {fault}: {:?}", run(fault));
    }
    panic!("the report is complete");
}
