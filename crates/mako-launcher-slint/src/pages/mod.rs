mod mods;
mod packs;
mod play;
mod servers;
mod settings;

use crate::{AppWindow, Page};

const ALL: [(&str, Page); 5] = [
    (play::NAME, Page::Play),
    (mods::NAME, Page::Mods),
    (packs::NAME, Page::Packs),
    (servers::NAME, Page::Servers),
    (settings::NAME, Page::Settings),
];

pub use play::{attach, show as show_window};

pub fn names() -> Vec<&'static str> {
    ALL.iter().map(|(name, _)| *name).collect()
}

pub fn init(app: &AppWindow) {
    play::init(app);
    mods::init(app);
    packs::init(app);
    servers::init(app);
    settings::init(app);
}

/// Puts a page into a fixed state for the screenshot mode.
pub fn fixture(app: &AppWindow, page: Page, state: &str) -> anyhow::Result<()> {
    // The update pill, its notices and the crash dialog are part of the window, not of a page.
    if let Some(result) = crate::updates::fixture(app, state) {
        return result;
    }
    match page {
        Page::Play => play::fixture(app, state),
        _ => anyhow::bail!("this page has no --state fixtures yet"),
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
