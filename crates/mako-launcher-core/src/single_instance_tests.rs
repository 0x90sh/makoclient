use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::{self, Receiver};
use std::time::SystemTime;

use super::*;

const WAIT: Duration = Duration::from_secs(5);

fn unique_endpoint(tag: &str) -> Endpoint {
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    Endpoint::Namespaced(format!("mako-test-{tag}-{}-{nanos}", std::process::id()))
}

fn channel_callback() -> (impl Fn(Message) + Send + Sync + 'static, Receiver<Message>) {
    let (sender, receiver) = mpsc::channel();
    let sender = std::sync::Mutex::new(sender);
    let callback = move |message| {
        if let Ok(sender) = sender.lock() {
            let _ = sender.send(message);
        }
    };
    (callback, receiver)
}

fn first(outcome: Result<Outcome, Error>) -> Primary {
    match outcome {
        Ok(Outcome::First(primary)) => primary,
        Ok(Outcome::Second) => panic!("expected the first instance"),
        Err(error) => panic!("acquire failed: {error}"),
    }
}

fn is_second(outcome: Result<Outcome, Error>) -> bool {
    matches!(outcome, Ok(Outcome::Second))
}

#[test]
fn the_second_instance_is_told_to_exit_and_the_first_gets_show() {
    let endpoint = unique_endpoint("show");
    let (callback, received) = channel_callback();
    let primary = first(acquire_at(&endpoint, callback));
    assert_eq!(primary.endpoint(), &endpoint);

    let late_calls = Arc::new(AtomicUsize::new(0));
    for _ in 0..3 {
        let counter = late_calls.clone();
        let outcome = acquire_at(&endpoint, move |_| {
            counter.fetch_add(1, Ordering::Relaxed);
        });
        assert!(is_second(outcome));
        assert_eq!(received.recv_timeout(WAIT), Ok(Message::Show));
    }
    assert_eq!(late_calls.load(Ordering::Relaxed), 0);
    assert!(received.try_recv().is_err());
}

#[test]
fn the_name_is_free_again_after_the_first_instance_is_dropped() {
    let endpoint = unique_endpoint("drop");
    let primary = first(acquire_at(&endpoint, |_| {}));
    assert!(is_second(acquire_at(&endpoint, |_| {})));
    drop(primary);
    let (callback, received) = channel_callback();
    let again = first(acquire_at(&endpoint, callback));
    assert!(is_second(acquire_at(&endpoint, |_| {})));
    assert_eq!(received.recv_timeout(WAIT), Ok(Message::Show));
    drop(again);
}

#[test]
fn unknown_messages_are_answered_but_not_delivered() {
    let endpoint = unique_endpoint("unknown");
    let (callback, received) = channel_callback();
    let _primary = first(acquire_at(&endpoint, callback));

    let name = endpoint.name().expect("name");
    let stream = Stream::connect(name).expect("connect");
    let mut reader = BufReader::new(stream);
    reader.get_mut().write_all(b"bogus\n").expect("write");
    let mut reply = String::new();
    reader.read_line(&mut reply).expect("reply");
    assert_eq!(reply, "unknown\n");
    assert!(received.recv_timeout(Duration::from_millis(300)).is_err());

    let name = endpoint.name().expect("name");
    let stream = Stream::connect(name).expect("connect");
    let mut reader = BufReader::new(stream);
    reader.get_mut().write_all(b"show\n").expect("write");
    let mut reply = String::new();
    reader.read_line(&mut reply).expect("reply");
    assert_eq!(reply, "ok\n");
    assert_eq!(received.recv_timeout(WAIT), Ok(Message::Show));
}

#[test]
fn a_silent_peer_does_not_keep_the_second_instance_waiting() {
    let endpoint = unique_endpoint("silent");
    let listener = ListenerOptions::new()
        .name(endpoint.name().expect("name"))
        .create_sync()
        .expect("listener");
    let held = thread::spawn(move || {
        let mut streams = Vec::new();
        for connection in listener.incoming().take(1).flatten() {
            streams.push(connection);
        }
        thread::sleep(HANDSHAKE_TIMEOUT + Duration::from_millis(500));
        drop(streams);
    });
    let started = Instant::now();
    assert!(is_second(acquire_at(&endpoint, |_| {})));
    assert!(started.elapsed() < HANDSHAKE_TIMEOUT * 2);
    held.join().expect("peer thread");
}

#[cfg(unix)]
#[test]
fn a_stale_socket_file_is_taken_over() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("mako-launcher.sock");
    drop(std::os::unix::net::UnixListener::bind(&path).expect("bind"));
    assert!(path.exists(), "the dead listener left its file behind");

    let endpoint = Endpoint::File(path.clone());
    let (callback, received) = channel_callback();
    let primary = first(acquire_at(&endpoint, callback));
    let mode = std::os::unix::fs::MetadataExt::mode(&path.metadata().expect("socket"));
    assert_eq!(mode & 0o777, 0o600);
    assert!(is_second(acquire_at(&endpoint, |_| {})));
    assert_eq!(received.recv_timeout(WAIT), Ok(Message::Show));
    drop(primary);
    assert!(!path.exists(), "a clean exit removes the socket file");
}

#[test]
fn the_user_endpoint_is_stable_and_has_a_valid_name() {
    let endpoint = Endpoint::for_user();
    assert_eq!(endpoint, Endpoint::for_user());
    assert!(endpoint.name().is_ok());
    let expect_namespaced = cfg!(any(windows, target_os = "linux"));
    assert_eq!(
        matches!(endpoint, Endpoint::Namespaced(_)),
        expect_namespaced
    );
    match endpoint {
        Endpoint::Namespaced(name) => assert!(name.starts_with("mako-launcher-")),
        Endpoint::File(path) => {
            let name = path.file_name().and_then(|name| name.to_str());
            assert!(
                name.is_some_and(
                    |name| name.starts_with("mako-launcher-") && name.ends_with(".sock")
                )
            );
        }
    }
}
