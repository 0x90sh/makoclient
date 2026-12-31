pub mod awake;
mod consent;
mod discord;
mod import;
mod listing;
mod log;
mod mods;
mod packs;
mod play;
mod quick_setup;
mod servers;
mod settings;

use std::sync::Arc;

use slint::ComponentHandle;

use crate::appearance::Appearance;
use crate::launcher::Handle;
use crate::ui::ChangelogState;
use crate::{AppWindow, Page};

const ALL: [(&str, Page); 5] = [
    (play::NAME, Page::Play),
    (mods::NAME, Page::Mods),
    (packs::NAME, Page::Packs),
    (servers::NAME, Page::Servers),
    (settings::NAME, Page::Settings),
];

pub use play::closed_during_play;
pub use play::return_from_browser;
pub use play::show as show_window;
pub use play::show_env_badge;
pub use play::warm_sign_in;
pub use settings::Studio;

/// Connects the pages that talk to the launcher state. Call once, on the main thread, before the event loop starts.
pub fn attach(app: &AppWindow, launcher: Handle, appearance: Arc<Appearance>) {
    consent::attach(app, &launcher);
    play::attach(app, launcher.clone());
    log::attach(app, launcher.clone());
    mods::attach(app, launcher.clone());
    packs::attach(app, launcher.clone());
    servers::attach(app, launcher.clone());
    import::attach(app, launcher.clone());
    quick_setup::attach(app, launcher.clone());
    discord::attach(app, &launcher);
    let _ = settings::attach(app, launcher, appearance);
}

/// Connects only the Settings page, for the pop-out Theme Studio window (`--theme-studio`).
pub fn attach_studio(
    app: &AppWindow,
    launcher: Handle,
    appearance: Arc<Appearance>,
) -> settings::Studio {
    settings::attach(app, launcher, appearance)
}

/// The pop-out Theme Studio's preview is the launcher with sample pages: a signed-in Play page, mods, packs and
/// servers. Nothing behind those pages is connected in the studio's process (only Settings is, for the editor),
/// and the Settings page's own controls are turned off here, so a click in the preview launches, installs and
/// changes nothing.
pub fn studio_demo(app: &AppWindow) {
    for (result, what) in [
        (play::fixture(app, "idle"), "play"),
        (mods::fixture(app, "list"), "mods"),
        (packs::fixture(app, "list"), "packs"),
        (servers::fixture(app, "list"), "servers"),
    ] {
        if let Err(error) = result {
            eprintln!("The Theme Studio preview has no sample {what} page: {error}");
        }
    }
    crate::release_notes::fixture(app);
    settings::sandbox(app);
}

pub fn names() -> Vec<&'static str> {
    ALL.iter().map(|(name, _)| *name).collect()
}

pub fn init(app: &AppWindow) {
    play::init(app);
    servers::init(app);
    settings::init(app);
}

/// Puts a page into a fixed state for the screenshot mode.
pub fn fixture(app: &AppWindow, page: Page, state: &str) -> anyhow::Result<()> {
    // The update pill, its notices and the crash dialog are part of the window, not of a page.
    if let Some(result) = crate::updates::fixture(app, state) {
        return result;
    }
    if page == Page::Play && state != "no-notes" {
        crate::release_notes::fixture(app);
    }
    match page {
        Page::Play if state == "consent" => {
            play::fixture(app, "signed-in")?;
            consent::fixture(app);
            Ok(())
        }
        Page::Play if state == "log" => {
            play::fixture(app, "running")?;
            log::fixture(app);
            Ok(())
        }
        // One moment of the start animation, `intro-600` for example.
        Page::Play if state.starts_with("intro-") => {
            play::fixture(app, "signed-in")?;
            let moment = state.trim_start_matches("intro-").parse()?;
            let intro = app.global::<crate::ui::Intro>();
            intro.set_held(moment);
            intro.set_playing(true);
            Ok(())
        }
        Page::Play if state == "no-notes" => {
            crate::release_notes::fixture_empty(app);
            play::fixture(app, "signed-in")
        }
        // A picture theme with see-through cards (55 %), from the repository's peaks picture.
        Page::Play if state == "glass" => {
            play::fixture(app, "signed-in")?;
            let path = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../launcher/assets/peaks.png"
            );
            let bundle = settings::picture_theme(path)?;
            let mut loaded =
                crate::theme_art::from_bundle(&bundle, &crate::theme_art::PictureCache::default())
                    .ok_or_else(|| anyhow::anyhow!("the picture theme has no launcher look"))?;
            loaded.look.panel_alpha = 140;
            loaded.look.apply(app);
            crate::theme_art::apply(app, loaded);
            Ok(())
        }
        Page::Play if state == "light" || state == "changelog-light" => {
            play::fixture(app, "signed-in")?;
            light_fixture(app);
            app.global::<ChangelogState>()
                .set_open(state == "changelog-light");
            Ok(())
        }
        Page::Play if state == "changelog" => {
            play::fixture(app, "signed-in")?;
            app.global::<ChangelogState>().set_open(true);
            Ok(())
        }
        Page::Play if state.starts_with("import-") => import::fixture(app, state),
        Page::Play if state == "themed-parts" => {
            play::fixture(app, "signed-in")?;
            crate::theme_parts::fixture(app);
            Ok(())
        }
        Page::Play if state.starts_with("themed-") => {
            play::fixture(app, "signed-in")?;
            crate::theme_particles::fixture(app, state)
        }
        Page::Play if state.starts_with("quick-") => quick_setup::fixture(app, state),
        Page::Play => play::fixture(app, state),
        Page::Mods => mods::fixture(app, state),
        Page::Packs => packs::fixture(app, state),
        Page::Servers => servers::fixture(app, state),
        Page::Settings => settings::fixture(app, state),
    }
}

/// A light theme with its own accent, for `--light`, `--state light` and `changelog-light`: text and cards must stay
/// readable.
pub fn light_fixture(app: &AppWindow) {
    use mako_mods::{LauncherPalette, LauncherTheme};
    let theme = LauncherTheme {
        palette: LauncherPalette {
            bg: Some(0xf3efe8),
            surface: Some(0xfffdf9),
            surface_hover: Some(0xece6dc),
            text: Some(0x1f2328),
            text_dim: Some(0x6b6f76),
            accent: Some(0x8a4fd8),
            ..LauncherPalette::default()
        },
        ..LauncherTheme::default()
    };
    crate::appearance::Look::from_theme(&theme).apply(app);
    app.global::<crate::ui::Theme>().set_light(true);
}

/// Shows a theme made of one background picture, for `--background` in the screenshot mode.
pub fn show_picture(app: &AppWindow, path: &str) -> anyhow::Result<()> {
    let bundle = settings::picture_theme(path)?;
    let loaded = crate::theme_art::from_bundle(&bundle, &crate::theme_art::PictureCache::default())
        .ok_or_else(|| anyhow::anyhow!("the picture theme has no launcher look"))?;
    loaded.look.apply(app);
    crate::theme_art::apply(app, loaded);
    Ok(())
}

/// The fixture a page shows in the screenshot mode when no `--state` is given.
pub fn default_state(page: Page) -> Option<&'static str> {
    match page {
        Page::Mods | Page::Packs => Some("list"),
        _ => None,
    }
}

pub fn by_name(name: &str) -> Option<Page> {
    ALL.iter()
        .find(|(page_name, _)| *page_name == name)
        .map(|(_, page)| *page)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_finds_its_page() {
        for (name, page) in ALL {
            assert_eq!(by_name(name), Some(page));
        }
        assert_eq!(by_name("home"), None);
    }
}
