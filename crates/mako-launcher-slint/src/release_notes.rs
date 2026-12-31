//! The changelog dialog and the Play page's "What's new": the notes of our releases
//! (`mako_launcher_core::release_notes`), never a hand-written list. The kept copy shows at once; a fresh one is
//! fetched in the background when it is old.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use mako_launcher_core::release_notes::{self, Kind, Note, Release};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::ui::{AppWindow, ChangelogState, Highlight, NoteLine, ReleaseEntry};

/// "What's new" shows this many entries.
const HIGHLIGHTS: usize = 3;

pub fn attach(app: &AppWindow, config: &Path, version: &'static str) {
    app.global::<ChangelogState>().set_version(version.into());
    let kept = release_notes::kept(config);
    let stale = release_notes::is_stale(config, &kept, version);
    let known = !kept.is_empty();
    if known {
        show(app, kept, version, release_notes::today());
    }
    if !stale {
        return;
    }
    let window = app.as_weak();
    let config: PathBuf = config.to_path_buf();
    std::thread::spawn(move || {
        let result = release_notes::fetch(&config);
        let _ = window.upgrade_in_event_loop(move |app| match result {
            Ok(releases) => show(&app, releases, version, release_notes::today()),
            Err(error) => {
                log::info!("No release notes: {error:#}");
                if !known {
                    show(&app, Vec::new(), version, release_notes::today());
                }
            }
        });
    });
}

fn show(app: &AppWindow, releases: Vec<Release>, version: &str, today: i64) {
    let state = app.global::<ChangelogState>();
    let entries: Vec<ReleaseEntry> = releases
        .iter()
        .map(|release| ReleaseEntry {
            version: release.version.as_str().into(),
            released: release
                .published
                .as_deref()
                .and_then(|published| release_notes::ago(published, today))
                .unwrap_or_default()
                .into(),
        })
        .collect();
    let current = release_notes::index_of(&releases, version);
    let highlights: Vec<Highlight> = releases
        .get(current)
        .map(|release| release_notes::highlights(&release.notes, HIGHLIGHTS))
        .unwrap_or_default()
        .into_iter()
        .map(|highlight| Highlight {
            kind: highlight.kind.label().into(),
            preview: highlight.kind == Kind::Preview,
            title: highlight.title.into(),
            detail: highlight.detail.into(),
        })
        .collect();
    if let Some(entry) = entries.get(current) {
        state.set_version(entry.version.clone());
        state.set_released(entry.released.clone());
    }
    state.set_highlights(ModelRc::new(VecModel::from(highlights)));
    state.set_releases(ModelRc::new(VecModel::from(entries)));
    state.set_current(index(current));
    state.set_loaded(true);
    let choose = {
        let window = app.as_weak();
        let releases = Rc::new(releases);
        move |chosen: i32| {
            let (Some(app), Ok(at)) = (window.upgrade(), usize::try_from(chosen)) else {
                return;
            };
            if let Some(release) = releases.get(at) {
                let state = app.global::<ChangelogState>();
                state.set_notes(ModelRc::new(VecModel::from(lines(&release.notes))));
                state.set_chosen(chosen);
            }
        }
    };
    choose(index(current));
    state.on_choose(choose);
}

fn index(at: usize) -> i32 {
    i32::try_from(at).unwrap_or(0)
}

fn lines(notes: &[Note]) -> Vec<NoteLine> {
    notes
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
        .collect()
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
    let body = "### New\n- The game opens about twice as fast on DirectX 12 (#691).\n\n### Fixes\n- Item icons in inventories, in hand and on the ground keep their full resolution with HD resource packs (#307).\n- Riding: a leash no longer mounts you, and getting off works when the vehicle disappears (#298).\n\n### 1.21.11 preview (Dev build)\n- Boats: only the first passenger steers, the server's boat corrections are accepted, and you can dig and place next to a boat (#298).\n- Chat hover and click events (#308).";
    let releases = (0..18)
        .map(|age| Release {
            version: format!("0.1.{}", 31 - age),
            published: Some(if age < 14 {
                format!("2026-12-{:02}T17:00:36Z", 15 - age)
            } else {
                format!("2026-11-{:02}T17:00:36Z", 34 - age)
            }),
            notes: release_notes::parse(body),
        })
        .collect();
    // 2026-12-17 as days since 1970-01-01.
    show(app, releases, "0.1.31", 20_804);
}

/// The screenshot mode's "no-notes" state: offline on the first start.
pub fn fixture_empty(app: &AppWindow) {
    app.global::<ChangelogState>().set_version("0.1.31".into());
    show(app, Vec::new(), "0.1.31", 0);
}

#[cfg(test)]
mod tests {
    use slint::Model;

    use super::*;

    #[test]
    fn a_click_shows_the_notes_of_another_release() {
        let app = crate::intro_tests::Show::open("signed-in").app;
        let release = |version: &str, body: &str| Release {
            version: version.into(),
            published: Some("2026-12-15T17:00:36Z".into()),
            notes: release_notes::parse(body),
        };
        let all = vec![
            release("0.1.35", "- Newest"),
            release("0.1.34", "- Mine"),
            release("0.1.33", "- Oldest"),
        ];
        show(&app, all, "0.1.34", 20_804);
        let state = app.global::<ChangelogState>();
        let first = || state.get_notes().row_data(0).unwrap().text;
        assert_eq!(
            (state.get_version().as_str(), state.get_chosen()),
            ("0.1.34", 1)
        );
        assert_eq!(state.get_highlights().row_data(0).unwrap().title, "Mine");
        assert_eq!(state.get_releases().row_count(), 3);
        assert_eq!(first(), "Mine");
        state.invoke_choose(2);
        assert_eq!((first().as_str(), state.get_chosen()), ("Oldest", 2));
        state.invoke_choose(9);
        state.invoke_choose(-1);
        assert_eq!(state.get_chosen(), 2);
        // What's new stays on this launcher's version.
        assert_eq!(state.get_version(), "0.1.34");
    }
}
