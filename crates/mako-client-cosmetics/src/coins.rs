use std::sync::{Mutex, MutexGuard, PoisonError};

use mako_auth::CoinStatus;

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Buy {
    Idle,
    /// The item and the price the player was shown.
    Requested(String, u32),
    Sending(String),
    Done {
        item: String,
        balance: u64,
    },
    NotEnough {
        price: u64,
        balance: u64,
    },
    PriceChanged {
        item: String,
        price: u32,
    },
    Owned,
    NotForSale,
    Failed(&'static str),
}

/// Coins the player just got, for the notice on the title screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Earned {
    pub coins: u64,
    pub why: String,
}

impl Earned {
    pub fn daily(coins: u64, streak: u32) -> Self {
        let why = format!("Daily reward, day {streak}");
        Self { coins, why }
    }

    pub fn play(coins: u64) -> Self {
        let why = "For playing".to_string();
        Self { coins, why }
    }

    pub fn code(coins: u64) -> Self {
        let why = "From your code".to_string();
        Self { coins, why }
    }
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
    /// The prices that are no longer those of the catalog, which is read once at the start.
    prices: Vec<(String, u32)>,
    toast: Option<Earned>,
}

static STATE: Mutex<State> = Mutex::new(State {
    signed_in: false,
    unreachable: false,
    balance: None,
    status: None,
    buy: Buy::Idle,
    prices: Vec::new(),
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

    fn request(&mut self, item: &str, price: u32) -> bool {
        if item.is_empty() || matches!(self.buy, Buy::Requested(..) | Buy::Sending(_)) {
            return false;
        }
        self.buy = Buy::Requested(item.to_string(), price);
        true
    }

    fn answer(&mut self, buy: Buy) {
        if let Buy::PriceChanged { item, price } = &buy {
            self.prices.retain(|(known, _)| known != item);
            self.prices.push((item.clone(), *price));
        }
        self.buy = buy;
    }

    fn price_of(&self, item: &str, listed: u32) -> u32 {
        let known = self.prices.iter().find(|(known, _)| known == item);
        known.map_or(listed, |&(_, price)| price)
    }

    fn clear(&mut self) {
        if !matches!(self.buy, Buy::Requested(..) | Buy::Sending(_)) {
            self.buy = Buy::Idle;
        }
    }

    fn take(&mut self) -> Option<(String, u32)> {
        let Buy::Requested(item, price) = &self.buy else {
            return None;
        };
        let (item, price) = (item.clone(), *price);
        self.buy = Buy::Sending(item.clone());
        Some((item, price))
    }
}

#[allow(dead_code)]
pub fn request_buy(item: &str, price: u32) -> bool {
    state().request(item, price)
}

/// What `item` costs now, when the catalog says `listed`.
pub fn price_of(item: &str, listed: u32) -> u32 {
    state().price_of(item, listed)
}

#[allow(dead_code)]
pub fn clear_buy() {
    state().clear();
}

pub fn take_buy() -> Option<(String, u32)> {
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
    state().answer(buy);
}

pub fn set_balance(balance: u64) {
    state().balance = Some(balance);
}

pub fn set_status(status: CoinStatus) {
    let mut state = state();
    state.balance = Some(status.balance);
    state.status = Some(status);
}

pub fn push_toast(earned: Earned) {
    state().toast = Some(earned);
}

pub fn take_toast() -> Option<Earned> {
    state().toast.take()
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
    fn a_notice_says_what_the_coins_are_for() {
        assert_eq!(Earned::daily(25, 3).why, "Daily reward, day 3");
        assert_eq!(Earned::play(10).why, "For playing");
        assert_eq!(Earned::code(100).why, "From your code");
    }

    #[test]
    fn a_signed_in_player_is_never_told_to_sign_in() {
        let mut state = State {
            signed_in: false,
            unreachable: false,
            balance: None,
            status: None,
            buy: Buy::Idle,
            prices: Vec::new(),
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
            prices: Vec::new(),
            toast: None,
        };
        assert!(!state.request("", 5));
        assert!(state.request("some_cape", 500));
        assert!(!state.request("other", 5));
        assert_eq!(state.buy, Buy::Requested("some_cape".into(), 500));
        assert_eq!(state.take(), Some(("some_cape".into(), 500)));
        assert_eq!(state.take(), None);
        assert_eq!(state.buy, Buy::Sending("some_cape".into()));
        state.clear();
        assert_eq!(state.buy, Buy::Sending("some_cape".into()));
        state.buy = Buy::Owned;
        state.clear();
        assert_eq!(state.buy, Buy::Idle);

        for price in [700, 600] {
            state.answer(Buy::PriceChanged {
                item: "some_cape".into(),
                price,
            });
        }
        state.clear();
        assert_eq!(state.price_of("some_cape", 500), 600);
        assert_eq!(state.price_of("other", 500), 500);
        assert_eq!(state.prices.len(), 1);
    }
}
