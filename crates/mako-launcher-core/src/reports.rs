use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use thiserror::Error;

pub const REPORT_VERSION: &str = "1.21.11";
const MIN_JAVA: u32 = 21;
const REPORT_FILES: [&str; 3] = ["blocks.json", "items.json", "registries.json"];
const REQUIRED_FILES: [&str; 2] = ["blocks.json", "items.json"];
const BIOME_REPORT: &str = "biome_parameters/minecraft/overworld.json";
const MAX_REPORT_BYTES: u64 = 256 * 1024 * 1024;
const RUN_LIMIT: Duration = Duration::from_secs(600);
const POLL: Duration = Duration::from_millis(100);
const LOG_TAIL: usize = 600;

#[derive(Debug, Error)]
pub enum ReportError {
    #[error(
        "Minecraft 1.21.11 needs Java {MIN_JAVA} or newer once, to build its block list. {0} Install Java {MIN_JAVA} (for example Temurin from adoptium.net), then press Play again."
    )]
    NoJava(String),
    #[error("Mojang's data generator failed: {0}")]
    Generator(String),
    #[error("the data generator did not write {0}")]
    Missing(&'static str),
    #[error("{0} is larger than {MAX_REPORT_BYTES} bytes")]
    TooLarge(String),
    #[error("download was cancelled")]
    Cancelled,
    #[error("disk error: {0}")]
    Io(#[from] std::io::Error),
}

pub fn required(version_id: &str) -> bool {
    version_id == REPORT_VERSION
}

pub fn reports_dir(minecraft_dir: &Path, version_id: &str) -> PathBuf {
    minecraft_dir
        .join("versions")
        .join(version_id)
        .join("reports")
}

pub fn present(minecraft_dir: &Path, version_id: &str) -> bool {
    let dir = reports_dir(minecraft_dir, version_id);
    REQUIRED_FILES.iter().all(|name| dir.join(name).is_file())
        && (!wants_biomes() || dir.join(BIOME_REPORT).is_file())
}

fn wants_biomes() -> bool {
    std::env::var_os("MAKO_VANILLA_WORLDGEN").is_some_and(|value| value == "1")
}

pub fn parse_java_major(output: &str) -> Option<u32> {
    let after = output.split("version \"").nth(1)?;
    let raw = after.split('"').next()?;
    let mut parts = raw.split(['.', '_', '-', '+']);
    let first: u32 = parts.next()?.parse().ok()?;
    if first == 1 {
        parts.next()?.parse().ok()
    } else {
        Some(first)
    }
}

fn quiet(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn java_major(java: &Path) -> Option<u32> {
    let output = quiet(Command::new(java).arg("-version")).output().ok()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    parse_java_major(&text)
}

fn candidates() -> Vec<PathBuf> {
    let exe = format!("java{}", std::env::consts::EXE_SUFFIX);
    let mut list = Vec::new();
    if let Some(value) = std::env::var_os("MAKO_JAVA").filter(|v| !v.is_empty()) {
        list.push(PathBuf::from(value));
    }
    if let Some(value) = std::env::var_os("JAVA_HOME").filter(|v| !v.is_empty()) {
        list.push(PathBuf::from(value).join("bin").join(&exe));
    }
    #[cfg(target_os = "macos")]
    list.extend(mac_places(
        mac_java_home().as_deref(),
        std::env::var_os("HOME").map(PathBuf::from).as_deref(),
    ));
    list.push(PathBuf::from(&exe));
    #[cfg(not(target_os = "macos"))]
    for runtime in minecraft_runtimes() {
        list.extend(minecraft_java(&runtime, &exe));
    }
    list
}

/// Where the Minecraft launcher keeps the Java versions it downloads: in the game folder, or in its own data when it
/// comes from the Microsoft Store.
#[cfg(not(target_os = "macos"))]
fn minecraft_runtimes() -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Some(root) = mako_assets::MinecraftDir::default_root() {
        list.push(root.join("runtime"));
    }
    #[cfg(windows)]
    if let Some(data) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        list.push(
            PathBuf::from(data)
                .join("Packages/Microsoft.4297127D64EC6_8wekyb3d8bbwe/LocalCache/Local/runtime"),
        );
    }
    list
}

/// Every Java in such a folder: `<name>/<system>/<name>/bin/java`, for example `java-runtime-delta/windows-x64/..`.
#[cfg(any(not(target_os = "macos"), test))]
fn minecraft_java(runtime: &Path, exe: &str) -> Vec<PathBuf> {
    let folders = |dir: &Path| {
        fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
    };
    let mut list: Vec<PathBuf> = folders(runtime)
        .flat_map(|named| {
            let name = named.file_name().unwrap_or_default().to_owned();
            folders(&named).map(move |system| system.join(&name).join("bin").join(exe))
        })
        .filter(|java| java.is_file())
        .collect();
    list.sort();
    list
}

/// The newest installed Java that is new enough, as macOS itself keeps track of them.
#[cfg(target_os = "macos")]
fn mac_java_home() -> Option<String> {
    let output = Command::new("/usr/libexec/java_home")
        .args(["-v", &format!("{MIN_JAVA}+")])
        .stdin(Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    String::from_utf8(output.stdout).ok()
}

/// An app opened from the Finder does not get the PATH of the player's shell. Homebrew's Java and the one the
/// Minecraft launcher brings are not known to `java_home` either.
#[cfg(any(target_os = "macos", test))]
fn mac_places(java_home: Option<&str>, home: Option<&Path>) -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Some(dir) = java_home.map(str::trim).filter(|dir| !dir.is_empty()) {
        list.push(Path::new(dir).join("bin/java"));
    }
    for prefix in ["/opt/homebrew/opt", "/usr/local/opt"] {
        for formula in ["openjdk", "openjdk@21"] {
            list.push(Path::new(prefix).join(formula).join("bin/java"));
        }
    }
    if let Some(home) = home {
        let runtime = home
            .join("Library/Application Support/minecraft/runtime")
            .join("java-runtime-delta");
        for system in ["mac-os-arm64", "mac-os"] {
            list.push(
                runtime
                    .join(system)
                    .join("java-runtime-delta/jre.bundle/Contents/Home/bin/java"),
            );
        }
    }
    list
}

pub fn find_java() -> Result<PathBuf, ReportError> {
    let mut found = None;
    for path in candidates() {
        match java_major(&path) {
            Some(major) if major >= MIN_JAVA => return Ok(path),
            Some(major) => found = Some(major),
            None => {}
        }
    }
    Err(ReportError::NoJava(match found {
        Some(major) => format!("The Java on this computer is version {major}."),
        None => "No Java was found on this computer.".to_string(),
    }))
}

fn log_tail(path: &Path) -> String {
    let Ok(mut file) = File::open(path) else {
        return String::new();
    };
    let mut text = String::new();
    let _ = file.read_to_string(&mut text);
    let text = text.trim();
    let start = text
        .char_indices()
        .rev()
        .nth(LOG_TAIL)
        .map_or(0, |(index, _)| index);
    text[start..].to_string()
}

pub fn generate(
    java: &Path,
    server_jar: &Path,
    work_dir: &Path,
    cancel: &AtomicBool,
) -> Result<PathBuf, ReportError> {
    let output = work_dir.join("generated");
    let log_path = work_dir.join("generator.log");
    let log = File::create(&log_path)?;
    let mut child = quiet(
        Command::new(java)
            .current_dir(work_dir)
            .arg("-DbundlerMainClass=net.minecraft.data.Main")
            .arg("-jar")
            .arg(server_jar)
            .arg("--reports")
            .arg("--output")
            .arg(&output)
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log),
    )
    .spawn()?;
    let started = Instant::now();
    let status = loop {
        if cancel.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(ReportError::Cancelled);
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() > RUN_LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(ReportError::Generator("it took too long".into()));
        }
        std::thread::sleep(POLL);
    };
    if !status.success() {
        return Err(ReportError::Generator(format!(
            "exit {}. {}",
            status.code().map_or("unknown".into(), |c| c.to_string()),
            log_tail(&log_path)
        )));
    }
    Ok(output.join("reports"))
}

pub fn install(generated: &Path, dest: &Path) -> Result<(), ReportError> {
    for name in REQUIRED_FILES {
        if !generated.join(name).is_file() {
            return Err(ReportError::Missing(name));
        }
    }
    for name in REPORT_FILES {
        if let Ok(meta) = fs::metadata(generated.join(name))
            && meta.len() > MAX_REPORT_BYTES
        {
            return Err(ReportError::TooLarge(name.to_string()));
        }
    }
    let staging = dest.with_file_name("reports.new");
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging)?;
    for name in REPORT_FILES {
        let path = generated.join(name);
        if path.is_file() {
            fs::copy(&path, staging.join(name))?;
        }
    }
    let biomes = generated.join(BIOME_REPORT);
    if wants_biomes() && fs::metadata(&biomes).is_ok_and(|meta| meta.len() <= MAX_REPORT_BYTES) {
        let target = staging.join(BIOME_REPORT);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(&biomes, target)?;
    }
    let _ = fs::remove_dir_all(dest);
    fs::rename(&staging, dest)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_java_major_version() {
        assert_eq!(
            parse_java_major("openjdk version \"25.0.4.1\" 2026-08-18 LTS\nOpenJDK Runtime"),
            Some(25)
        );
        assert_eq!(
            parse_java_major("openjdk version \"21\" 2023-09-19"),
            Some(21)
        );
        assert_eq!(parse_java_major("openjdk version \"21-ea\" 2023"), Some(21));
        assert_eq!(
            parse_java_major("java version \"1.8.0_301\"\nJava(TM) SE"),
            Some(8)
        );
        assert_eq!(parse_java_major("not java"), None);
        assert_eq!(parse_java_major("version \"\""), None);
    }

    #[test]
    fn finds_the_java_versions_of_the_minecraft_launcher() {
        let root = tempfile::tempdir().unwrap();
        let place = |name: &str, system: &str| {
            root.path()
                .join(name)
                .join(system)
                .join(name)
                .join("bin")
                .join("java.exe")
        };
        let delta = place("java-runtime-delta", "windows-x64");
        let legacy = place("jre-legacy", "windows-x64");
        for java in [&delta, &legacy] {
            fs::create_dir_all(java.parent().unwrap()).unwrap();
            fs::write(java, b"").unwrap();
        }
        // The launcher's own notes beside them, and a version that was not unpacked.
        fs::write(root.path().join("java-runtime-delta/note.txt"), b"").unwrap();
        fs::create_dir_all(root.path().join("java-runtime-gamma/windows-x64")).unwrap();
        assert_eq!(minecraft_java(root.path(), "java.exe"), [delta, legacy]);
        assert!(minecraft_java(&root.path().join("none"), "java.exe").is_empty());
    }

    #[test]
    fn a_mac_tries_the_registered_java_first_then_homebrew_and_minecraft() {
        let home = Path::new("/Users/me");
        let places = mac_places(Some("/Library/Java/jdk/Contents/Home\n"), Some(home));
        assert_eq!(
            places[0],
            Path::new("/Library/Java/jdk/Contents/Home/bin/java")
        );
        assert_eq!(places[1], Path::new("/opt/homebrew/opt/openjdk/bin/java"));
        assert!(places[places.len() - 1].starts_with(home));
        assert_eq!(mac_places(Some("\n"), None).len(), places.len() - 3);
    }

    #[test]
    fn only_1_21_11_needs_reports() {
        assert!(required("1.21.11"));
        assert!(!required("1.8.9"));
    }

    #[test]
    fn installs_generated_reports_next_to_the_version() {
        let root = tempfile::tempdir().unwrap();
        let generated = root.path().join("generated/reports");
        fs::create_dir_all(&generated).unwrap();
        fs::write(generated.join("blocks.json"), b"{}").unwrap();
        let dest = reports_dir(root.path(), "1.21.11");
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        assert!(matches!(
            install(&generated, &dest),
            Err(ReportError::Missing("items.json"))
        ));
        assert!(!present(root.path(), "1.21.11"));
        fs::write(generated.join("items.json"), b"{}").unwrap();
        fs::write(generated.join("packets.json"), b"{}").unwrap();
        install(&generated, &dest).unwrap();
        assert!(present(root.path(), "1.21.11"));
        assert!(!dest.join("packets.json").exists());
        install(&generated, &dest).unwrap();
        assert!(present(root.path(), "1.21.11"));
        assert!(!dest.with_file_name("reports.new").exists());
    }

    #[test]
    fn a_missing_java_fails_to_start() {
        let cancel = AtomicBool::new(false);
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join("no-such-java");
        let result = generate(
            &missing,
            &root.path().join("server.jar"),
            root.path(),
            &cancel,
        );
        assert!(matches!(result, Err(ReportError::Io(_))));
    }
}
