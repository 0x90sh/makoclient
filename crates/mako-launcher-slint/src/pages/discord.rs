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
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, Weak};

use crate::launcher::{self, Handle};
use crate::ui::{AppWindow, DiscordState, DiscordStep};

struct Controller {
    launcher: Handle,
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
        launcher: handle.clone(),
        link: DiscordLink::new(accounts.clone(), endpoints()),
        accounts,
        window: app.as_weak(),
        latest: AtomicU64::new(0),
    });
    let state = app.global::<DiscordState>();
    state.on_refresh({
        let controller = controller.clone();
        move || {
            if controller.accounts.active_player().is_some() {
                controller.run(None, DiscordStep::Problem, |link, _| link.status());
            } else {
                controller.stop(DiscordStep::SignIn);
            }
        }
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
        move || controller.stop(DiscordStep::Start)
    });
    state.on_unlink(move || {
        controller.run(None, DiscordStep::Linked, |link, _| {
            link.unlink()?;
            link.status()
        });
    });
}

impl Controller {
    /// Ends what is running, hides its answer and shows `step`.
    fn stop(&self, step: DiscordStep) {
        self.latest.fetch_add(1, Ordering::SeqCst);
        if let Some(app) = self.window.upgrade() {
            let state = app.global::<DiscordState>();
            state.set_busy(false);
            state.set_error("".into());
            state.set_step(step);
        }
    }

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
            let linked = matches!(&answer, Ok(status) if status.linked.is_some());
            controller.in_window(round, move |app| show(app, answer, failed));
            if during.is_some() && !old() {
                super::return_from_browser(&controller.window, &controller.launcher);
            }
            if linked && !old() {
                let pixels = controller.link.picture().ok().and_then(|png| decode(&png));
                controller.in_window(round, move |app| show_picture(app, pixels));
            }
        });
    }

    /// Changes the window, unless a newer request or Cancel came in between.
    fn in_window(self: &Arc<Self>, round: u64, change: impl FnOnce(&AppWindow) + Send + 'static) {
        let controller = self.clone();
        let _ = self.window.upgrade_in_event_loop(move |app| {
            if controller.latest.load(Ordering::SeqCst) == round {
                change(&app);
            }
        });
    }
}

/// Discord's pictures are 128 wide. Nothing much larger is worth the memory.
const MAX_PICTURE: u32 = 512;

fn decode(png: &[u8]) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let image = mako_assets::decode_png_limited(png, MAX_PICTURE).ok()?;
    Some(SharedPixelBuffer::clone_from_slice(
        &image.rgba,
        image.width,
        image.height,
    ))
}

fn show_picture(app: &AppWindow, pixels: Option<SharedPixelBuffer<Rgba8Pixel>>) {
    let state = app.global::<DiscordState>();
    state.set_has_picture(pixels.is_some());
    state.set_picture(pixels.map(Image::from_rgba8).unwrap_or_default());
}

fn show(app: &AppWindow, answer: Result<DiscordStatus, String>, failed: DiscordStep) {
    let state = app.global::<DiscordState>();
    state.set_busy(false);
    state.set_step(match answer {
        Ok(status) => match status.linked {
            Some(user) => {
                if state.get_discord_name() != user.name {
                    show_picture(app, None);
                }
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
        "discord-sign-in" => DiscordStep::SignIn,
        "discord-error" => {
            state.set_error(mako_auth::LinkError::Declined.to_string().into());
            DiscordStep::Start
        }
        "discord-browser" => DiscordStep::Browser,
        "discord-linked" => {
            let icon = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icon.png");
            show_picture(app, decode(&std::fs::read(icon)?));
            DiscordStep::Linked
        }
        "discord-problem" => {
            state.set_error(mako_auth::LinkError::Unavailable.to_string().into());
            DiscordStep::Problem
        }
        other => bail!("unknown Discord state {other}"),
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use mako_auth::DiscordUser;

    use super::*;

    fn linked(name: &str) -> Result<DiscordStatus, String> {
        let linked = Some(DiscordUser { name: name.into() });
        Ok(DiscordStatus { linked })
    }

    #[test]
    fn the_picture_belongs_to_the_linked_account() {
        let app = crate::intro_tests::Show::open("signed-in").app;
        let state = app.global::<DiscordState>();
        let picture = mako_assets::encode_png(&mako_assets::Image {
            width: 2,
            height: 1,
            rgba: vec![9; 8],
        })
        .unwrap();
        show(&app, linked("steve.plays"), DiscordStep::Problem);
        assert_eq!(state.get_step(), DiscordStep::Linked);
        assert!(!state.get_has_picture());
        show_picture(&app, decode(&picture));
        assert!(state.get_has_picture());
        show(&app, linked("steve.plays"), DiscordStep::Problem);
        assert!(state.get_has_picture(), "a refresh does not blink");
        show(&app, linked("alex"), DiscordStep::Problem);
        assert!(!state.get_has_picture());
        show_picture(&app, decode(b"not a picture"));
        assert!(!state.get_has_picture());
    }

    #[test]
    fn an_error_stays_until_the_next_try() {
        let app = crate::intro_tests::Show::open("signed-in").app;
        let state = app.global::<DiscordState>();
        show(&app, Err("No answer.".into()), DiscordStep::Start);
        assert_eq!(state.get_step(), DiscordStep::Start);
        assert_eq!(state.get_error(), "No answer.");
        assert!(!state.get_busy());
    }
}
