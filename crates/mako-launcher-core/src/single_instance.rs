use std::io::{self, BufRead, BufReader, Read, Write};
#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use interprocess::local_socket::prelude::*;
use interprocess::local_socket::{
    GenericFilePath, GenericNamespaced, Listener, ListenerOptions, Name, Stream,
};
use sha2::{Digest, Sha256};
use thiserror::Error;

const SHOW: &str = "show";
const REPLY_OK: &[u8] = b"ok\n";
const REPLY_UNKNOWN: &[u8] = b"unknown\n";
const MAX_LINE: u64 = 64;
const MAX_ACCEPT_FAILURES: u32 = 20;
const ACCEPT_RETRY: Duration = Duration::from_millis(100);
const STOP_WAIT: Duration = Duration::from_secs(1);
pub(crate) const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Error)]
pub enum Error {
    #[error("the single-instance name is not valid: {0}")]
    Name(io::Error),
    #[error("could not listen for a second launcher: {0}")]
    Listen(io::Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    Show,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Endpoint {
    Namespaced(String),
    File(PathBuf),
}

impl Endpoint {
    pub fn for_user() -> Self {
        let user = ["USERNAME", "USER", "LOGNAME"]
            .iter()
            .find_map(|variable| std::env::var(variable).ok().filter(|name| !name.is_empty()))
            .unwrap_or_default();
        let digest = Sha256::digest(user.as_bytes());
        let tag: String = digest
            .iter()
            .take(8)
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let name = if cfg!(feature = "dev") {
            format!("mako-launcher-dev-{tag}")
        } else {
            format!("mako-launcher-{tag}")
        };
        if cfg!(any(windows, target_os = "linux")) {
            return Self::Namespaced(name);
        }
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .filter(|dir| !dir.is_empty())
            .map_or_else(std::env::temp_dir, PathBuf::from);
        Self::File(dir.join(format!("{name}.sock")))
    }

    fn name(&self) -> io::Result<Name<'static>> {
        match self {
            Self::Namespaced(name) => name.clone().to_ns_name::<GenericNamespaced>(),
            Self::File(path) => path.clone().to_fs_name::<GenericFilePath>(),
        }
    }
}

enum Ask {
    Answered,
    Silent,
    Dead,
}

/// The player has just started this launcher, so Windows lets it put a window in front. The one that already runs
/// needs that right to come forward.
fn let_come_to_front(first: &Stream) {
    #[cfg(windows)]
    if let Some(process) = first.peer_creds().ok().and_then(|creds| creds.pid()) {
        mako_sysmem::desktop::let_come_to_front(process);
    }
    #[cfg(not(windows))]
    let _ = first;
}

fn exchange(name: Name<'static>) -> bool {
    let Ok(stream) = Stream::connect(name) else {
        return false;
    };
    let_come_to_front(&stream);
    let mut reader = BufReader::new(stream);
    if reader
        .get_mut()
        .write_all(format!("{SHOW}\n").as_bytes())
        .and_then(|()| reader.get_mut().flush())
        .is_err()
    {
        return false;
    }
    let mut reply = String::new();
    reader
        .by_ref()
        .take(MAX_LINE)
        .read_line(&mut reply)
        .is_ok_and(|read| read > 0)
}

fn ask(endpoint: &Endpoint) -> Result<Ask, Error> {
    let name = endpoint.name().map_err(Error::Name)?;
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(exchange(name));
    });
    Ok(match receiver.recv_timeout(HANDSHAKE_TIMEOUT) {
        Ok(true) => Ask::Answered,
        Ok(false) => Ask::Dead,
        Err(_) => Ask::Silent,
    })
}

fn listen(endpoint: &Endpoint, overwrite: bool) -> io::Result<Listener> {
    let options = ListenerOptions::new()
        .name(endpoint.name()?)
        .try_overwrite(overwrite)
        .max_spin_time(Duration::from_secs(1));
    #[cfg(unix)]
    if let Endpoint::File(path) = endpoint {
        return private_file(options, path);
    }
    options.create_sync()
}

#[cfg(target_os = "linux")]
fn private_file(options: ListenerOptions<'_>, _path: &Path) -> io::Result<Listener> {
    use interprocess::os::unix::local_socket::ListenerOptionsExt;
    options.mode(0o600).create_sync()
}

/// macOS cannot set the mode of a socket before it has a file. The file is in the user's own temporary folder,
/// which nobody else can open.
#[cfg(all(unix, not(target_os = "linux")))]
fn private_file(options: ListenerOptions<'_>, path: &Path) -> io::Result<Listener> {
    use std::os::unix::fs::PermissionsExt;
    let listener = options.create_sync()?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

type Callback = Arc<dyn Fn(Message) + Send + Sync>;

fn serve(stream: Stream, on_message: &Callback) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.by_ref().take(MAX_LINE).read_line(&mut line).is_err() {
        return;
    }
    let reply = if line.trim() == SHOW {
        on_message(Message::Show);
        REPLY_OK
    } else {
        REPLY_UNKNOWN
    };
    let _ = reader.get_mut().write_all(reply);
    let _ = reader.get_mut().flush();
}

fn run(listener: Listener, stop: &AtomicBool, on_message: &Callback) {
    let mut failures = 0u32;
    for connection in listener.incoming() {
        if stop.load(Ordering::Acquire) {
            return;
        }
        match connection {
            Ok(stream) => {
                failures = 0;
                let on_message = on_message.clone();
                thread::spawn(move || serve(stream, &on_message));
            }
            Err(_) => {
                failures += 1;
                if failures > MAX_ACCEPT_FAILURES {
                    return;
                }
                thread::sleep(ACCEPT_RETRY);
            }
        }
    }
}

pub struct Primary {
    endpoint: Endpoint,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Primary {
    fn start(endpoint: Endpoint, listener: Listener, on_message: Callback) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let stop = stop.clone();
            thread::spawn(move || run(listener, &stop, &on_message))
        };
        Self {
            endpoint,
            stop,
            thread: Some(thread),
        }
    }

    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }
}

impl Drop for Primary {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Ok(name) = self.endpoint.name() {
            let _ = Stream::connect(name);
        }
        let Some(thread) = self.thread.take() else {
            return;
        };
        let started = Instant::now();
        while !thread.is_finished() && started.elapsed() < STOP_WAIT {
            thread::sleep(Duration::from_millis(5));
        }
        if thread.is_finished() {
            let _ = thread.join();
        }
    }
}

pub enum Outcome {
    First(Primary),
    Second,
}

pub fn acquire(on_message: impl Fn(Message) + Send + Sync + 'static) -> Result<Outcome, Error> {
    acquire_at(&Endpoint::for_user(), on_message)
}

pub fn acquire_at(
    endpoint: &Endpoint,
    on_message: impl Fn(Message) + Send + Sync + 'static,
) -> Result<Outcome, Error> {
    if !matches!(ask(endpoint)?, Ask::Dead) {
        return Ok(Outcome::Second);
    }
    let on_message: Callback = Arc::new(on_message);
    match listen(endpoint, false) {
        Ok(listener) => {
            return Ok(Outcome::First(Primary::start(
                endpoint.clone(),
                listener,
                on_message,
            )));
        }
        Err(error) if error.kind() == io::ErrorKind::AddrInUse => {}
        Err(error) => return Err(Error::Listen(error)),
    }
    if !matches!(ask(endpoint)?, Ask::Dead) {
        return Ok(Outcome::Second);
    }
    let listener = listen(endpoint, true).map_err(Error::Listen)?;
    Ok(Outcome::First(Primary::start(
        endpoint.clone(),
        listener,
        on_message,
    )))
}

#[cfg(test)]
#[path = "single_instance_tests.rs"]
mod tests;
