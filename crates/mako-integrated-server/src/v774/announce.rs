use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

pub const LAN_GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 2, 60);
pub const LAN_PORT: u16 = 4445;
const ANNOUNCE_EVERY: Duration = Duration::from_millis(1500);

pub struct LanAnnouncement {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl LanAnnouncement {
    pub fn start(motd: &str, port: u16) -> Option<Self> {
        Self::start_to(
            motd,
            port,
            SocketAddrV4::new(LAN_GROUP, LAN_PORT),
            ANNOUNCE_EVERY,
        )
    }

    fn start_to(motd: &str, port: u16, target: SocketAddrV4, every: Duration) -> Option<Self> {
        let packet = mako_protocol::lan::build(motd, port)?;
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        socket.set_multicast_loop_v4(true).ok()?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new()
            .name("mako-lan-announce".into())
            .spawn(move || {
                while !flag.load(Ordering::Relaxed) {
                    let _ = socket.send_to(&packet, target);
                    std::thread::sleep(every);
                }
            })
            .ok()?;
        Some(Self {
            stop,
            thread: Some(thread),
        })
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        drop(self.thread.take());
    }
}

impl Drop for LanAnnouncement {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_announcement_is_broadcast_until_stopped() {
        let listener = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener
            .set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        let target = SocketAddrV4::new(Ipv4Addr::LOCALHOST, listener.local_addr().unwrap().port());
        let mut announcer =
            LanAnnouncement::start_to("Test World", 25565, target, Duration::from_millis(20))
                .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut buf = [0u8; 1024];
        loop {
            match listener.recv_from(&mut buf) {
                Ok((len, _)) => {
                    let announcement = mako_protocol::lan::parse(&buf[..len]).unwrap();
                    assert_eq!(announcement.motd, "Test World");
                    assert_eq!(announcement.port, 25565);
                    break;
                }
                Err(_) if std::time::Instant::now() < deadline => continue,
                Err(error) => panic!("announcement not received: {error}"),
            }
        }
        announcer.stop();
    }

    #[test]
    fn a_zero_port_is_not_announced() {
        assert!(LanAnnouncement::start("Test World", 0).is_none());
    }
}
