//! Who comes through the open door of a world. Like the real 1.21.11 client, the host asks each
//! guest for encryption and then the session service which account that is; a guest without one gets
//! in too, under an id made from its name (`scenarios/1.21.11-lan-guests`). Each guest does this on
//! a thread of its own, so neither the world nor the other guests wait for it.

use std::collections::HashMap;
use std::io::{BufReader, ErrorKind, Read, Write};
use std::net::{IpAddr, Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use mako_protocol::crypto::{CipherReader, CipherWriter, HostKey, server_hash, verify_token};
use mako_protocol::frame::FrameCodec;
use mako_protocol::packet::{
    EncryptionResponse, Handshake, LoginDisconnect, NextState, Packet, SetCompression,
};
use mako_protocol::v774::PROTOCOL;
use mako_protocol::v774::address::offline_uuid;
use mako_protocol::v774::configuration::clientbound as configuration;
use mako_protocol::v774::login::{EncryptionRequest, LoginStart, ProfileProperty};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::clientbound as play;
use thiserror::Error;

use super::server::{Entry, Guests, LocalConnection};
use super::session::Phase;
use super::tcp::{Place, READ_TIMEOUT, WRITE_TIMEOUT, read_all, write_all};
use crate::error::ServerError;

/// From the first byte to the end of the login, as the real host measures it.
const LOGIN_TIME: Duration = Duration::from_secs(30);
/// How often a login looks whether the door is still open.
const LOOK: Duration = Duration::from_millis(250);
/// How long the last packets for a guest may take that the world has let go of. They say why.
const LAST_WORDS: Duration = Duration::from_secs(2);
/// Guests that are still logging in, all together and from one address.
const MAX_LOGINS: usize = 32;
const MAX_LOGINS_PER_ADDRESS: usize = 8;
/// What the real host says in its Set Compression.
const COMPRESSION: i32 = 256;
pub(super) const NAME_TAKEN: &str = "multiplayer.disconnect.name_taken";
pub(super) const DUPLICATE_LOGIN: &str = "multiplayer.disconnect.duplicate_login";
pub(super) const UNREADABLE: &str = "multiplayer.disconnect.illegal_characters";
pub(super) const TOO_FAST: &str = "disconnect.spam";
const SERVER_FULL: &str = "multiplayer.disconnect.server_full";

/// What the session service knows about a guest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub uuid: u128,
    /// The skin, signed by Mojang.
    pub properties: Vec<ProfileProperty>,
}

/// Asks the session service who joined, by the name and the hash of the connection. `None`: nobody
/// it knows, or no answer. It has to come back within a few seconds.
pub type AskAccount = dyn Fn(&str, &str) -> Option<Account> + Send + Sync;

/// What the guests see of the player whose world it is. It may take its time.
pub type AskSkin = dyn Fn() -> Vec<ProfileProperty> + Send + Sync;

/// A world as the player opens it to the network.
pub struct OpenWorld {
    /// The name of the player whose world it is. No guest gets it.
    pub owner: String,
    /// What the list of LAN worlds shows.
    pub motd: String,
    pub guests: Guests,
    pub ask: Arc<AskAccount>,
    pub skin: Arc<AskSkin>,
}

/// A guest whose login is through.
#[derive(Debug)]
pub(super) struct Guest {
    pub name: String,
    pub uuid: u128,
    pub properties: Vec<ProfileProperty>,
    pub has_account: bool,
    /// Its place in the world, free for the next one as soon as the server lets go of this guest.
    pub _place: Option<Place>,
}

impl Guest {
    pub(super) fn new(name: String, account: Option<Account>) -> Self {
        let has_account = account.is_some();
        let account = account.unwrap_or_else(|| Account {
            uuid: offline_uuid(&name),
            properties: Vec::new(),
        });
        Self {
            name,
            uuid: account.uuid,
            properties: account.properties,
            has_account,
            _place: None,
        }
    }

    /// Whose player file this guest goes on with. A guest without an account gets neither one of an
    /// account nor one from before guests were checked, and nobody gets the file of the `owner`,
    /// which may be named after another account that played this world first. No name has a space.
    pub(super) fn file(&self, owner: Option<u128>) -> u128 {
        if !self.has_account {
            offline_uuid(&format!("guest {}", self.name))
        } else if owner == Some(self.uuid) {
            offline_uuid(&format!("guest {:032x}", self.uuid))
        } else {
            self.uuid
        }
    }

    /// Where the items of a guest with this name were before guests were checked.
    pub(super) fn unchecked_file(&self) -> Option<u128> {
        (!self.has_account).then_some(self.uuid)
    }
}

/// The packet that sends a player in `phase` away.
pub(super) fn goodbye(phase: Phase, reason: &str) -> Option<Vec<u8>> {
    let text = Nbt::Compound(vec![("translate".into(), Nbt::String(reason.into()))]);
    match phase {
        Phase::Handshake | Phase::Login => LoginDisconnect {
            reason: serde_json::json!({ "translate": reason }).to_string(),
        }
        .encode(),
        // The Login Success has already put the client into the configuration.
        Phase::AwaitLoginAcknowledged | Phase::Configuration => {
            configuration::Disconnect { reason: text }.encode()
        }
        Phase::Play => play::Disconnect { reason: text }.encode(),
        Phase::Status | Phase::Closed => return None,
    }
    .ok()
}

#[derive(Debug, Error)]
enum LoginError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Protocol(#[from] mako_protocol::Error),
    #[error(transparent)]
    Server(#[from] ServerError),
    #[error("it plays another version of the game")]
    Version,
    #[error("its name has characters that no name has")]
    Name,
    #[error("the world does not let it in: {0}")]
    Refused(&'static str),
}

impl LoginError {
    /// What the guest is told, if it can still be told something.
    fn reason(&self) -> Option<serde_json::Value> {
        let generic =
            |text| serde_json::json!({"translate": "disconnect.genericReason", "with": [text]});
        match self {
            Self::Refused(key) => Some(serde_json::json!({ "translate": key })),
            Self::Name => Some(generic("Invalid characters in username")),
            Self::Protocol(mako_protocol::Error::Io(_) | mako_protocol::Error::UnexpectedEof)
            | Self::Io(_)
            | Self::Server(_)
            | Self::Version => None,
            Self::Protocol(_) => Some(generic("Protocol error")),
        }
    }
}

/// The names the real host takes: any visible ASCII, but at most 16 of it.
fn valid(name: &str) -> bool {
    name.bytes().all(|byte| byte.is_ascii_graphic())
}

/// Counts the guests that are still logging in.
#[derive(Default)]
struct Logins(Mutex<HashMap<IpAddr, usize>>);

struct LoginSlot {
    logins: Arc<Logins>,
    address: IpAddr,
}

impl Logins {
    fn take(self: &Arc<Self>, address: IpAddr) -> Option<LoginSlot> {
        let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let here = open.get(&address).copied().unwrap_or(0);
        if here >= MAX_LOGINS_PER_ADDRESS || open.values().sum::<usize>() >= MAX_LOGINS {
            return None;
        }
        open.insert(address, here + 1);
        Some(LoginSlot {
            logins: self.clone(),
            address,
        })
    }
}

impl Drop for LoginSlot {
    fn drop(&mut self) {
        let mut open = self.logins.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(here) = open.get_mut(&self.address) {
            *here -= 1;
            if *here == 0 {
                open.remove(&self.address);
            }
        }
    }
}

/// A guest's connection. While `login` is set, reads end with its time or with the open door.
struct Incoming {
    stream: TcpStream,
    login: Option<(Instant, Arc<AtomicBool>)>,
}

impl Read for Incoming {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let Some((until, stop)) = &self.login else {
            return self.stream.read(buf);
        };
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() || stop.load(Ordering::Relaxed) {
                return Err(ErrorKind::TimedOut.into());
            }
            self.stream.set_read_timeout(Some(left.min(LOOK)))?;
            match self.stream.read(buf) {
                Err(error)
                    if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                read => return read,
            }
        }
    }
}

type Reader = CipherReader<BufReader<Incoming>>;

/// The time for the login no longer counts.
fn login_is_over(reader: &mut Reader) -> std::io::Result<()> {
    let incoming = reader.get_mut().get_mut();
    incoming.login = None;
    incoming.stream.set_read_timeout(Some(READ_TIMEOUT))
}

struct Wire {
    reader: Reader,
    writer: CipherWriter<TcpStream>,
    codec: FrameCodec,
}

impl Wire {
    fn new(stream: &TcpStream, until: Instant, stop: Arc<AtomicBool>) -> std::io::Result<Self> {
        stream.set_nonblocking(false)?;
        stream.set_nodelay(true)?;
        stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
        let incoming = Incoming {
            stream: stream.try_clone()?,
            login: Some((until, stop)),
        };
        Ok(Self {
            reader: CipherReader::new(BufReader::new(incoming)),
            writer: CipherWriter::new(stream.try_clone()?),
            codec: FrameCodec::new(),
        })
    }

    fn read(&mut self) -> Result<Vec<u8>, LoginError> {
        Ok(self.codec.read_frame(&mut self.reader)?)
    }

    fn write(&mut self, packet: &impl Packet) -> Result<(), LoginError> {
        self.codec
            .write_frame(&mut self.writer, &packet.encode()?)?;
        Ok(self.writer.flush()?)
    }
}

/// Lets guests in. It holds no part of the world, so a login that still runs does not keep the world
/// from closing.
pub(super) struct Gate {
    entry: Entry,
    world: OpenWorld,
    key: HostKey,
    /// The first guest who gets in sees to it that the host has its skin.
    owner_dressed: OnceLock<()>,
    logins: Arc<Logins>,
    players: Arc<AtomicUsize>,
    max_players: usize,
    stop: Arc<AtomicBool>,
}

impl Gate {
    /// Makes the key of this world, which takes a moment.
    pub(super) fn new(
        entry: Entry,
        world: OpenWorld,
        max_players: usize,
        stop: Arc<AtomicBool>,
    ) -> Result<Self, mako_protocol::Error> {
        Ok(Self {
            entry,
            world,
            key: HostKey::generate()?,
            owner_dressed: OnceLock::new(),
            logins: Arc::default(),
            players: Arc::default(),
            max_players,
            stop,
        })
    }

    pub(super) fn admit(self: &Arc<Self>, stream: TcpStream, address: IpAddr) {
        let Some(slot) = self.logins.take(address) else {
            let _ = stream.shutdown(Shutdown::Both);
            return;
        };
        let gate = self.clone();
        let spawned = std::thread::Builder::new()
            .name("mako-host-guest".into())
            .spawn(move || {
                if let Err(error) = gate.welcome(&stream, slot) {
                    log::info!("a guest did not get in: {error}");
                }
                let _ = stream.shutdown(Shutdown::Both);
            });
        if let Err(error) = spawned {
            log::warn!("cannot let a guest in: {error}");
        }
    }

    /// The whole visit of a guest, from its first packet to its last. Who only asks for the server
    /// list has as long as a login.
    fn welcome(&self, stream: &TcpStream, slot: LoginSlot) -> Result<(), LoginError> {
        let mut wire = Wire::new(stream, Instant::now() + LOGIN_TIME, self.stop.clone())?;
        let first = wire.read()?;
        if Handshake::decode(&first)?.next_state == NextState::Status {
            let connection = self.entry.connect(Some((self.world.guests, None)))?;
            return self.pass_on(wire, stream, connection, vec![first], None);
        }
        let guest = match self.log_in(&mut wire, &first) {
            Ok(guest) => guest,
            Err(error) => {
                if let Some(reason) = error.reason() {
                    let _ = wire.write(&LoginDisconnect {
                        reason: reason.to_string(),
                    });
                }
                return Err(error);
            }
        };
        self.owner_dressed
            .get_or_init(|| self.entry.dress_owner((self.world.skin)()));
        let start = LoginStart {
            name: guest.name.clone(),
            uuid: guest.uuid,
        };
        let connection = self.entry.connect(Some((self.world.guests, Some(guest))))?;
        self.pass_on(
            wire,
            stream,
            connection,
            vec![first, start.encode()?],
            Some(slot),
        )
    }

    /// The login up to the point where it is clear who the guest is.
    fn log_in(&self, wire: &mut Wire, first: &[u8]) -> Result<Guest, LoginError> {
        if Handshake::decode(first)?.protocol_version != PROTOCOL {
            return Err(LoginError::Version);
        }
        let name = LoginStart::decode(&wire.read()?)?.name;
        if !valid(&name) {
            return Err(LoginError::Name);
        }
        if name.eq_ignore_ascii_case(&self.world.owner) {
            return Err(LoginError::Refused(NAME_TAKEN));
        }
        let token = verify_token()?;
        wire.write(&EncryptionRequest {
            server_id: String::new(),
            public_key: self.key.public().to_vec(),
            verify_token: token.to_vec(),
            should_authenticate: true,
        })?;
        let answer = EncryptionResponse::decode(&wire.read()?)?;
        let secret = self.key.open_response(&answer, &token)?;
        wire.reader.enable(&secret);
        wire.writer.enable(&secret);

        let account = (self.world.ask)(&name, &server_hash("", &secret, self.key.public()));
        if self.stop.load(Ordering::Relaxed) {
            return Err(ServerError::Disconnected.into());
        }
        let place =
            Place::take(&self.players, self.max_players).ok_or(LoginError::Refused(SERVER_FULL))?;
        wire.write(&SetCompression {
            threshold: COMPRESSION,
        })?;
        wire.codec.set_compression(COMPRESSION);
        let guest = Guest {
            _place: Some(place),
            ..Guest::new(name, account)
        };
        let known = if guest.has_account { "with" } else { "without" };
        log::info!("{} joins {known} an account", guest.name);
        Ok(guest)
    }

    /// Hands packets on in both directions until one side ends it. `begun` is what the guest has
    /// already said.
    fn pass_on(
        &self,
        wire: Wire,
        stream: &TcpStream,
        connection: LocalConnection,
        begun: Vec<Vec<u8>>,
        login: Option<LoginSlot>,
    ) -> Result<(), LoginError> {
        let Wire {
            mut reader,
            writer,
            codec,
        } = wire;
        let connection = Arc::new(connection);
        let done = Arc::new(AtomicBool::new(false));
        let (from_world, writer_done, stop) = (connection.clone(), done.clone(), self.stop.clone());
        let closing = stream.try_clone()?;
        let (writing, written) = std::sync::mpsc::channel::<()>();
        std::thread::Builder::new()
            .name("mako-host-write".into())
            .spawn(move || {
                let _writing = writing;
                write_all(writer, codec, &from_world, &writer_done, &stop);
                let _ = closing.shutdown(Shutdown::Both);
            })?;
        let read = || -> Result<(), LoginError> {
            for packet in begun {
                connection.send(packet)?;
            }
            // The login ends when the guest says that it is in.
            if let Some(slot) = login {
                connection.send(codec.read_frame(&mut reader)?)?;
                login_is_over(&mut reader)?;
                drop(slot);
            }
            Ok(read_all(&mut reader, codec, &connection)?)
        };
        let result = read();
        if matches!(result, Err(LoginError::Server(_))) {
            // The writer ends by itself behind the last packet.
            let _ = written.recv_timeout(LAST_WORDS);
        }
        done.store(true, Ordering::Relaxed);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v774::{FlatBlocks, LocalServer, PlayerMode, ServerConfig};

    /// Also when the world has let go of it before its thread handed on the first packet.
    #[test]
    fn a_refused_guest_is_told_why() {
        let server = LocalServer::spawn(ServerConfig::default(), FlatBlocks::default()).unwrap();
        let login = Handshake {
            protocol_version: PROTOCOL,
            server_address: "localhost".into(),
            server_port: 25565,
            next_state: NextState::Login,
        };
        let start = LoginStart {
            name: "Owner".into(),
            uuid: 7,
        };
        let begun = vec![login.encode().unwrap(), start.encode().unwrap()];
        let owner = server.connect().unwrap();
        for packet in begun.clone() {
            owner.send(packet).unwrap();
        }
        let guests = Guests {
            mode: PlayerMode::Survival,
            commands: false,
        };
        let world = OpenWorld {
            owner: "Owner".into(),
            motd: String::new(),
            guests,
            ask: Arc::new(|_, _| None),
            skin: Arc::new(Vec::new),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let gate = Gate::new(server.entry(), world, 7, stop.clone()).unwrap();
        let guest = Guest::new("Owner".into(), None);
        let connection = gate.entry.connect(Some((guests, Some(guest)))).unwrap();
        while connection.send(Vec::new()).is_ok() {}

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (stream, _) = listener.accept().unwrap();
        let wire = Wire::new(&stream, Instant::now() + LOGIN_TIME, stop).unwrap();
        assert!(
            gate.pass_on(wire, &stream, connection, begun, None)
                .is_err()
        );
        let _ = stream.shutdown(Shutdown::Both);
        let last = FrameCodec::new().read_frame(&mut client).unwrap();
        let reason = LoginDisconnect::decode(&last).unwrap().reason;
        assert!(reason.contains(NAME_TAKEN), "{reason}");
    }

    #[test]
    fn a_guest_has_the_file_of_its_account_or_one_of_its_name() {
        let account = |uuid| Account {
            uuid,
            properties: Vec::new(),
        };
        let file = |name: &str, account, owner| Guest::new(name.into(), account).file(owner);
        assert_eq!(file("Friend", Some(account(5)), Some(7)), 5);
        assert_eq!(file("Other", Some(account(5)), None), 5);
        let files = [
            5,
            offline_uuid("Friend"),
            file("Friend", None, Some(7)),
            file("friend", None, Some(7)),
            file("Friend", Some(account(7)), Some(7)),
            file("Friend", Some(account(8)), Some(8)),
        ];
        let different: std::collections::HashSet<u128> = files.into_iter().collect();
        assert_eq!(different.len(), files.len());
    }

    /// `traces/1.21.11-lan-guests`: these characters get in and no others.
    #[test]
    fn a_name_is_visible_ascii() {
        for name in ["", "!\"#$%&'()*+,-./", ":;<=>?@[\\]^`{|}~", "Guest_1"] {
            assert!(valid(name), "{name}");
        }
        for name in [
            "Bob B",
            "B\u{f6}b",
            "Bob\u{7f}",
            "Bob\tB",
            "\u{a7}aBob",
            "a\nb",
        ] {
            assert!(!valid(name), "{name:?}");
        }
    }

    #[test]
    fn logins_are_counted_for_each_address_and_together() {
        let logins = Arc::new(Logins::default());
        let address = |last: u8| IpAddr::from([10, 0, 0, last]);
        let mut open: Vec<LoginSlot> = (0..MAX_LOGINS_PER_ADDRESS)
            .map(|_| logins.take(address(1)).unwrap())
            .collect();
        assert!(logins.take(address(1)).is_none());
        for last in 2..=MAX_LOGINS as u8 {
            open.extend(logins.take(address(last)));
        }
        assert_eq!(open.len(), MAX_LOGINS);
        assert!(logins.take(address(200)).is_none());
        open.clear();
        assert!(logins.0.lock().unwrap().is_empty());
        assert!(logins.take(address(1)).is_some());
    }
}
