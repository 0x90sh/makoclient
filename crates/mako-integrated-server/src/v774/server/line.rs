//! What waits between a guest's connection and the server. The guest decides how fast it sends and
//! reads, so its packets and what it leaves unread have an end. The owner's have none.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, bounded};

use crate::error::ServerError;

/// The queue of a guest's packets: each takes a place, and one more for every 4 KiB of it.
const PLACES: usize = 1024;
const PLACE_BYTES: usize = 4096;
/// How much of a tick the packets of one guest may take; the others wait for the next tick.
const TIME_IN_A_TICK: Duration = Duration::from_millis(3);
/// A packet can take longer than that. The ticks after it make up for it, but only a few: the server
/// itself can be slow for a moment, which is no fault of the guest.
const MOST_SPENT: Duration = Duration::from_millis(18);
/// A guest that leaves this much unread is let go.
const MAX_UNREAD: usize = 64 * 1024 * 1024;
/// With this much unread, a guest gets no further chunks for now.
const BEHIND: usize = 4 * 1024 * 1024;
/// What a payload takes besides its bytes.
const PAYLOAD_COST: usize = 64;

fn places(bytes: usize) -> usize {
    1 + bytes / PLACE_BYTES
}

fn cost(payload: &[u8]) -> usize {
    payload.len() + PAYLOAD_COST
}

/// The guest's side of its queue to the server.
pub(super) struct Entrance(Sender<()>);

impl Entrance {
    /// Waits until the server has room for a packet of this size.
    pub(super) fn wait(&self, bytes: usize) -> Result<(), ServerError> {
        for _ in 0..places(bytes) {
            self.0.send(()).map_err(|_| ServerError::Disconnected)?;
        }
        Ok(())
    }
}

/// The server's side: the packets of a guest that are still to be read.
pub(super) struct Queue {
    places: Receiver<()>,
    packets: VecDeque<Vec<u8>>,
    spent: Duration,
}

pub(super) fn queue() -> (Entrance, Queue) {
    let (entrance, places) = bounded(PLACES);
    let queue = Queue {
        places,
        packets: VecDeque::new(),
        spent: Duration::ZERO,
    };
    (Entrance(entrance), queue)
}

impl Queue {
    pub(super) fn push(&mut self, payload: Vec<u8>) {
        self.packets.push_back(payload);
    }

    /// The next packet, unless this guest had its share of the tick.
    pub(super) fn take_next(&mut self) -> Option<Vec<u8>> {
        if self.spent >= TIME_IN_A_TICK {
            return None;
        }
        let payload = self.packets.pop_front()?;
        for _ in 0..places(payload.len()) {
            let _ = self.places.try_recv();
        }
        Some(payload)
    }

    pub(super) fn spend(&mut self, time: Duration) {
        self.spent = (self.spent + time).min(MOST_SPENT);
    }

    pub(super) fn next_tick(&mut self) {
        self.spent = self.spent.saturating_sub(TIME_IN_A_TICK);
    }

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.packets.is_empty()
    }
}

/// What the server sends to a player.
pub(super) struct Outlet {
    tx: Sender<Vec<u8>>,
    unread: Option<Arc<AtomicUsize>>,
    overrun: AtomicBool,
}

impl Outlet {
    pub(super) fn new(tx: Sender<Vec<u8>>, unread: Option<Arc<AtomicUsize>>) -> Self {
        Self {
            tx,
            unread,
            overrun: AtomicBool::new(false),
        }
    }

    pub(super) fn send(&self, payload: Vec<u8>) -> Result<(), ServerError> {
        if let Some(unread) = &self.unread {
            let cost = cost(&payload);
            if self.overrun() || unread.fetch_add(cost, Ordering::Relaxed) + cost > MAX_UNREAD {
                self.overrun.store(true, Ordering::Relaxed);
                return Err(ServerError::Disconnected);
            }
        }
        self.tx.send(payload).map_err(|_| ServerError::Disconnected)
    }

    /// Whether the guest left so much unread that it has to go.
    pub(super) fn overrun(&self) -> bool {
        self.overrun.load(Ordering::Relaxed)
    }

    pub(super) fn is_behind(&self) -> bool {
        self.unread
            .as_ref()
            .is_some_and(|unread| unread.load(Ordering::Relaxed) > BEHIND)
    }
}

/// Counts a payload that the guest's connection took out of the queue.
pub(super) fn taken(unread: &AtomicUsize, payload: &[u8]) {
    unread.fetch_sub(cost(payload), Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_queue_makes_the_guest_wait_and_opens_again() {
        let (entrance, mut queue) = queue();
        let large = 2 * 1024 * 1024;
        assert!(places(large) <= PLACES, "the largest frame fits");
        entrance.wait(large).unwrap();
        queue.push(vec![0; large]);
        let sender = std::thread::spawn(move || {
            entrance.wait(large)?;
            entrance.wait(large)
        });
        std::thread::sleep(Duration::from_millis(50));
        assert!(!sender.is_finished());
        assert_eq!(queue.places.len(), PLACES, "no more than 4 MiB wait");
        assert!(queue.take_next().is_some());
        queue.push(vec![0; large]);
        std::thread::sleep(Duration::from_millis(50));
        assert!(!sender.is_finished());
        drop(queue);
        assert!(sender.join().unwrap().is_err(), "a guest that is gone");
    }

    #[test]
    fn a_guest_gets_its_share_of_a_tick() {
        let (entrance, mut queue) = queue();
        for _ in 0..3 {
            entrance.wait(1).unwrap();
            queue.push(vec![0]);
        }
        assert!(queue.take_next().is_some());
        queue.spend(TIME_IN_A_TICK);
        assert!(queue.take_next().is_none());
        queue.next_tick();
        assert!(queue.take_next().is_some() && queue.take_next().is_some());
        assert!(queue.take_next().is_none() && queue.places.is_empty());
    }

    #[test]
    fn a_slow_packet_costs_the_guest_the_ticks_after_it() {
        let ticks_after = |time: Duration| {
            let (_entrance, mut queue) = queue();
            queue.push(vec![0]);
            queue.spend(time);
            (1..)
                .find(|_| {
                    queue.next_tick();
                    queue.take_next().is_some()
                })
                .unwrap()
        };
        assert_eq!(ticks_after(TIME_IN_A_TICK), 1);
        assert_eq!(ticks_after(3 * TIME_IN_A_TICK), 3);
        assert_eq!(ticks_after(Duration::from_secs(60)), 6);
    }

    #[test]
    fn a_guest_that_reads_nothing_is_let_go() {
        let (tx, rx) = crossbeam_channel::unbounded();
        let unread = Arc::new(AtomicUsize::new(0));
        let outlet = Outlet::new(tx, Some(unread.clone()));
        let payload = vec![0; 1024 * 1024];
        let sent = (0..100)
            .take_while(|_| outlet.send(payload.clone()).is_ok())
            .count();
        assert_eq!(sent, 63);
        assert!(outlet.overrun() && outlet.is_behind());
        for payload in rx.try_iter() {
            taken(&unread, &payload);
        }
        assert!(outlet.send(Vec::new()).is_err(), "it does not come back");
    }
}
