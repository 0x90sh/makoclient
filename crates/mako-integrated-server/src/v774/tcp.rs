use std::io::BufReader;
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use mako_protocol::frame::FrameCodec;

use super::announce::LanAnnouncement;
use super::server::{Guests, LocalConnection, LocalServer};
use crate::error::ServerError;

pub const DEFAULT_PORT: u16 = 25565;
const READ_TIMEOUT: Duration = Duration::from_secs(35);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(50);
const OUTBOUND_WAIT: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostConfig {
    pub bind: SocketAddr,
    pub max_players: usize,
}

impl Default for HostConfig {
    fn default() -> Self {
        Self::localhost(DEFAULT_PORT)
    }
}

impl HostConfig {
    pub fn localhost(port: u16) -> Self {
        Self {
            bind: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port),
            max_players: 8,
        }
    }

    pub fn lan(port: u16) -> Self {
        Self {
            bind: SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port),
            max_players: 8,
        }
    }
}

pub struct TcpHost {
    server: Option<Arc<LocalServer>>,
    local_addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// The way in from the network of a world that is already running. Closes when it is dropped.
pub struct LanDoor {
    local_addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    _announcement: Option<LanAnnouncement>,
}

impl LanDoor {
    pub fn port(&self) -> u16 {
        self.local_addr.port()
    }
}

impl Drop for LanDoor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

type Listening = (SocketAddr, Arc<AtomicBool>, JoinHandle<()>);

/// Lets players in on `config`, as guests of the world or as its owner.
fn listen(
    server: Arc<LocalServer>,
    config: HostConfig,
    guests: Option<Guests>,
) -> Result<Listening, ServerError> {
    let listener = TcpListener::bind(config.bind).map_err(ServerError::Spawn)?;
    listener.set_nonblocking(true).map_err(ServerError::Spawn)?;
    let local_addr = listener.local_addr().map_err(ServerError::Spawn)?;
    let stop = Arc::new(AtomicBool::new(false));
    let acceptor = Acceptor {
        listener,
        server,
        stop: stop.clone(),
        players: Arc::new(AtomicUsize::new(0)),
        max_players: config.max_players,
        guests,
    };
    let thread = std::thread::Builder::new()
        .name("mako-host-accept".into())
        .spawn(move || acceptor.run())
        .map_err(ServerError::Spawn)?;
    Ok((local_addr, stop, thread))
}

impl TcpHost {
    pub fn start(server: LocalServer, config: HostConfig) -> Result<Self, ServerError> {
        let server = Arc::new(server);
        let (local_addr, stop, thread) = listen(server.clone(), config, None)?;
        Ok(Self {
            server: Some(server),
            local_addr,
            stop,
            thread: Some(thread),
        })
    }

    /// Opens the running world to the network and announces it there as `motd`.
    pub fn open_to_lan(
        &self,
        config: HostConfig,
        guests: Guests,
        motd: &str,
    ) -> Result<LanDoor, ServerError> {
        let server = self.server.clone().ok_or(ServerError::Disconnected)?;
        let (local_addr, stop, thread) = listen(server, config, Some(guests))?;
        Ok(LanDoor {
            local_addr,
            stop,
            thread: Some(thread),
            _announcement: LanAnnouncement::start(motd, local_addr.port()),
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn announce_on_lan(&self, motd: &str) -> Option<super::announce::LanAnnouncement> {
        super::announce::LanAnnouncement::start(motd, self.local_addr.port())
    }

    pub fn server(&self) -> Option<&LocalServer> {
        self.server.as_deref()
    }

    pub fn stop(mut self) -> Result<(), ServerError> {
        self.shutdown_inner()
    }

    fn shutdown_inner(&mut self) -> Result<(), ServerError> {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            thread.join().map_err(|_| ServerError::Join)?;
        }
        self.server.take();
        Ok(())
    }
}

impl Drop for TcpHost {
    fn drop(&mut self) {
        let _ = self.shutdown_inner();
    }
}

struct Acceptor {
    listener: TcpListener,
    server: Arc<LocalServer>,
    stop: Arc<AtomicBool>,
    players: Arc<AtomicUsize>,
    max_players: usize,
    guests: Option<Guests>,
}

impl Acceptor {
    fn run(self) {
        while !self.stop.load(Ordering::Relaxed) {
            match self.listener.accept() {
                Ok((stream, _)) => self.admit(stream),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(POLL);
                }
                Err(_) => std::thread::sleep(POLL),
            }
        }
    }

    fn admit(&self, stream: TcpStream) {
        let Some(place) = Place::take(&self.players, self.max_players) else {
            let _ = stream.shutdown(Shutdown::Both);
            return;
        };
        let connection = match self.guests {
            Some(guests) => self.server.connect_guest(guests),
            None => self.server.connect(),
        };
        let Ok(connection) = connection else {
            return;
        };
        if let Err(error) = bridge(stream, connection, self.stop.clone(), place) {
            log::debug!("a player's connection failed while it was set up: {error}");
        }
    }
}

/// One of the places for players; free again when it is dropped, however the connection ends.
struct Place(Arc<AtomicUsize>);

impl Place {
    /// Only the accepting thread takes places, so nobody can take one between the check and the count.
    fn take(players: &Arc<AtomicUsize>, max: usize) -> Option<Self> {
        if players.load(Ordering::Relaxed) >= max {
            return None;
        }
        players.fetch_add(1, Ordering::Relaxed);
        Some(Self(players.clone()))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

fn bridge(
    stream: TcpStream,
    connection: LocalConnection,
    stop: Arc<AtomicBool>,
    place: Place,
) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(READ_TIMEOUT))?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
    let reader_stream = stream.try_clone()?;
    let connection = Arc::new(connection);
    let done = Arc::new(AtomicBool::new(false));

    let upstream = connection.clone();
    let upstream_done = done.clone();
    let shutdown_stream = stream.try_clone()?;
    std::thread::Builder::new()
        .name("mako-host-read".into())
        .spawn(move || {
            let codec = FrameCodec::new();
            let mut reader = BufReader::new(reader_stream);
            while let Ok(payload) = codec.read_frame(&mut reader) {
                if upstream.send(payload).is_err() {
                    break;
                }
            }
            upstream_done.store(true, Ordering::Relaxed);
            drop(place);
            let _ = shutdown_stream.shutdown(Shutdown::Both);
        })?;

    std::thread::Builder::new()
        .name("mako-host-write".into())
        .spawn(move || {
            let codec = FrameCodec::new();
            let mut writer = stream;
            while !done.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed) {
                match connection.recv_timeout(OUTBOUND_WAIT) {
                    Ok(payload) => {
                        if codec.write_frame(&mut writer, &payload).is_err() {
                            break;
                        }
                    }
                    Err(ServerError::Timeout) => {}
                    Err(_) => break,
                }
            }
            let _ = writer.shutdown(Shutdown::Both);
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_free_again_exactly_once() {
        let players = Arc::new(AtomicUsize::new(0));
        let first = Place::take(&players, 2);
        let second = Place::take(&players, 2);
        assert!(first.is_some() && second.is_some());
        assert!(Place::take(&players, 2).is_none());
        assert_eq!(players.load(Ordering::Relaxed), 2);
        drop(first);
        assert!(Place::take(&players, 2).is_some());
        drop(second);
        assert_eq!(players.load(Ordering::Relaxed), 0);
        assert!(Place::take(&players, 0).is_none());
        assert_eq!(players.load(Ordering::Relaxed), 0);
    }
}
