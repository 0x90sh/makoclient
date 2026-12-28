use super::*;

const MACH_O: &[u8] = &[0xca, 0xfe, 0xba, 0xbe, 1];
const RUNNING: &str = "Contents/MacOS/mako-launcher";
const MOUNTED: &str = "/private/var/folders/x/T/AppTranslocation/1B2C/d/Mako Client.app";

fn no_mounts() -> Option<String> {
    panic!("the mount table is only needed for a translocated app")
}

fn accept(_: &Path) -> Result<(), AppError> {
    Ok(())
}

struct Installed {
    dir: tempfile::TempDir,
    app: AppBundle,
}

impl Installed {
    fn new(version: &str) -> Self {
        let dir = tempfile::tempdir().expect("dir");
        let root = dir.path().join("Mako Client.app");
        fs::create_dir_all(root.join(PROGRAMS)).expect("app");
        fs::write(root.join(RUNNING), version).expect("launcher");
        let app = AppBundle::from_exe(&root.join(RUNNING), no_mounts).expect("bundle");
        Self { dir, app }
    }

    fn version(&self) -> String {
        fs::read_to_string(self.app.root().join("Contents/version"))
            .or_else(|_| fs::read_to_string(self.app.executable()))
            .expect("version")
    }

    fn update(&self, version: &str) {
        self.app
            .install(version, &archive(version), accept)
            .expect("install");
    }

    fn names(&self) -> Vec<OsString> {
        let mut names: Vec<_> = fs::read_dir(self.dir.path())
            .expect("list")
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        names.sort();
        names
    }
}

fn header(kind: EntryType, mode: u32, size: usize) -> tar::Header {
    let mut header = tar::Header::new_ustar();
    header.set_entry_type(kind);
    header.set_mode(mode);
    header.set_size(size as u64);
    header
}

fn pack(files: &[(&str, u32, &[u8])]) -> Vec<u8> {
    let gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(gzip);
    for (path, mode, bytes) in files {
        let mut header = header(EntryType::Regular, *mode, bytes.len());
        tar.append_data(&mut header, path, *bytes).expect("file");
    }
    finish(tar)
}

fn finish(tar: tar::Builder<flate2::write::GzEncoder<Vec<u8>>>) -> Vec<u8> {
    tar.into_inner().expect("tar").finish().expect("gzip")
}

fn archive(version: &str) -> Vec<u8> {
    pack(&[
        ("Mako Client.app/Contents/Info.plist", 0o644, b"<plist/>"),
        (
            "Mako Client.app/Contents/version",
            0o600,
            version.as_bytes(),
        ),
        (
            "Mako Client.app/Contents/MacOS/mako-launcher",
            0o755,
            MACH_O,
        ),
        ("Mako Client.app/Contents/MacOS/mako-client", 0o755, MACH_O),
    ])
}

#[test]
fn only_a_program_inside_an_app_has_a_bundle() {
    let exe = Path::new("/Applications/Mako Client.app/Contents/MacOS/mako-launcher");
    let app = AppBundle::from_exe(exe, no_mounts).expect("bundle");
    assert_eq!(app.root(), Path::new("/Applications/Mako Client.app"));
    assert_eq!(app.executable(), exe);
    for other in [
        "/usr/local/bin/mako-launcher",
        "/work/target/debug/mako-launcher",
        "/work/Contents/MacOS/mako-launcher",
        "/Applications/Mako Client.app/mako-launcher",
    ] {
        assert_eq!(AppBundle::from_exe(Path::new(other), no_mounts), None);
    }
}

#[test]
fn a_translocated_app_is_found_at_its_real_place() {
    let exe = Path::new(MOUNTED).join(RUNNING);
    let options = "(nullfs, local, nodev, nosuid, read-only, noowners, quarantine, mounted by me)";
    let place = "/private/var/folders/x/T/AppTranslocation/1B2C";
    let real = Path::new("/Users/me/Downloads/games on mac/Mako Client.app");
    for source in [real, Path::new("/Users/me/Downloads/games on mac")] {
        let mounts = format!(
            "/dev/disk3s1s1 on / (apfs, sealed, local, read-only, journaled)\n\
             /Users/me/Other.app on /private/var/folders/x/T/AppTranslocation/9999 {options}\n\
             {} on {place} {options}\n",
            source.display()
        );
        let app = AppBundle::from_exe(&exe, || Some(mounts)).expect("bundle");
        assert_eq!(app.root(), real);
    }
    assert_eq!(AppBundle::from_exe(&exe, || None), None);
    let plain = format!("/dev/disk4 on {place} (hfs, local, read-only)\n");
    assert_eq!(AppBundle::from_exe(&exe, || Some(plain)), None);
}

#[test]
fn an_update_replaces_the_app_and_goes_once_it_is_confirmed() {
    let installed = Installed::new("0.1.0");
    installed.update("0.2.0");
    assert_eq!(installed.version(), "0.2.0");
    let mode = |path: &str| {
        let file = fs::metadata(installed.app.root().join(path)).expect("file");
        file.permissions().mode() & 0o777
    };
    assert_eq!(mode("Contents/MacOS/mako-client"), 0o755);
    assert_eq!(mode("Contents/version"), 0o644);

    assert_eq!(
        installed.app.resume("0.2.0").expect("resume"),
        Resumed::Starting
    );
    assert_eq!(installed.names().len(), 2, "the old app is kept until then");
    installed.app.confirm("0.2.0").expect("confirm");
    assert_eq!(installed.names(), ["Mako Client.app"]);
    assert_eq!(
        installed.app.resume("0.2.0").expect("resume"),
        Resumed::Nothing
    );
    assert_eq!(installed.app.failed_version(), None);
}

#[test]
fn a_first_start_that_never_showed_the_window_is_undone_at_the_next_one() {
    let installed = Installed::new("0.1.0");
    installed.update("0.2.0");
    assert_eq!(
        installed.app.resume("0.2.0").expect("first"),
        Resumed::Starting
    );
    assert_eq!(
        installed.app.resume("0.2.0").expect("second"),
        Resumed::RolledBack
    );
    assert_eq!(installed.version(), "0.1.0");
    assert_eq!(installed.app.failed_version().as_deref(), Some("0.2.0"));
    assert_eq!(
        installed.app.resume("0.1.0").expect("old"),
        Resumed::Nothing
    );
    assert_eq!(installed.app.failed_version().as_deref(), Some("0.2.0"));

    installed.update("0.2.0");
    assert_eq!(
        installed.app.resume("0.2.0").expect("again"),
        Resumed::Starting
    );
    assert_eq!(installed.app.failed_version(), None);
}

#[test]
fn an_app_that_cannot_be_opened_is_undone_by_the_old_launcher() {
    let installed = Installed::new("0.1.0");
    assert!(!installed.app.undo().expect("nothing to undo"));
    installed.update("0.2.0");
    assert!(installed.app.undo().expect("undo"));
    assert_eq!(installed.version(), "0.1.0");
    assert!(!installed.app.undo().expect("only once"));
}

#[test]
fn a_bad_archive_or_signature_changes_nothing() {
    let installed = Installed::new("0.1.0");
    let plist: (&str, u32, &[u8]) = ("Mako Client.app/Contents/Info.plist", 0o644, b"x");
    let launcher = (
        "Mako Client.app/Contents/MacOS/mako-launcher",
        0o755,
        MACH_O,
    );
    let client = "Mako Client.app/Contents/MacOS/mako-client";
    let bad = [
        pack(&[]),
        pack(&[plist, launcher]),
        pack(&[launcher, (client, 0o755, MACH_O)]),
        pack(&[plist, launcher, (client, 0o644, MACH_O)]),
        pack(&[plist, launcher, (client, 0o755, b"#!/bin/sh")]),
        pack(&[plist, ("Other.app/Contents/Info.plist", 0o644, b"x")]),
        pack(&[("Mako Client/Info.plist", 0o644, b"x")]),
    ];
    for archive in &bad {
        assert!(matches!(
            installed.app.install("0.2.0", archive, accept),
            Err(AppError::Invalid(_))
        ));
        assert_eq!(installed.names(), ["Mako Client.app"]);
    }
    let refused = installed.app.install("0.2.0", &archive("0.2.0"), |app| {
        assert!(app.join(RUNNING).is_file());
        Err(AppError::Signature("changed".into()))
    });
    assert!(matches!(refused, Err(AppError::Signature(_))));
    assert_eq!(installed.names(), ["Mako Client.app"]);
    assert_eq!(installed.version(), "0.1.0");
}

#[test]
fn links_and_paths_out_of_the_app_are_refused() {
    let dir = tempfile::tempdir().expect("dir");
    let gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(gzip);
    let mut link = header(EntryType::Symlink, 0o755, 0);
    tar.append_link(&mut link, "Mako Client.app/Contents", "/tmp")
        .expect("link");
    assert!(matches!(
        unpack(&finish(tar), dir.path()),
        Err(AppError::Invalid(_))
    ));
    for path in ["../x", "/x", "Mako Client.app/../../x"] {
        assert!(plain_path(Path::new(path)).is_err(), "{path}");
    }
    assert_eq!(
        plain_path(Path::new("./Mako Client.app/Contents")).expect("plain"),
        Path::new("Mako Client.app/Contents")
    );
    assert_eq!(fs::read_dir(dir.path()).expect("list").count(), 0);
}

#[test]
fn a_volume_without_a_swap_gets_the_same_result_in_steps() {
    let dir = tempfile::tempdir().expect("dir");
    let (new, installed) = (dir.path().join("app"), dir.path().join("Mako Client.app"));
    fs::create_dir(&new).expect("new");
    fs::create_dir(&installed).expect("installed");
    fs::write(new.join("new"), b"").expect("new");
    exchange_in_steps(&new, &installed).expect("exchange");
    assert!(installed.join("new").is_file());
    assert!(new.is_dir() && !new.join("new").exists());

    fs::remove_dir(&new).expect("remove");
    assert!(exchange_in_steps(&new, &installed).is_err());
    assert!(installed.join("new").is_file(), "the app is put back");
}

#[test]
fn an_app_in_a_folder_that_cannot_be_written_is_not_replaceable() {
    let installed = Installed::new("0.1.0");
    assert!(installed.app.replaceable());
    let gone = AppBundle {
        root: installed.dir.path().join("gone/Mako Client.app"),
        launcher: "mako-launcher".into(),
    };
    assert!(!gone.replaceable());
}
