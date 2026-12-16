//! Which players are the Mako owner. The account server says so in its public lookup, and the tab list
//! draws the badge of these players in its own colour.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

static OWNERS: Mutex<Vec<u128>> = Mutex::new(Vec::new());
static CHANGED: AtomicU64 = AtomicU64::new(0);
static BADGE_GENERATIONS: AtomicU64 = AtomicU64::new(0);

/// A counter shared by the owner badges and the cape sync, so a change in either redraws names.
pub fn next_badge_generation() -> u64 {
    BADGE_GENERATIONS.fetch_add(1, Ordering::Relaxed) + 1
}

/// The most owners ever kept; there is one real owner, so this only bounds a bad answer.
const MAX_OWNERS: usize = 8;

pub fn is_owner(uuid: u128) -> bool {
    OWNERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(&uuid)
}

/// The badge generation of the last change, so the tab list is rebuilt.
pub fn generation() -> u64 {
    CHANGED.load(Ordering::Relaxed)
}

/// `asked` players were looked up and `found` says which of them are owners.
pub fn remember(asked: &[u128], found: &[(u128, bool)]) {
    let mut owners = OWNERS.lock().unwrap_or_else(PoisonError::into_inner);
    let before = owners.clone();
    owners.retain(|uuid| !asked.contains(uuid));
    for &(uuid, owner) in found {
        if owner && asked.contains(&uuid) && owners.len() < MAX_OWNERS && !owners.contains(&uuid) {
            owners.push(uuid);
        }
    }
    if *owners != before {
        CHANGED.store(next_badge_generation(), Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_looked_up_owners_are_remembered_and_dropped_again() {
        let (a, b) = (0xa001_u128, 0xa002_u128);
        remember(&[a, b], &[(a, true), (b, false)]);
        assert!(is_owner(a) && !is_owner(b));
        let seen = generation();
        remember(&[a], &[(a, true)]);
        assert_eq!(generation(), seen);
        remember(&[a], &[(a, false)]);
        assert!(!is_owner(a));
        assert!(generation() > seen);
    }

    #[test]
    fn an_owner_answer_for_a_player_nobody_asked_about_is_ignored() {
        remember(&[0xb001], &[(0xb002, true)]);
        assert!(!is_owner(0xb002));
    }
}
