use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use socket2::{Domain, Protocol, SockAddr, Socket, Type};

const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 2, 60);
const PORT: u16 = 4445;
const MAX_GAMES: usize = 32;
const READ_TIMEOUT: Duration = Duration::from_millis(200);
const EXPIRY: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    pub motd: String,
    pub address: SocketAddrV4,
    last_seen: Instant,
}

impl Game {
    pub fn new(motd: &str, address: SocketAddrV4) -> Self {
        Self {
            motd: motd.into(),
            address,
            last_seen: Instant::now(),
        }
    }
}

pub struct Discovery {
    games: Vec<Game>,
    incoming: Receiver<Game>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Discovery {
    pub fn start() -> Option<Self> {
        match open_listener() {
            Ok(socket) => Some(Self::with_socket(socket)),
            Err(error) => {
                log::warn!("LAN discovery is unavailable: {error}");
                None
            }
        }
    }

    fn with_socket(socket: UdpSocket) -> Self {
        let (sender, incoming) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let worker = std::thread::spawn(move || listen(socket, sender, flag));
        Self {
            games: Vec::new(),
            incoming,
            stop,
            worker: Some(worker),
        }
    }

    pub fn with_games(games: Vec<Game>) -> Self {
        let (_, incoming) = channel();
        Self {
            games,
            incoming,
            stop: Arc::new(AtomicBool::new(false)),
            worker: None,
        }
    }

    pub fn games(&self) -> &[Game] {
        &self.games
    }

    pub fn poll(&mut self, now: Instant) {
        while let Ok(game) = self.incoming.try_recv() {
            self.accept(game);
        }
        self.games
            .retain(|game| now.duration_since(game.last_seen) < EXPIRY);
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // The worker leaves within one read timeout; joining would stall the frame.
        drop(self.worker.take());
    }

    fn accept(&mut self, game: Game) {
        match self
            .games
            .iter()
            .position(|known| known.address == game.address)
        {
            Some(index) => self.games[index] = game,
            None if self.games.len() < MAX_GAMES => self.games.push(game),
            None => {}
        }
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        self.stop();
    }
}

fn open_listener() -> std::io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    #[cfg(unix)]
    socket.set_reuse_port(true)?;
    socket.bind(&SockAddr::from(SocketAddrV4::new(
        Ipv4Addr::UNSPECIFIED,
        PORT,
    )))?;
    // Without a default route (offline, or some VPNs on macOS) the first join fails, but games on this computer
    // and on the other interfaces can still be heard.
    let mut joined = socket.join_multicast_v4(&GROUP, &Ipv4Addr::UNSPECIFIED);
    for interface in std::iter::once(Ipv4Addr::LOCALHOST).chain(interface_addresses()) {
        joined = joined.or(socket.join_multicast_v4(&GROUP, &interface));
    }
    joined?;
    socket.set_multicast_loop_v4(true)?;
    socket.set_read_timeout(Some(READ_TIMEOUT))?;
    Ok(socket.into())
}

fn interface_addresses() -> Vec<Ipv4Addr> {
    let Ok(interfaces) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let mut addresses: Vec<Ipv4Addr> = interfaces
        .into_iter()
        .filter_map(|interface| match interface.ip() {
            std::net::IpAddr::V4(ip) if !ip.is_unspecified() => Some(ip),
            _ => None,
        })
        .collect();
    addresses.sort();
    addresses.dedup();
    addresses
}

fn listen(socket: UdpSocket, sender: Sender<Game>, stop: Arc<AtomicBool>) {
    // Large enough for any datagram: on Windows one that does not fit is an error, not a cut.
    let mut buf = vec![0u8; usize::from(u16::MAX)];
    while !stop.load(Ordering::Relaxed) {
        let (len, from) = match socket.recv_from(&mut buf) {
            Ok(received) => received,
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::Interrupted
                ) =>
            {
                continue;
            }
            Err(error) => {
                log::warn!("LAN discovery stopped: {error}");
                return;
            }
        };
        let SocketAddr::V4(from) = from else { continue };
        let Some(announcement) = mako_protocol::lan::parse(&buf[..len]) else {
            continue;
        };
        let game = Game {
            motd: mako_protocol::status::strip_formatting(&announcement.motd),
            address: SocketAddrV4::new(*from.ip(), announcement.port),
            last_seen: Instant::now(),
        };
        if sender.send(game).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offline() -> Discovery {
        Discovery::with_games(Vec::new())
    }

    fn game(motd: &str, port: u16, last_seen: Instant) -> Game {
        Game {
            motd: motd.into(),
            address: SocketAddrV4::new(Ipv4Addr::new(192, 168, 1, 20), port),
            last_seen,
        }
    }

    #[test]
    fn games_are_keyed_by_address_and_refreshed() {
        let mut discovery = offline();
        let now = Instant::now();
        discovery.accept(game("First", 25565, now));
        discovery.accept(game("Renamed", 25565, now));
        discovery.accept(game("Other", 25566, now));
        let games = discovery.games();
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].motd, "Renamed");
        assert_eq!(games[1].address.port(), 25566);
    }

    #[test]
    fn the_game_list_is_capped() {
        let mut discovery = offline();
        let now = Instant::now();
        for i in 0..MAX_GAMES + 5 {
            discovery.accept(game("World", 25565 + i as u16, now));
        }
        assert_eq!(discovery.games().len(), MAX_GAMES);
    }

    #[test]
    fn unheard_games_expire() {
        let mut discovery = offline();
        let now = Instant::now();
        discovery.accept(game("World", 25565, now));
        discovery.poll(now + Duration::from_secs(1));
        assert_eq!(discovery.games().len(), 1);
        discovery.poll(now + EXPIRY + Duration::from_millis(1));
        assert!(discovery.games().is_empty());
    }

    #[test]
    fn a_heard_game_stays_alive() {
        let mut discovery = offline();
        let now = Instant::now();
        discovery.accept(game("World", 25565, now));
        discovery.poll(now + Duration::from_secs(4));
        discovery.accept(game("World", 25565, now + Duration::from_secs(4)));
        discovery.poll(now + Duration::from_secs(8));
        assert_eq!(discovery.games().len(), 1);
    }

    #[test]
    fn a_loopback_announcement_is_discovered() {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        socket.set_read_timeout(Some(READ_TIMEOUT)).unwrap();
        let port = socket.local_addr().unwrap().port();
        let mut discovery = Discovery::with_socket(socket);
        let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        sender
            .send_to(
                b"[MOTD]Test World[/MOTD][AD]25565[/AD]",
                (Ipv4Addr::LOCALHOST, port),
            )
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            discovery.poll(Instant::now());
            if let Some(game) = discovery.games().first() {
                assert_eq!(game.motd, "Test World");
                assert_eq!(game.address.port(), 25565);
                discovery.stop();
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        discovery.stop();
        panic!("announcement not received");
    }
}
