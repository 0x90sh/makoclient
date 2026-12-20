//! The changelog dialog and the Play page's "What's new": the notes of this version's GitHub release
//! (`mako_launcher_core::release_notes`), never a hand-written list. The kept copy shows at once; a fresh copy is
//! fetched once per version in the background.

use std::path::{Path, PathBuf};

use mako_launcher_core::release_notes::{self, Kind, Notes};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::ui::{AppWindow, ChangelogState, Highlight, NoteLine};

/// "What's new" shows this many entries.
const HIGHLIGHTS: usize = 3;

pub fn attach(app: &AppWindow, config: &Path, version: &'static str) {
    let state = app.global::<ChangelogState>();
    state.set_version(version.into());
    state.on_open_releases(|| {
        if let Err(error) = release_notes::open_releases_page() {
            log::warn!("Could not open the releases page: {error}");
        }
    });
    let kept = release_notes::cached(config, version);
    if let Some(notes) = &kept {
        show(app, notes, release_notes::today());
    }
    if kept.is_some() {
        return;
    }
    let window = app.as_weak();
    let config: PathBuf = config.to_path_buf();
    std::thread::spawn(move || {
        let result = release_notes::fetch(&config, version);
        let _ = window.upgrade_in_event_loop(move |app| match result {
            Ok(notes) => show(&app, &notes, release_notes::today()),
            Err(error) => {
                log::info!("No release notes: {error:#}");
                show(&app, &Notes::default(), release_notes::today());
            }
        });
    });
}

fn show(app: &AppWindow, notes: &Notes, today: i64) {
    let state = app.global::<ChangelogState>();
    let lines: Vec<NoteLine> = notes
        .notes
        .iter()
        .map(|note| {
            if note.heading {
                let kind = Kind::of_heading(&note.text).map_or("", Kind::label);
                // "Fix" says what "Fixes" says; a longer heading ("1.21.11 preview (Dev build)") stays.
                let text = if kind.is_empty() || note.text.contains(' ') {
                    note.text.as_str()
                } else {
                    ""
                };
                return NoteLine {
                    text: text.into(),
                    lead: kind.into(),
                    heading: true,
                };
            }
            match release_notes::lead(&note.text) {
                Some((lead, rest)) => NoteLine {
                    text: capitalised(rest).into(),
                    lead: lead.into(),
                    heading: false,
                },
                None => NoteLine {
                    text: note.text.as_str().into(),
                    lead: SharedString::new(),
                    heading: false,
                },
            }
        })
        .collect();
    let highlights: Vec<Highlight> = release_notes::highlights(&notes.notes, HIGHLIGHTS)
        .into_iter()
        .map(|highlight| Highlight {
            kind: highlight.kind.label().into(),
            preview: highlight.kind == Kind::Preview,
            title: highlight.title.into(),
            detail: highlight.detail.into(),
        })
        .collect();
    let released = notes
        .published
        .as_deref()
        .and_then(|published| release_notes::ago(published, today))
        .unwrap_or_default();
    state.set_released(released.into());
    state.set_notes(ModelRc::new(VecModel::from(lines)));
    state.set_highlights(ModelRc::new(VecModel::from(highlights)));
    state.set_status("No notes for this version. All releases are on GitHub.".into());
    state.set_loaded(true);
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Notes for the screenshot mode, from the 0.1.31 release, two days after it came out.
pub fn fixture(app: &AppWindow) {
    let body = "### Fixes\n- Item icons in inventories, in hand and on the ground keep their full resolution with HD resource packs (#307).\n- Riding: a leash no longer mounts you, and getting off works when the vehicle disappears (#298).\n\n### 1.21.11 preview (Dev build)\n- Boats: only the first passenger steers, the server's boat corrections are accepted, and you can dig and place next to a boat (#298).\n- Chat hover and click events (#308).";
    let notes = Notes {
        notes: release_notes::parse(body),
        published: Some("2026-12-15T17:00:36Z".into()),
    };
    // 2026-12-17 as days since 1970-01-01.
    show(app, &notes, 20_804);
    app.global::<ChangelogState>().set_version("0.1.31".into());
}

/// The screenshot mode's "no-notes" state: offline on the first start of a version.
pub fn fixture_empty(app: &AppWindow) {
    show(app, &Notes::default(), 0);
    app.global::<ChangelogState>().set_version("0.1.31".into());
}
