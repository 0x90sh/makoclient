//! Store, cosmetics, capes, coins: the owned and equipped items, their sync with the account
//! backend and the cape cloth. Kept apart from the shell so that a menu edit does not recompile it.

#![allow(clippy::new_without_default, clippy::len_without_is_empty)]

// Paths such as `crate::widgets::X` keep working inside this crate.
pub use mako_client_base::{brand, owner_badge, profile_chip, widgets};

pub mod cape_cloth;
pub mod coin_toast;
pub mod coins;
pub mod cosmetics;
pub mod cosmetics_sync;
pub mod model_cosmetics;
pub mod store;
pub mod unlocks;
