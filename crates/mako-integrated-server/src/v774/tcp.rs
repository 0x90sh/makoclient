use std::io::{BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use mako_protocol::frame::{FrameCodec, FrameScratch};

use super::announce::LanAnnouncement;
use super::guests::{Gate, OpenWorld};
use super::server::{LocalConnection, LocalServer};
use crate::error::ServerError;

pub const DEFAULT_PORT: u16 = 25565;
pub(super) const READ_TIMEOUT: Duration = Duration::from_secs(35);
pub(super) const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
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

/// Lets players in on `config`: guests if the world is `open`, otherwise its owner.
fn listen(
    server: &Arc<LocalServer>,
    config: HostConfig,
    open: Option<OpenWorld>,
) -> Result<Listening, ServerError> {
    let listener = TcpListener::bind(config.bind).map_err(ServerError::Spawn)?;
    listener.set_nonblocking(true).map_err(ServerError::Spawn)?;
    let local_addr = listener.local_addr().map_err(ServerError::Spawn)?;
    let stop = Arc::new(AtomicBool::new(false));
    let door = std::thread::Builder::new().name("mako-host-accept".into());
    let thread = match open {
        Some(world) => {
            // The player whose world it is counts too.
            let places = config.max_players.saturating_sub(1);
            let (entry, stop) = (server.entry(), stop.clone());
            door.spawn(
                move || match Gate::new(entry, world, places, stop.clone()).map(Arc::new) {
                    Ok(gate) => accept(&listener, &stop, |stream, address| {
                        gate.admit(stream, address.ip());
                    }),
                    Err(error) => log::error!("nobody can join the open world: {error}"),
                },
            )
        }
        None => {
            let acceptor = Acceptor {
                server: server.clone(),
                stop: stop.clone(),
                players: Arc::new(AtomicUsize::new(0)),
                max_players: config.max_players,
            };
            door.spawn(move || {
                accept(&listener, &acceptor.stop, |stream, _| {
                    acceptor.admit(stream);
                });
            })
        }
    }
    .map_err(ServerError::Spawn)?;
    Ok((local_addr, stop, thread))
}

impl TcpHost {
    pub fn start(server: LocalServer, config: HostConfig) -> Result<Self, ServerError> {
        let server = Arc::new(server);
        let (local_addr, stop, thread) = listen(&server, config, None)?;
        Ok(Self {
            server: Some(server),
            local_addr,
            stop,
            thread: Some(thread),
        })
    }

    /// Opens the running world to the network and announces it there.
    pub fn open_to_lan(
        &self,
        config: HostConfig,
        world: OpenWorld,
    ) -> Result<LanDoor, ServerError> {
        let server = self.server.as_ref().ok_or(ServerError::Disconnected)?;
        let motd = world.motd.clone();
        let (local_addr, stop, thread) = listen(server, config, Some(world))?;
        Ok(LanDoor {
            local_addr,
            stop,
            thread: Some(thread),
            _announcement: LanAnnouncement::start(&motd, local_addr.port()),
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

    /// Closes the world. See [`LocalServer::shutdown`] for what an error means.
    pub fn stop(mut self) -> Result<(), ServerError> {
        self.shutdown_inner()
    }

    fn shutdown_inner(&mut self) -> Result<(), ServerError> {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            thread.join().map_err(|_| ServerError::Join)?;
        }
        // Nobody else has it any more, now that no player can come in.
        let server = self.server.take().and_then(Arc::into_inner);
        server.map_or(Ok(()), LocalServer::shutdown)
    }
}

impl Drop for TcpHost {
    fn drop(&mut self) {
        let _ = self.shutdown_inner();
    }
}

fn accept(listener: &TcpListener, stop: &AtomicBool, admit: impl Fn(TcpStream, SocketAddr)) {
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, address)) => admit(stream, address),
            Err(_) => std::thread::sleep(POLL),
        }
    }
}

struct Acceptor {
    server: Arc<LocalServer>,
    stop: Arc<AtomicBool>,
    players: Arc<AtomicUsize>,
    max_players: usize,
}

impl Acceptor {
    fn admit(&self, stream: TcpStream) {
        let Some(place) = Place::take(&self.players, self.max_players) else {
            let _ = stream.shutdown(Shutdown::Both);
            return;
        };
        let Ok(connection) = self.server.connect() else {
            return;
        };
        if let Err(error) = bridge(stream, connection, self.stop.clone(), place) {
            log::debug!("a player's connection failed while it was set up: {error}");
        }
    }
}

/// One of the places for players; free again when it is dropped, however the connection ends.
#[derive(Debug)]
pub(super) struct Place(Arc<AtomicUsize>);

impl Place {
    pub(super) fn take(players: &Arc<AtomicUsize>, max: usize) -> Option<Self> {
        let place = Self(players.clone());
        (players.fetch_add(1, Ordering::Relaxed) < max).then_some(place)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Hands the player's packets to the server until the connection ends. Fails when the world lets go
/// of the player.
pub(super) fn read_all(
    reader: &mut impl Read,
    codec: FrameCodec,
    connection: &LocalConnection,
) -> Result<(), ServerError> {
    while let Ok(payload) = codec.read_frame(reader) {
        connection.send(payload)?;
    }
    Ok(())
}

/// Hands the server's packets to the player until one side ends it or the host stops.
pub(super) fn write_all(
    mut writer: impl Write,
    codec: FrameCodec,
    connection: &LocalConnection,
    done: &AtomicBool,
    stop: &AtomicBool,
) {
    let (mut frame, mut scratch) = (Vec::new(), FrameScratch::new());
    while !done.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed) {
        match connection.recv_timeout(OUTBOUND_WAIT) {
            Ok(payload) => {
                frame.clear();
                // An item with too much data costs the player one packet, not the whole game.
                if let Err(error) = codec.encode_with(&payload, &mut frame, &mut scratch) {
                    log::warn!("a packet of {} bytes is not sent: {error}", payload.len());
                    continue;
                }
                if writer.write_all(&frame).is_err() {
                    break;
                }
            }
            Err(ServerError::Timeout) => {}
            Err(_) => break,
        }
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
            let mut reader = BufReader::new(reader_stream);
            let _ = read_all(&mut reader, FrameCodec::new(), &upstream);
            upstream_done.store(true, Ordering::Relaxed);
            drop(place);
            let _ = shutdown_stream.shutdown(Shutdown::Both);
        })?;

    std::thread::Builder::new()
        .name("mako-host-write".into())
        .spawn(move || {
            write_all(&stream, FrameCodec::new(), &connection, &done, &stop);
            let _ = stream.shutdown(Shutdown::Both);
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
