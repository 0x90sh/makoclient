//! The Discord section of Settings: links the signed-in Minecraft account to a Discord account.
//!
//! The player starts here, allows it on Discord in the browser and comes back. The rules live on the Mako account
//! server. Requests run on worker threads.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Result, bail};
use mako_auth::{DiscordStatus, Endpoints};
use mako_launcher_core::account::{Accounts, DEV_BUILD};
use mako_launcher_core::discord::DiscordLink;
use slint::{ComponentHandle, Weak};

use crate::launcher::{self, Handle};
use crate::ui::{AppWindow, DiscordState, DiscordStep};

struct Controller {
    accounts: Arc<Accounts>,
    link: DiscordLink,
    window: Weak<AppWindow>,
    latest: AtomicU64,
}

/// A Dev build can test linking against an account server on this computer. Only a port can be set, so the login
/// cannot be sent anywhere else.
fn endpoints() -> Endpoints {
    let port = std::env::var("MAKO_DEV_ACCOUNT_PORT")
        .ok()
        .filter(|_| DEV_BUILD)
        .and_then(|port| port.parse::<u16>().ok());
    match port {
        Some(port) => Endpoints {
            backend: format!("http://127.0.0.1:{port}"),
            ..Endpoints::default()
        },
        None => Endpoints::default(),
    }
}

pub fn attach(app: &AppWindow, handle: &Handle) {
    let Ok(accounts) = launcher::lock(handle).map(|launcher| launcher.accounts()) else {
        return;
    };
    let controller = Arc::new(Controller {
        link: DiscordLink::new(accounts.clone(), endpoints()),
        accounts,
        window: app.as_weak(),
        latest: AtomicU64::new(0),
    });
    let state = app.global::<DiscordState>();
    state.on_refresh({
        let controller = controller.clone();
        move || controller.run(None, DiscordStep::Problem, |link, _| link.status())
    });
    state.on_connect({
        let controller = controller.clone();
        move || {
            controller.run(
                Some(DiscordStep::Browser),
                DiscordStep::Start,
                |link, cancelled| link.connect(cancelled),
            );
        }
    });
    state.on_cancel({
        let controller = controller.clone();
        move || {
            controller.latest.fetch_add(1, Ordering::SeqCst);
            if let Some(app) = controller.window.upgrade() {
                let state = app.global::<DiscordState>();
                state.set_busy(false);
                state.set_step(DiscordStep::Start);
            }
        }
    });
    state.on_unlink(move || {
        controller.run(None, DiscordStep::Linked, |link, _| {
            link.unlink()?;
            link.status()
        });
    });
}

impl Controller {
    /// Runs one request. A newer one or Cancel ends it and hides its answer. `failed` is the step an error goes
    /// back to.
    fn run(
        self: &Arc<Self>,
        during: Option<DiscordStep>,
        failed: DiscordStep,
        request: impl FnOnce(&DiscordLink, &dyn Fn() -> bool) -> Result<DiscordStatus, String>
        + Send
        + 'static,
    ) {
        let round = self.latest.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(app) = self.window.upgrade() {
            let state = app.global::<DiscordState>();
            let player = self.accounts.active_player();
            state.set_minecraft_name(player.map(|(_, name)| name).unwrap_or_default().into());
            state.set_busy(true);
            state.set_error("".into());
            if let Some(step) = during {
                state.set_step(step);
            }
        }
        let controller = self.clone();
        std::thread::spawn(move || {
            let old = || controller.latest.load(Ordering::SeqCst) != round;
            let answer = request(&controller.link, &old);
            let window = controller.window.clone();
            let _ = window.upgrade_in_event_loop(move |app| {
                if controller.latest.load(Ordering::SeqCst) != round {
                    return;
                }
                show(&app, answer, failed);
                if during.is_some() {
                    super::show_window(&app);
                }
            });
        });
    }
}

fn show(app: &AppWindow, answer: Result<DiscordStatus, String>, failed: DiscordStep) {
    let state = app.global::<DiscordState>();
    state.set_busy(false);
    state.set_step(match answer {
        Ok(status) => match status.linked {
            Some(user) => {
                state.set_discord_name(user.name.into());
                DiscordStep::Linked
            }
            None => DiscordStep::Start,
        },
        Err(error) => {
            state.set_error(error.into());
            failed
        }
    });
}

/// Puts the section into a fixed state for the screenshot mode.
pub fn fixture(app: &AppWindow, name: &str) -> Result<()> {
    let state = app.global::<DiscordState>();
    state.set_discord_name("steve.plays".into());
    state.set_minecraft_name("Steve_2011".into());
    state.set_step(match name {
        "discord" => DiscordStep::Start,
        "discord-error" => {
            state.set_error(mako_auth::LinkError::Declined.to_string().into());
            DiscordStep::Start
        }
        "discord-browser" => DiscordStep::Browser,
        "discord-linked" => DiscordStep::Linked,
        "discord-problem" => {
            state.set_error(mako_auth::LinkError::Unavailable.to_string().into());
            DiscordStep::Problem
        }
        other => bail!("unknown Discord state {other}"),
    });
    Ok(())
}
