use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Cursor;

use serde_json::json;

use super::*;

const VERSION: &str = "0.4.0";
const TARGET: &str = "windows-x86_64";
const LIST_URL: &str = "https://updates.example.test/beta/0.4.0/files.json";

struct Keys {
    pk: minisign::PublicKey,
    sk: minisign::SecretKey,
}

impl Keys {
    fn new() -> Self {
        let pair = minisign::KeyPair::generate_unencrypted_keypair().expect("keypair");
        Self {
            pk: pair.pk,
            sk: pair.sk,
        }
    }

    fn pubkey(&self) -> String {
        let text = self.pk.to_box().expect("public key box").into_string();
        base64::engine::general_purpose::STANDARD.encode(text)
    }

    fn sign(&self, data: &[u8]) -> String {
        let signature = minisign::sign(Some(&self.pk), &self.sk, Cursor::new(data), None, None)
            .expect("signature");
        base64::engine::general_purpose::STANDARD.encode(signature.into_string())
    }
}

#[derive(Clone, Copy)]
enum Fault {
    None,
    CutAfter(usize),
}

#[derive(Default)]
struct FakeFetch {
    bodies: HashMap<String, Vec<u8>>,
    faults: HashMap<String, Fault>,
    requests: RefCell<Vec<String>>,
}

impl FakeFetch {
    fn serve(&mut self, url: &str, body: &[u8]) {
        self.bodies.insert(url.to_string(), body.to_vec());
    }

    fn fault(&mut self, url: &str, fault: Fault) {
        self.faults.insert(url.to_string(), fault);
    }

    fn requested(&self, url: &str) -> bool {
        self.requests.borrow().iter().any(|seen| seen == url)
    }
}

impl Fetch for FakeFetch {
    fn fetch(&self, url: &Url, max_bytes: u64, out: &mut dyn Write) -> DeltaResult<u64> {
        let key = url.as_str().to_string();
        self.requests.borrow_mut().push(key.clone());
        let body = self
            .bodies
            .get(&key)
            .ok_or_else(|| DeltaError::Network(key.clone()))?;
        if body.len() as u64 > max_bytes {
            return Err(DeltaError::TooLarge(key));
        }
        match self.faults.get(&key).copied().unwrap_or(Fault::None) {
            Fault::None => {
                out.write_all(body)?;
                Ok(body.len() as u64)
            }
            Fault::CutAfter(bytes) => {
                out.write_all(&body[..bytes.min(body.len())])?;
                Err(DeltaError::Network(key))
            }
        }
    }
}

fn sha256(data: &[u8]) -> String {
    hex_lower(&Sha256::digest(data))
}

fn file_url(path: &str) -> String {
    format!("https://updates.example.test/beta/0.4.0/files/{path}")
}

fn list_body(files: &[(&str, &[u8])]) -> Vec<u8> {
    list_body_for(VERSION, files)
}

fn list_body_for(version: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    let files: Vec<Value> = files
        .iter()
        .map(|(path, data)| {
            json!({
                "path": path,
                "size": data.len(),
                "sha256": sha256(data),
                "url": format!("files/{path}"),
            })
        })
        .collect();
    serde_json::to_vec(&json!({
        "format": LIST_FORMAT,
        "version": version,
        "target": TARGET,
        "files": files,
    }))
    .expect("list json")
}

fn latest(signature: &str) -> Value {
    json!({
        "version": VERSION,
        "platforms": {
            "windows-x86_64-nsis": {
                "url": "https://updates.example.test/beta/0.4.0/setup.exe",
                "signature": "full",
                "files": { "url": LIST_URL, "signature": signature },
            }
        }
    })
}

struct Fixture {
    keys: Keys,
    dir: tempfile::TempDir,
    fetch: FakeFetch,
    raw_json: Value,
}

const OLD: [(&str, &[u8]); 3] = [
    ("mako-launcher.exe", b"launcher 0.3.0"),
    ("mako-client.exe", b"client 0.3.0"),
    ("resources/notices.txt", b"notices"),
];

const NEW: [(&str, &[u8]); 3] = [
    ("mako-launcher.exe", b"launcher 0.4.0 with fixes"),
    ("mako-client.exe", b"client 0.3.0"),
    ("resources/notices.txt", b"notices v2"),
];

impl Fixture {
    fn new() -> Self {
        let keys = Keys::new();
        let dir = tempfile::tempdir().expect("tempdir");
        for (path, data) in OLD {
            let local = local_path(dir.path(), path);
            fs::create_dir_all(local.parent().expect("parent")).expect("dirs");
            fs::write(local, data).expect("old file");
        }
        let body = list_body(&NEW);
        let raw_json = latest(&keys.sign(&body));
        let mut fetch = FakeFetch::default();
        fetch.serve(LIST_URL, &body);
        for (path, data) in NEW {
            fetch.serve(&file_url(path), data);
        }
        Self {
            keys,
            dir,
            fetch,
            raw_json,
        }
    }

    fn prepare(&self) -> DeltaResult<Prepared> {
        let keys = vec![format!("{TARGET}-nsis"), TARGET.to_string()];
        let pubkey = self.keys.pubkey();
        let request = Request {
            raw_json: &self.raw_json,
            platform_keys: &keys,
            target: TARGET,
            version: VERSION,
            current_version: "0.3.0",
            pubkey: &pubkey,
            allow_insecure: false,
            install_dir: self.dir.path(),
        };
        prepare(&request, &self.fetch, &mut |_, _| {})
    }

    fn read(&self, path: &str) -> Vec<u8> {
        fs::read(local_path(self.dir.path(), path)).expect("installed file")
    }

    fn assert_files(&self, expected: &[(&str, &[u8])]) {
        for (path, data) in expected {
            assert_eq!(self.read(path), *data, "{path}");
        }
    }
}

fn verify(keys: &Keys, body: &[u8], signature: &str) -> DeltaResult<FileList> {
    let url = Url::parse(LIST_URL).expect("url");
    verify_list(
        body,
        signature,
        &keys.pubkey(),
        VERSION,
        TARGET,
        &url,
        false,
    )
}

#[test]
fn accepts_a_correctly_signed_list() {
    let keys = Keys::new();
    let body = list_body(&NEW);
    let list = verify(&keys, &body, &keys.sign(&body)).expect("signed list");
    assert_eq!(list.version, VERSION);
    assert_eq!(list.files.len(), 3);
    assert_eq!(
        list.files[2].url.as_str(),
        file_url("resources/notices.txt")
    );
}

#[test]
fn rejects_a_list_signed_by_another_key() {
    let keys = Keys::new();
    let other = Keys::new();
    let body = list_body(&NEW);
    assert!(matches!(
        verify(&keys, &body, &other.sign(&body)),
        Err(DeltaError::Signature)
    ));
}

#[test]
fn rejects_a_list_changed_after_signing() {
    let keys = Keys::new();
    let body = list_body(&NEW);
    let signature = keys.sign(&body);
    let mut tampered = body.clone();
    let at = tampered
        .iter()
        .position(|&b| b == b'0')
        .expect("digit in list");
    tampered[at] = b'1';
    assert!(matches!(
        verify(&keys, &tampered, &signature),
        Err(DeltaError::Signature)
    ));
}

#[test]
fn rejects_missing_or_garbage_signatures() {
    let keys = Keys::new();
    let body = list_body(&NEW);
    for signature in ["", "not base64!", "c2lnbmF0dXJl"] {
        assert!(matches!(
            verify(&keys, &body, signature),
            Err(DeltaError::Signature)
        ));
    }
}

#[test]
fn rejects_a_list_signed_for_another_version_or_target() {
    let keys = Keys::new();
    let body = list_body(&NEW);
    let signature = keys.sign(&body);
    let url = Url::parse(LIST_URL).expect("url");
    let pubkey = keys.pubkey();
    assert!(matches!(
        verify_list(&body, &signature, &pubkey, "0.5.0", TARGET, &url, false),
        Err(DeltaError::Invalid(_))
    ));
    assert!(matches!(
        verify_list(
            &body,
            &signature,
            &pubkey,
            VERSION,
            "linux-x86_64",
            &url,
            false
        ),
        Err(DeltaError::Invalid(_))
    ));
}

#[test]
fn rejects_unsafe_paths_even_when_signed() {
    let keys = Keys::new();
    for path in [
        "../evil.exe",
        "/etc/passwd",
        "C:/evil.exe",
        "a\\..\\b",
        "a//b",
        ".mako-update/backup/x",
        "dir/./x",
        "x.",
    ] {
        let body = list_body(&[(path, b"x")]);
        assert!(
            matches!(
                verify(&keys, &body, &keys.sign(&body)),
                Err(DeltaError::Invalid(_))
            ),
            "{path}"
        );
    }
}

#[test]
fn rejects_duplicate_paths_and_plain_http_files() {
    let keys = Keys::new();
    let body = list_body(&[("a.exe", b"1"), ("A.exe", b"2")]);
    assert!(matches!(
        verify(&keys, &body, &keys.sign(&body)),
        Err(DeltaError::Invalid(_))
    ));
    let body = serde_json::to_vec(&json!({
        "format": LIST_FORMAT,
        "version": VERSION,
        "target": TARGET,
        "files": [{
            "path": "a.exe",
            "size": 1,
            "sha256": sha256(b"1"),
            "url": "http://updates.example.test/a.exe",
        }],
    }))
    .expect("json");
    assert!(matches!(
        verify(&keys, &body, &keys.sign(&body)),
        Err(DeltaError::Invalid(_))
    ));
}

#[test]
fn a_release_without_a_file_list_is_not_published() {
    let fixture = Fixture::new();
    let keys = vec!["linux-x86_64".to_string()];
    assert!(matches!(
        pointer(&fixture.raw_json, &keys),
        Err(DeltaError::NotPublished)
    ));
}

#[test]
fn selects_only_changed_files() {
    let fixture = Fixture::new();
    let prepared = fixture.prepare().expect("delta");
    let paths: Vec<&str> = prepared.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["mako-launcher.exe", "resources/notices.txt"]);
    assert!(!fixture.fetch.requested(&file_url("mako-client.exe")));
    assert!(fixture.fetch.requested(&file_url("mako-launcher.exe")));
    fixture.assert_files(&OLD);
}

#[test]
fn a_missing_installed_file_makes_the_delta_unusable() {
    let fixture = Fixture::new();
    fs::remove_file(local_path(fixture.dir.path(), "mako-client.exe")).expect("remove");
    assert!(matches!(
        fixture.prepare(),
        Err(DeltaError::NotApplicable(_))
    ));
}

#[test]
fn an_install_that_is_already_current_has_nothing_to_apply() {
    let fixture = Fixture::new();
    for (path, data) in NEW {
        fs::write(local_path(fixture.dir.path(), path), data).expect("write");
    }
    assert!(matches!(
        fixture.prepare(),
        Err(DeltaError::NotApplicable(_))
    ));
}

#[test]
fn a_hash_mismatch_is_rejected_and_nothing_is_replaced() {
    let mut fixture = Fixture::new();
    fixture
        .fetch
        .serve(&file_url("mako-launcher.exe"), b"launcher 0.4.0 with fixeZ");
    assert!(matches!(
        fixture.prepare(),
        Err(DeltaError::HashMismatch(path)) if path == "mako-launcher.exe"
    ));
    fixture.assert_files(&OLD);
    let staged = local_path(
        &staged_dir(fixture.dir.path(), VERSION),
        "mako-launcher.exe",
    );
    assert!(!staged.exists());
    assert!(!staged.with_extension("exe.part").exists());
}

#[test]
fn a_wrong_size_is_rejected() {
    let mut fixture = Fixture::new();
    fixture
        .fetch
        .serve(&file_url("resources/notices.txt"), b"notices");
    assert!(matches!(
        fixture.prepare(),
        Err(DeltaError::SizeMismatch(_))
    ));
    fixture
        .fetch
        .serve(&file_url("resources/notices.txt"), b"notices v2 and more");
    assert!(matches!(fixture.prepare(), Err(DeltaError::TooLarge(_))));
    fixture.assert_files(&OLD);
}

#[test]
fn an_interrupted_download_leaves_no_partial_file_and_resumes_later() {
    let mut fixture = Fixture::new();
    fixture
        .fetch
        .fault(&file_url("resources/notices.txt"), Fault::CutAfter(3));
    assert!(matches!(fixture.prepare(), Err(DeltaError::Network(_))));
    fixture.assert_files(&OLD);
    let stage = staged_dir(fixture.dir.path(), VERSION);
    assert!(local_path(&stage, "mako-launcher.exe").is_file());
    assert!(!local_path(&stage, "resources/notices.txt").exists());
    assert!(!local_path(&stage, "resources/notices.txt.part").exists());

    fixture
        .fetch
        .fault(&file_url("resources/notices.txt"), Fault::None);
    fixture.fetch.requests.borrow_mut().clear();
    fixture.prepare().expect("second try");
    assert!(!fixture.fetch.requested(&file_url("mako-launcher.exe")));
    assert!(fixture.fetch.requested(&file_url("resources/notices.txt")));
}

#[test]
fn every_delta_failure_falls_back_to_the_full_download() {
    let mut fixture = Fixture::new();
    fixture.raw_json = latest(&Keys::new().sign(&list_body(&NEW)));
    let failure = fixture.prepare();
    assert!(matches!(failure, Err(DeltaError::Signature)));
    assert!(crate::update::delta_fallback(failure).is_none());
    assert!(crate::update::delta_fallback(Err(DeltaError::NotPublished)).is_none());
    assert!(crate::update::delta_fallback(Err(DeltaError::HashMismatch("x".into()))).is_none());
    fixture.assert_files(&OLD);

    let fixture = Fixture::new();
    assert!(crate::update::delta_fallback(fixture.prepare()).is_some());
}

#[test]
fn applying_swaps_in_the_staged_files() {
    let fixture = Fixture::new();
    let prepared = fixture.prepare().expect("delta");
    prepared.apply().expect("apply");
    fixture.assert_files(&NEW);
    assert!(!staged_dir(fixture.dir.path(), VERSION).exists());

    assert_eq!(
        resume(fixture.dir.path(), VERSION).expect("resume"),
        Resumed::Starting
    );
    assert!(confirm(fixture.dir.path(), VERSION).expect("confirm"));
    assert!(!staging_root(fixture.dir.path()).join(BACKUP).exists());
    assert!(!staging_root(fixture.dir.path()).join(JOURNAL).exists());
    assert_eq!(
        resume(fixture.dir.path(), VERSION).expect("resume"),
        Resumed::Nothing
    );
    fixture.assert_files(&NEW);
}

#[test]
fn a_staged_file_changed_before_install_is_refused() {
    let fixture = Fixture::new();
    let prepared = fixture.prepare().expect("delta");
    let staged = local_path(
        &staged_dir(fixture.dir.path(), VERSION),
        "mako-launcher.exe",
    );
    fs::write(staged, b"launcher 0.4.0 with fixeZ").expect("tamper");
    assert!(matches!(prepared.apply(), Err(DeltaError::HashMismatch(_))));
    fixture.assert_files(&OLD);
}

#[test]
fn a_swap_that_fails_halfway_is_undone() {
    let fixture = Fixture::new();
    let prepared = fixture.prepare().expect("delta");
    fs::remove_file(local_path(fixture.dir.path(), "resources/notices.txt")).expect("remove");
    assert!(matches!(prepared.apply(), Err(DeltaError::Io(_))));
    assert_eq!(fixture.read("mako-launcher.exe"), b"launcher 0.3.0");
    assert!(!staging_root(fixture.dir.path()).join(JOURNAL).exists());
    assert_eq!(
        resume(fixture.dir.path(), "0.3.0").expect("resume"),
        Resumed::Nothing
    );
}

#[test]
fn a_crash_during_the_swap_is_rolled_back_on_next_start() {
    let fixture = Fixture::new();
    fixture.prepare().expect("delta").begin().expect("begin");
    let mut steps = 0;
    let _ = swap_until_crash(fixture.dir.path(), 3, &mut steps);
    assert_eq!(
        fixture.read("mako-launcher.exe"),
        b"launcher 0.4.0 with fixes"
    );
    assert_eq!(
        resume(fixture.dir.path(), "0.3.0").expect("resume"),
        Resumed::RollBack
    );
    let restored = roll_back(fixture.dir.path()).expect("roll back");
    assert_eq!(restored.len(), 1);
    fixture.assert_files(&OLD);
    assert!(!staging_root(fixture.dir.path()).join(JOURNAL).exists());
}

fn swap_until_crash(install_dir: &Path, crash_at: usize, steps: &mut usize) -> DeltaResult<()> {
    let JournalRead::Valid(journal) = read_journal(install_dir)? else {
        return Err(DeltaError::NotApplicable("no journal".into()));
    };
    swap(install_dir, journal, &mut || {
        *steps += 1;
        if *steps == crash_at {
            Err(io::Error::other("power loss"))
        } else {
            Ok(())
        }
    })
}

#[test]
fn every_installed_file_stays_runnable_whenever_the_swap_is_cut() {
    for crash_at in 1..=6 {
        let fixture = Fixture::new();
        fixture.prepare().expect("delta").begin().expect("begin");
        let mut steps = 0;
        assert!(swap_until_crash(fixture.dir.path(), crash_at, &mut steps).is_err());
        for ((path, old), (_, new)) in OLD.iter().zip(NEW.iter()) {
            let local = local_path(fixture.dir.path(), path);
            let data =
                fs::read(&local).unwrap_or_else(|_| panic!("{path} missing at step {crash_at}"));
            assert!(
                data == *old || data == *new,
                "{path} is broken at step {crash_at}"
            );
        }
        assert_eq!(
            resume(fixture.dir.path(), "0.3.0").expect("resume"),
            Resumed::RollBack,
            "step {crash_at}"
        );
        roll_back(fixture.dir.path()).expect("roll back");
        fixture.assert_files(&OLD);
    }
}

#[test]
fn a_running_helper_keeps_a_second_start_from_rolling_back() {
    let fixture = Fixture::new();
    fixture.prepare().expect("delta").begin().expect("begin");
    let root = staging_root(fixture.dir.path());
    fs::write(root.join(HELPER_LOCK), b"1").expect("lock");
    assert_eq!(
        resume(fixture.dir.path(), "0.3.0").expect("resume"),
        Resumed::Busy
    );
    fs::remove_file(root.join(HELPER_LOCK)).expect("unlock");
    assert_eq!(
        resume(fixture.dir.path(), "0.3.0").expect("resume"),
        Resumed::RollBack
    );
}

#[test]
fn helper_arguments_are_parsed_strictly() {
    let args = |list: &[&str]| list.iter().map(OsString::from).collect::<Vec<_>>();
    let helper = Helper::from_args(&args(&[
        "launcher",
        HELPER_FLAG,
        "finish",
        "/i",
        "/i/l.exe",
    ]))
    .expect("helper");
    assert_eq!(helper.mode, HelperMode::Finish);
    assert_eq!(helper.launcher, PathBuf::from("/i/l.exe"));
    assert!(Helper::from_args(&args(&["launcher"])).is_none());
    assert!(Helper::from_args(&args(&["launcher", HELPER_FLAG, "other", "/i", "/l"])).is_none());
    assert!(Helper::from_args(&args(&["launcher", "--x", "finish", "/i", "/l"])).is_none());
}

#[test]
fn a_new_version_that_never_confirms_its_start_is_rolled_back() {
    let fixture = Fixture::new();
    fixture.prepare().expect("delta").apply().expect("apply");
    assert_eq!(
        resume(fixture.dir.path(), VERSION).expect("first start"),
        Resumed::Starting
    );
    assert_eq!(
        resume(fixture.dir.path(), VERSION).expect("second start"),
        Resumed::RollBack
    );
    assert_eq!(roll_back(fixture.dir.path()).expect("roll back").len(), 2);
    fixture.assert_files(&OLD);
    assert!(!confirm(fixture.dir.path(), VERSION).expect("confirm"));
}

#[test]
fn an_unreadable_journal_rolls_back() {
    let fixture = Fixture::new();
    fixture.prepare().expect("delta").apply().expect("apply");
    fs::write(staging_root(fixture.dir.path()).join(JOURNAL), b"{").expect("journal");
    assert_eq!(
        resume(fixture.dir.path(), VERSION).expect("resume"),
        Resumed::RollBack
    );
    roll_back(fixture.dir.path()).expect("roll back");
    fixture.assert_files(&OLD);
}

#[test]
fn http_fetch_streams_from_a_local_server_and_enforces_the_limit() {
    use std::io::BufRead;
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    let server = std::thread::spawn(move || {
        for _ in 0..2 {
            let (stream, _) = listener.accept().expect("accept");
            let mut reader = std::io::BufReader::new(stream);
            let mut line = String::new();
            while reader.read_line(&mut line).expect("request") > 2 {
                line.clear();
            }
            let mut stream = reader.into_inner();
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\n0123456789",
                )
                .expect("response");
        }
    });
    let url = Url::parse(&format!("http://{addr}/file")).expect("url");
    let fetch = HttpFetch::new().expect("client");
    let mut body = Vec::new();
    assert_eq!(fetch.fetch(&url, 10, &mut body).expect("fetch"), 10);
    assert_eq!(body, b"0123456789");
    assert!(matches!(
        fetch.fetch(&url, 4, &mut Vec::new()),
        Err(DeltaError::TooLarge(_))
    ));
    server.join().expect("server");
}

#[test]
fn a_journal_from_unrelated_versions_is_dropped_without_restoring() {
    let fixture = Fixture::new();
    fixture.prepare().expect("delta").apply().expect("apply");
    let resumed = resume(fixture.dir.path(), "0.5.0").expect("resume");
    assert_eq!(resumed, Resumed::Nothing);
    fixture.assert_files(&NEW);
    assert!(!staging_root(fixture.dir.path()).join(BACKUP).exists());
    assert!(!staging_root(fixture.dir.path()).join(JOURNAL).exists());
}

const OTHER_CHANNEL: [(&str, &[u8]); 3] = [
    ("mako-launcher.exe", b"launcher 0.3.5"),
    ("mako-client.exe", b"client 0.3.5"),
    ("resources/notices.txt", b"notices"),
];

fn prepare_other_channel(fixture: &Fixture) -> DeltaResult<Prepared> {
    let version = "0.3.5";
    let list_url = "https://updates.example.test/stable/0.3.5/files.json";
    let body = list_body_for(version, &OTHER_CHANNEL);
    let raw_json = json!({
        "version": version,
        "platforms": {
            "windows-x86_64-nsis": {
                "url": "https://updates.example.test/stable/0.3.5/setup.exe",
                "signature": "full",
                "files": { "url": list_url, "signature": fixture.keys.sign(&body) },
            }
        }
    });
    let mut fetch = FakeFetch::default();
    fetch.serve(list_url, &body);
    for (path, data) in OTHER_CHANNEL {
        fetch.serve(
            &format!("https://updates.example.test/stable/0.3.5/files/{path}"),
            data,
        );
    }
    let keys = vec![format!("{TARGET}-nsis"), TARGET.to_string()];
    let pubkey = fixture.keys.pubkey();
    let request = Request {
        raw_json: &raw_json,
        platform_keys: &keys,
        target: TARGET,
        version,
        current_version: "0.3.0",
        pubkey: &pubkey,
        allow_insecure: false,
        install_dir: fixture.dir.path(),
    };
    prepare(&request, &fetch, &mut |_, _| {})
}

#[test]
fn a_download_for_another_channel_keeps_the_active_stage_and_rollback_files() {
    let fixture = Fixture::new();
    let active = fixture.prepare().expect("active channel");
    prepare_other_channel(&fixture).expect("old channel");
    active.apply().expect("apply");
    fixture.assert_files(&NEW);

    prepare_other_channel(&fixture).expect("old channel after the swap");
    let root = staging_root(fixture.dir.path());
    assert!(root.join(JOURNAL).is_file());
    assert!(root.join(BACKUP).is_dir());
    assert_eq!(
        resume(fixture.dir.path(), VERSION).expect("first start"),
        Resumed::Starting
    );
    assert_eq!(
        resume(fixture.dir.path(), VERSION).expect("second start"),
        Resumed::RollBack
    );
    roll_back(fixture.dir.path()).expect("roll back");
    fixture.assert_files(&OLD);
}

#[test]
fn a_rolled_back_version_is_remembered_until_it_runs() {
    let fixture = Fixture::new();
    fixture.prepare().expect("delta").apply().expect("apply");
    assert_eq!(failed_version(fixture.dir.path()), None);
    assert_eq!(
        resume(fixture.dir.path(), VERSION).expect("first start"),
        Resumed::Starting
    );
    assert_eq!(
        resume(fixture.dir.path(), VERSION).expect("second start"),
        Resumed::RollBack
    );
    roll_back(fixture.dir.path()).expect("roll back");
    assert_eq!(failed_version(fixture.dir.path()).as_deref(), Some(VERSION));
    assert_eq!(
        resume(fixture.dir.path(), "0.3.0").expect("restored start"),
        Resumed::Nothing
    );
    assert_eq!(failed_version(fixture.dir.path()).as_deref(), Some(VERSION));

    assert_eq!(
        resume(fixture.dir.path(), VERSION).expect("full reinstall"),
        Resumed::Nothing
    );
    assert_eq!(failed_version(fixture.dir.path()), None);
}

#[test]
fn a_garbled_failed_version_file_is_ignored() {
    let fixture = Fixture::new();
    let root = staging_root(fixture.dir.path());
    fs::create_dir_all(&root).expect("root");
    fs::write(root.join(FAILED), [0xff, 0xfe, b'\n']).expect("failed file");
    assert_eq!(failed_version(fixture.dir.path()), None);
    fs::write(root.join(FAILED), vec![b'9'; 5000]).expect("failed file");
    assert_eq!(failed_version(fixture.dir.path()), None);
}

#[test]
fn a_delta_that_cannot_be_handed_over_makes_way_for_the_whole_file() -> DeltaResult<()> {
    use crate::update::{Staged, Updates};
    let fixture = Fixture::new();
    let updates = Updates::new(None, true, "0.3.0".into());
    updates.stage(Staged::files(VERSION.into(), fixture.prepare()?));
    let Ok(staged) = updates.begin_install(false) else {
        panic!("the staged update is not ready");
    };
    let marker = fixture.dir.path().join("update-target");
    // Without a launcher there is no helper that could finish the update.
    let installed = updates.finish_install(staged, &marker, Path::new(""));
    assert_eq!(installed, None);
    assert!(updates.failed() && updates.delta_failed(VERSION));
    assert_eq!(updates.failed_version(), None);
    assert!(updates.for_channel_change().delta_failed(VERSION));
    Ok(())
}
