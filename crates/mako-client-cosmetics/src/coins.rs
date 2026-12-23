use std::sync::{Mutex, MutexGuard, PoisonError};

use mako_auth::CoinStatus;

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Buy {
    Idle,
    Requested(String),
    Sending(String),
    Done { item: String, balance: u64 },
    NotEnough { price: u64, balance: u64 },
    Owned,
    NotForSale,
    Failed(&'static str),
}

/// Why no balance is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    SignedOut,
    Loading,
    Unreachable,
}

struct State {
    signed_in: bool,
    unreachable: bool,
    balance: Option<u64>,
    status: Option<CoinStatus>,
    buy: Buy,
    toast: Option<String>,
}

static STATE: Mutex<State> = Mutex::new(State {
    signed_in: false,
    unreachable: false,
    balance: None,
    status: None,
    buy: Buy::Idle,
    toast: None,
});

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn balance() -> Option<u64> {
    state().balance
}

#[allow(dead_code)]
pub fn status() -> Option<CoinStatus> {
    state().status.clone()
}

#[allow(dead_code)]
pub fn buy_state() -> Buy {
    state().buy.clone()
}

pub fn missing() -> Missing {
    state().missing()
}

pub fn set_signed_in() {
    state().signed_in = true;
}

pub fn set_unreachable() {
    state().unreachable = true;
}

impl State {
    fn missing(&self) -> Missing {
        match (self.signed_in, self.unreachable) {
            (false, _) => Missing::SignedOut,
            (true, false) => Missing::Loading,
            (true, true) => Missing::Unreachable,
        }
    }

    fn request(&mut self, item: &str) -> bool {
        if item.is_empty() || matches!(self.buy, Buy::Requested(_) | Buy::Sending(_)) {
            return false;
        }
        self.buy = Buy::Requested(item.to_string());
        true
    }

    fn clear(&mut self) {
        if !matches!(self.buy, Buy::Requested(_) | Buy::Sending(_)) {
            self.buy = Buy::Idle;
        }
    }

    fn take(&mut self) -> Option<String> {
        let Buy::Requested(item) = &self.buy else {
            return None;
        };
        let item = item.clone();
        self.buy = Buy::Sending(item.clone());
        Some(item)
    }
}

#[allow(dead_code)]
pub fn request_buy(item: &str) -> bool {
    state().request(item)
}

#[allow(dead_code)]
pub fn clear_buy() {
    state().clear();
}

pub fn take_buy() -> Option<String> {
    state().take()
}

pub fn reset() {
    let mut state = state();
    state.signed_in = false;
    state.unreachable = false;
    state.balance = None;
    state.status = None;
    state.buy = Buy::Idle;
    state.toast = None;
}

pub fn set_buy(buy: Buy) {
    state().buy = buy;
}

pub fn set_balance(balance: u64) {
    state().balance = Some(balance);
}

pub fn set_status(status: CoinStatus) {
    let mut state = state();
    state.balance = Some(status.balance);
    state.status = Some(status);
}

pub fn push_toast(text: String) {
    state().toast = Some(text);
}

pub fn take_toast() -> Option<String> {
    state().toast.take()
}

pub fn daily_toast(coins: u64, streak: u32) -> String {
    format!("+{coins} coins, daily reward, day {streak}")
}

pub fn play_toast(coins: u64) -> String {
    format!("+{coins} coins for playing")
}

pub fn code_toast(coins: u64) -> String {
    format!("+{coins} coins from your code")
}

pub fn label(balance: u64) -> String {
    let digits = balance.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_group_thousands() {
        assert_eq!(label(0), "0");
        assert_eq!(label(999), "999");
        assert_eq!(label(1000), "1,000");
        assert_eq!(label(1_234_567), "1,234,567");
    }

    #[test]
    fn toasts_are_short_and_plain() {
        assert_eq!(daily_toast(25, 3), "+25 coins, daily reward, day 3");
        assert_eq!(play_toast(10), "+10 coins for playing");
        assert_eq!(code_toast(100), "+100 coins from your code");
    }

    #[test]
    fn a_signed_in_player_is_never_told_to_sign_in() {
        let mut state = State {
            signed_in: false,
            unreachable: false,
            balance: None,
            status: None,
            buy: Buy::Idle,
            toast: None,
        };
        assert_eq!(state.missing(), Missing::SignedOut);
        state.signed_in = true;
        assert_eq!(state.missing(), Missing::Loading);
        state.unreachable = true;
        assert_eq!(state.missing(), Missing::Unreachable);
    }

    #[test]
    fn a_buy_goes_through_requested_and_sending_once() {
        let mut state = State {
            signed_in: false,
            unreachable: false,
            balance: None,
            status: None,
            buy: Buy::Idle,
            toast: None,
        };
        assert!(!state.request(""));
        assert!(state.request("some_cape"));
        assert!(!state.request("other"));
        assert_eq!(state.buy, Buy::Requested("some_cape".into()));
        assert_eq!(state.take().as_deref(), Some("some_cape"));
        assert_eq!(state.take(), None);
        assert_eq!(state.buy, Buy::Sending("some_cape".into()));
        state.clear();
        assert_eq!(state.buy, Buy::Sending("some_cape".into()));
        state.buy = Buy::Owned;
        state.clear();
        assert_eq!(state.buy, Buy::Idle);
    }
}
