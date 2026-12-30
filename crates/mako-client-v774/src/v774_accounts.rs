//! Asks Mojang which account a guest of the player's open world has.

use std::sync::{Arc, OnceLock};

use mako_auth::{Auth, Endpoints};
use mako_integrated_server::v774::{Account, AskAccount};

/// The question for the guests of one world. The `accounts` are not Mojang's only in tests.
pub fn ask_at(accounts: Endpoints) -> Arc<AskAccount> {
    // Made with the first guest and on its thread, because it takes a moment.
    let auth = OnceLock::new();
    Arc::new(move |name, server_hash| {
        let auth = auth.get_or_init(|| Auth::new(accounts.clone()));
        let answer = auth
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|auth| auth.who_joined(name, server_hash));
        match answer {
            Ok(player) => player.map(|player| Account {
                uuid: player.uuid,
                properties: player.properties,
            }),
            Err(error) => {
                log::warn!("cannot ask for the account of the guest {name}: {error}");
                None
            }
        }
    })
}
