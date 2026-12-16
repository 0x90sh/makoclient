//! The changelog dialog and the Play page's "What's new": the notes of this version's GitHub release
//! (`mako_launcher_core::release_notes`), never a hand-written list. The kept copy shows at once; a fresh copy is
//! fetched once per version in the background.

use std::path::{Path, PathBuf};

use mako_launcher_core::release_notes::{self, Note};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::ui::{AppWindow, ChangelogState, NoteLine};

/// "What's new" shows this many entries.
const HIGHLIGHTS: usize = 3;

pub fn attach(app: &AppWindow, config: &Path, version: &'static str) {
    let state = app.global::<ChangelogState>();
    state.on_open_releases(|| {
        if let Err(error) = release_notes::open_releases_page() {
            log::warn!("Could not open the releases page: {error}");
        }
    });
    let kept = release_notes::cached(config, version);
    if let Some(notes) = &kept {
        show(app, notes);
    }
    if kept.is_some() {
        return;
    }
    let window = app.as_weak();
    let config: PathBuf = config.to_path_buf();
    std::thread::spawn(move || {
        let result = release_notes::fetch(&config, version);
        let _ = window.upgrade_in_event_loop(move |app| match result {
            Ok(notes) => show(&app, &notes),
            Err(error) => {
                log::info!("No release notes: {error:#}");
                show(&app, &[]);
            }
        });
    });
}

fn show(app: &AppWindow, notes: &[Note]) {
    let state = app.global::<ChangelogState>();
    let lines: Vec<NoteLine> = notes
        .iter()
        .map(|note| NoteLine {
            text: note.text.as_str().into(),
            heading: note.heading,
        })
        .collect();
    let highlights: Vec<SharedString> = notes
        .iter()
        .filter(|note| !note.heading)
        .take(HIGHLIGHTS)
        .map(|note| note.text.as_str().into())
        .collect();
    state.set_notes(ModelRc::new(VecModel::from(lines)));
    state.set_highlights(ModelRc::new(VecModel::from(highlights)));
    state.set_status(
        "The notes for this version are not available. All releases are on GitHub.".into(),
    );
}

/// Notes for the screenshot mode, from the 0.1.31 release.
pub fn fixture(app: &AppWindow) {
    let body = "### Fixes\n- Item icons in inventories, in hand and on the ground keep their full resolution with HD resource packs (#307).\n- Riding: a leash no longer mounts you, and getting off works when the vehicle disappears (#298).\n\n### 1.21.11 preview (Dev build)\n- Boats: only the first passenger steers, the server's boat corrections are accepted, and you can dig and place next to a boat (#298).\n- Chat hover and click events (#308).";
    show(app, &release_notes::parse(body));
}
