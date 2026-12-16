use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use anyhow::Result;
use mako_render::{Screenshot, Ui, rgb, rgba};

use crate::font::BitmapFont;
use crate::image_clipboard::ImageClipboard;
use crate::menu_theme::Palette;
use crate::widgets::Rect;

pub const SHOW_TIME: Duration = Duration::from_secs(6);
const WIDTH: f32 = 200.0;
const HEIGHT: f32 = 56.0;
const MARGIN: f32 = 6.0;
const TOP: f32 = 38.0;
const PAD: f32 = 8.0;
const BUTTON_GAP: f32 = 4.0;
const BUTTON_H: f32 = 18.0;
const MAX_CHARS: usize = 26;
const RED: u32 = 0xff6b6b;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Copy,
    Open,
    Publish,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub panel: Rect,
    pub copy: Rect,
    pub open: Rect,
    pub publish: Rect,
}

pub fn layout(size: (f32, f32)) -> Layout {
    let panel = Rect::new(size.0 - WIDTH - MARGIN, TOP, WIDTH, HEIGHT);
    let button_w = (WIDTH - 2.0 * PAD - 2.0 * BUTTON_GAP) / 3.0;
    let y = panel.y + HEIGHT - PAD - BUTTON_H;
    let step = button_w + BUTTON_GAP;
    Layout {
        panel,
        copy: Rect::new(panel.x + PAD, y, button_w, BUTTON_H),
        open: Rect::new(panel.x + PAD + step, y, button_w, BUTTON_H),
        publish: Rect::new(panel.x + PAD + 2.0 * step, y, button_w, BUTTON_H),
    }
}

pub fn button_at(size: (f32, f32), cursor: (f32, f32)) -> Option<Button> {
    let layout = layout(size);
    if layout.copy.contains(cursor) {
        Some(Button::Copy)
    } else if layout.open.contains(cursor) {
        Some(Button::Open)
    } else if layout.publish.contains(cursor) {
        Some(Button::Publish)
    } else {
        None
    }
}

pub fn ellipsize(text: &str) -> String {
    let line = text.lines().next().unwrap_or("").trim();
    if line.chars().count() <= MAX_CHARS {
        line.to_owned()
    } else {
        let kept: String = line.chars().take(MAX_CHARS - 3).collect();
        format!("{kept}...")
    }
}

pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| ellipsize(&name.to_string_lossy()))
        .unwrap_or_default()
}

pub fn time_left(deadline: Instant, now: Instant) -> f32 {
    (deadline.saturating_duration_since(now).as_secs_f32() / SHOW_TIME.as_secs_f32()).min(1.0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Status {
    Saving,
    Saved { path: PathBuf, name: String },
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Notice {
    Copying,
    Copied,
    Publishing,
    Published,
    Unavailable,
    Error(String),
}

enum Kind {
    Saved(Result<PathBuf, String>),
    Copied(Result<(), String>),
    Published(Result<String, String>),
}

pub type Publisher = Arc<dyn Fn(&Screenshot) -> Result<String, String> + Send + Sync>;

struct Event {
    id: u64,
    kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Saved(PathBuf),
    Failed(String),
    Published(String),
}

const UNAVAILABLE: &str = "Publish: not available yet";

fn publish_enabled(panel: &Panel, available: bool) -> bool {
    available && matches!(panel.status, Status::Saved { .. }) && !panel.publishing
}

struct Panel {
    id: u64,
    shot: Arc<Screenshot>,
    status: Status,
    notice: Option<Notice>,
    link: Option<String>,
    publishing: bool,
    deadline: Option<Instant>,
}

pub struct ScreenshotPanel {
    panel: Option<Panel>,
    next_id: u64,
    pending: u32,
    sender: Sender<Event>,
    events: Receiver<Event>,
    clipboard: ImageClipboard,
    open: fn(&Path) -> io::Result<()>,
    publisher: Option<Publisher>,
    cursor: (f32, f32),
}

impl ScreenshotPanel {
    pub fn new(
        clipboard: ImageClipboard,
        open: fn(&Path) -> io::Result<()>,
        publisher: Option<Publisher>,
    ) -> Self {
        let (sender, events) = channel();
        Self {
            panel: None,
            next_id: 0,
            pending: 0,
            sender,
            events,
            clipboard,
            open,
            publisher,
            cursor: (0.0, 0.0),
        }
    }

    pub fn system(publish_endpoint: Option<&str>) -> Self {
        Self::new(
            ImageClipboard::system(),
            crate::links::open_file,
            crate::screenshot_upload::publisher(publish_endpoint),
        )
    }

    pub fn is_idle(&self) -> bool {
        self.panel.is_none() && self.pending == 0
    }

    pub fn is_shown(&self) -> bool {
        self.panel.is_some()
    }

    pub fn set_cursor(&mut self, x: f32, y: f32) {
        self.cursor = (x, y);
    }

    pub fn begin(
        &mut self,
        shot: Screenshot,
        save: impl FnOnce(&Screenshot) -> Result<PathBuf> + Send + 'static,
        now: Instant,
    ) {
        let id = self.next_id;
        self.next_id += 1;
        let shot = Arc::new(shot);
        let mut panel = Panel {
            id,
            shot: Arc::clone(&shot),
            status: Status::Saving,
            notice: None,
            link: None,
            publishing: false,
            deadline: None,
        };
        let sender = self.sender.clone();
        let spawned = std::thread::Builder::new()
            .name("screenshot-save".into())
            .spawn(move || {
                let result = save(&shot).map_err(|error| format!("{error:#}"));
                let _ = sender.send(Event {
                    id,
                    kind: Kind::Saved(result),
                });
            });
        match spawned {
            Ok(_) => self.pending += 1,
            Err(error) => {
                log::warn!("cannot start the screenshot thread: {error}");
                panel.status = Status::Failed(ellipsize("Cannot save the screenshot"));
                panel.deadline = Some(now + SHOW_TIME);
            }
        }
        self.panel = Some(panel);
    }

    pub fn update(&mut self, now: Instant, free_cursor_in: Option<(f32, f32)>) -> Option<Outcome> {
        if self.is_idle() {
            return None;
        }
        let mut outcome = None;
        while outcome.is_none()
            && let Ok(event) = self.events.try_recv()
        {
            outcome = self.apply(event, now);
        }
        if let Some(panel) = &mut self.panel {
            let over = free_cursor_in.is_some_and(|size| layout(size).panel.contains(self.cursor));
            if over && panel.deadline.is_some() {
                panel.deadline = Some(now + SHOW_TIME);
            }
            if panel.deadline.is_some_and(|deadline| now >= deadline) {
                self.panel = None;
            }
        }
        outcome
    }

    fn apply(&mut self, event: Event, now: Instant) -> Option<Outcome> {
        match event.kind {
            Kind::Saved(result) => {
                self.pending = self.pending.saturating_sub(1);
                let outcome = match &result {
                    Ok(path) => Outcome::Saved(path.clone()),
                    Err(error) => Outcome::Failed(error.clone()),
                };
                if let Some(panel) = self.panel.as_mut().filter(|p| p.id == event.id) {
                    panel.status = match result {
                        Ok(path) => Status::Saved {
                            name: file_name(&path),
                            path,
                        },
                        Err(error) => Status::Failed(ellipsize(&error)),
                    };
                    panel.deadline = Some(now + SHOW_TIME);
                }
                Some(outcome)
            }
            Kind::Copied(result) => {
                if let Some(panel) = self.panel.as_mut().filter(|p| p.id == event.id) {
                    panel.notice = Some(match result {
                        Ok(()) => Notice::Copied,
                        Err(error) => Notice::Error(ellipsize(&error)),
                    });
                    panel.deadline = (!panel.publishing).then_some(now + SHOW_TIME);
                }
                None
            }
            Kind::Published(result) => {
                self.pending = self.pending.saturating_sub(1);
                let mut panel = self.panel.as_mut().filter(|p| p.id == event.id);
                if let Some(panel) = panel.as_mut() {
                    panel.publishing = false;
                }
                match result {
                    Ok(link) => {
                        if let Some(panel) = panel {
                            panel.link = Some(link.clone());
                            panel.notice = Some(Notice::Published);
                            panel.deadline = Some(now + SHOW_TIME);
                        }
                        Some(Outcome::Published(link))
                    }
                    Err(error) => {
                        if let Some(panel) = panel {
                            panel.notice = Some(Notice::Error(ellipsize(&error)));
                            panel.deadline = Some(now + SHOW_TIME);
                        }
                        None
                    }
                }
            }
        }
    }

    pub fn click(&mut self, size: (f32, f32), now: Instant) -> bool {
        let Some(panel) = &mut self.panel else {
            return false;
        };
        if !layout(size).panel.contains(self.cursor) {
            return false;
        }
        let Status::Saved { path, .. } = &panel.status else {
            return true;
        };
        match button_at(size, self.cursor) {
            Some(Button::Copy) if panel.notice != Some(Notice::Copying) => {
                panel.notice = Some(Notice::Copying);
                let sender = self.sender.clone();
                let id = panel.id;
                self.clipboard.copy(Arc::clone(&panel.shot), move |result| {
                    let _ = sender.send(Event {
                        id,
                        kind: Kind::Copied(result),
                    });
                });
            }
            Some(Button::Open) => {
                panel.notice = match (self.open)(path) {
                    Ok(()) => None,
                    Err(error) => {
                        log::warn!("cannot open {}: {error}", path.display());
                        Some(Notice::Error(ellipsize("Cannot open the file")))
                    }
                };
                panel.deadline = (!panel.publishing).then_some(now + SHOW_TIME);
            }
            Some(Button::Publish) if !panel.publishing => {
                let Some(publisher) = &self.publisher else {
                    panel.notice = Some(Notice::Unavailable);
                    panel.deadline = Some(now + SHOW_TIME);
                    return true;
                };
                if let Some(link) = panel.link.clone() {
                    self.pending += 1;
                    let _ = self.sender.send(Event {
                        id: panel.id,
                        kind: Kind::Published(Ok(link)),
                    });
                    return true;
                }
                panel.publishing = true;
                panel.notice = Some(Notice::Publishing);
                panel.deadline = None;
                let sender = self.sender.clone();
                let publisher = Arc::clone(publisher);
                let shot = Arc::clone(&panel.shot);
                let id = panel.id;
                let spawned = std::thread::Builder::new()
                    .name("screenshot-upload".into())
                    .spawn(move || {
                        let result = publisher(&shot);
                        let _ = sender.send(Event {
                            id,
                            kind: Kind::Published(result),
                        });
                    });
                match spawned {
                    Ok(_) => self.pending += 1,
                    Err(error) => {
                        log::warn!("cannot start the upload thread: {error}");
                        panel.publishing = false;
                        panel.notice = Some(Notice::Error(ellipsize("Cannot start the upload")));
                        panel.deadline = Some(now + SHOW_TIME);
                    }
                }
            }
            _ => {}
        }
        true
    }

    pub fn draw(
        &self,
        ui: &mut Ui,
        font: &BitmapFont,
        accent: u32,
        now: Instant,
        free_cursor: bool,
    ) {
        let Some(panel) = &self.panel else {
            return;
        };
        let palette = Palette::new(accent);
        let layout = layout(ui.size());
        let p = layout.panel;
        ui.rect(p.x, p.y, p.w, p.h, rgba(0x111317, 0.9), 4.0);
        ui.stroke(p.x, p.y, p.w, p.h, palette.border, 4.0, 1.0);
        let white = rgb(0xffffff);
        let (title, line, line_color) = match (&panel.status, &panel.notice) {
            (Status::Saving, _) => ("Saving screenshot...", String::new(), palette.muted),
            (Status::Failed(error), _) => ("Screenshot failed", error.clone(), rgb(RED)),
            (Status::Saved { .. }, Some(Notice::Copying)) => {
                ("Screenshot saved", "Copying...".into(), palette.muted)
            }
            (Status::Saved { .. }, Some(Notice::Copied)) => (
                "Screenshot saved",
                "Copied to the clipboard".into(),
                palette.accent,
            ),
            (Status::Saved { .. }, Some(Notice::Publishing)) => {
                ("Screenshot saved", "Uploading...".into(), palette.muted)
            }
            (Status::Saved { .. }, Some(Notice::Published)) => (
                "Screenshot saved",
                "Link copied, valid 24 h".into(),
                palette.accent,
            ),
            (Status::Saved { .. }, Some(Notice::Unavailable)) => {
                ("Screenshot saved", UNAVAILABLE.into(), palette.muted)
            }
            (Status::Saved { .. }, Some(Notice::Error(error))) => {
                ("Screenshot saved", error.clone(), rgb(RED))
            }
            (Status::Saved { name, .. }, None) => ("Screenshot saved", name.clone(), palette.muted),
        };
        font.draw_flat(ui, p.x + PAD, p.y + 7.0, title, white);
        font.draw_flat(ui, p.x + PAD, p.y + 18.0, &line, line_color);
        let active = matches!(panel.status, Status::Saved { .. });
        let cursor = free_cursor.then_some(self.cursor);
        for (rect, label, enabled) in [
            (
                layout.copy,
                "Copy",
                active && panel.notice != Some(Notice::Copying),
            ),
            (layout.open, "Open", active),
            (
                layout.publish,
                "Publish",
                publish_enabled(panel, self.publisher.is_some()),
            ),
        ] {
            let hover = enabled && cursor.is_some_and(|c| rect.contains(c));
            let fill = if hover {
                palette.control_hover
            } else {
                palette.control
            };
            ui.rect(rect.x, rect.y, rect.w, rect.h, fill, 3.0);
            if hover {
                ui.stroke(rect.x, rect.y, rect.w, rect.h, palette.accent, 3.0, 1.0);
            }
            let color = if enabled { white } else { palette.muted };
            font.draw_centered(ui, rect.x + rect.w / 2.0, rect.y + 5.0, label, color);
        }
        if let Some(deadline) = panel.deadline {
            let left = time_left(deadline, now);
            ui.rect(
                p.x + 3.0,
                p.y + p.h - 2.0,
                (p.w - 6.0) * left,
                1.0,
                palette.accent,
                0.0,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const SIZE: (f32, f32) = (427.0, 240.0);

    fn test_shot() -> Screenshot {
        Screenshot {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 255, 0, 255, 0, 255],
        }
    }

    const LINK: &str = "https://shots.example/abcdefghijklmnopqrstuv";

    fn panel(copy_result: Result<(), String>) -> ScreenshotPanel {
        panel_with(copy_result, Arc::new(|_| Ok(LINK.to_owned())))
    }

    fn panel_with(copy_result: Result<(), String>, publisher: Publisher) -> ScreenshotPanel {
        panel_with_optional(copy_result, Some(publisher))
    }

    fn panel_with_optional(
        copy_result: Result<(), String>,
        publisher: Option<Publisher>,
    ) -> ScreenshotPanel {
        let result = std::sync::Mutex::new(Some(copy_result));
        ScreenshotPanel::new(
            ImageClipboard::new(Box::new(move |_| {
                result
                    .lock()
                    .ok()
                    .and_then(|mut slot| slot.take())
                    .unwrap_or(Ok(()))
            })),
            |_| Ok(()),
            publisher,
        )
    }

    fn notice(panel: &ScreenshotPanel) -> Option<Notice> {
        panel.panel.as_ref().and_then(|p| p.notice.clone())
    }

    fn settle(panel: &mut ScreenshotPanel, now: Instant) -> Option<Outcome> {
        for _ in 0..500 {
            if let Some(outcome) = panel.update(now, None) {
                return Some(outcome);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }

    fn settle_copy(panel: &mut ScreenshotPanel, now: Instant) {
        for _ in 0..500 {
            panel.update(now, None);
            let pending = panel
                .panel
                .as_ref()
                .is_some_and(|p| p.notice == Some(Notice::Copying));
            if !pending {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn saved(path: &str) -> impl FnOnce(&Screenshot) -> Result<PathBuf> + Send + 'static {
        let path = PathBuf::from(path);
        move |_| Ok(path)
    }

    fn click_at(panel: &mut ScreenshotPanel, button: Button, now: Instant) -> bool {
        let layout = layout(SIZE);
        let rect = match button {
            Button::Copy => layout.copy,
            Button::Open => layout.open,
            Button::Publish => layout.publish,
        };
        panel.set_cursor(rect.x + 1.0, rect.y + 1.0);
        panel.click(SIZE, now)
    }

    #[test]
    fn buttons_sit_inside_the_panel_and_apart_on_every_screen_size() {
        for size in [(240.0, 135.0), SIZE, (640.0, 360.0), (1280.0, 720.0)] {
            let l = layout(size);
            for rect in [l.copy, l.open, l.publish] {
                assert!(rect.x >= l.panel.x && rect.x + rect.w <= l.panel.x + l.panel.w);
                assert!(rect.y >= l.panel.y && rect.y + rect.h <= l.panel.y + l.panel.h);
            }
            assert!(l.copy.x + l.copy.w <= l.open.x);
            assert!(l.open.x + l.open.w <= l.publish.x);
            assert!(l.panel.x + l.panel.w <= size.0 && l.panel.y + l.panel.h <= size.1);
        }
    }

    #[test]
    fn hit_rectangles_pick_the_right_button() {
        let l = layout(SIZE);
        let inside = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
        assert_eq!(button_at(SIZE, inside(l.copy)), Some(Button::Copy));
        assert_eq!(button_at(SIZE, inside(l.open)), Some(Button::Open));
        assert_eq!(button_at(SIZE, inside(l.publish)), Some(Button::Publish));
        assert_eq!(button_at(SIZE, (l.copy.x - 1.0, l.copy.y)), None);
        assert_eq!(button_at(SIZE, (l.open.x + l.open.w, l.open.y)), None);
        assert_eq!(button_at(SIZE, (l.panel.x + 1.0, l.panel.y + 1.0)), None);
        assert_eq!(button_at(SIZE, (0.0, 0.0)), None);
    }

    #[test]
    fn long_text_and_names_are_shortened_on_one_line() {
        assert_eq!(ellipsize("short"), "short");
        assert_eq!(ellipsize("first line\nsecond"), "first line");
        let long = ellipsize(&"x".repeat(80));
        assert_eq!(long.chars().count(), MAX_CHARS);
        assert!(long.ends_with("..."));
        assert_eq!(ellipsize(&"é".repeat(40)).chars().count(), MAX_CHARS);
        assert_eq!(
            file_name(Path::new("C:/games/screenshots/2026-11-11_01.45.06.png")),
            "2026-11-11_01.45.06.png"
        );
        assert_eq!(file_name(Path::new("")), "");
    }

    #[test]
    fn the_timer_bar_runs_from_full_to_empty() {
        let now = Instant::now();
        assert_eq!(time_left(now + SHOW_TIME, now), 1.0);
        assert!((time_left(now + SHOW_TIME / 2, now) - 0.5).abs() < 1e-6);
        assert_eq!(time_left(now, now + SHOW_TIME), 0.0);
    }

    #[test]
    fn an_idle_panel_does_nothing() {
        let mut panel = panel(Ok(()));
        let now = Instant::now();
        assert!(panel.is_idle() && !panel.is_shown());
        assert_eq!(panel.update(now, Some(SIZE)), None);
        assert!(!panel.click(SIZE, now));
    }

    #[test]
    fn the_panel_shows_saving_then_disappears_after_the_timeout() {
        let mut panel = panel(Ok(()));
        let start = Instant::now();
        panel.begin(test_shot(), saved("/shots/a.png"), start);
        assert!(panel.is_shown() && !panel.is_idle());
        assert!(settle(&mut panel, start).is_some());
        assert!(panel.is_shown());
        assert!(matches!(
            panel.panel.as_ref().map(|p| &p.status),
            Some(Status::Saved { name, .. }) if name == "a.png"
        ));
        assert!(
            panel
                .update(start + SHOW_TIME - Duration::from_millis(1), None)
                .is_none()
        );
        assert!(panel.is_shown());
        panel.update(start + SHOW_TIME, None);
        assert!(!panel.is_shown());
        assert!(panel.is_idle());
    }

    #[test]
    fn the_result_is_reported_once_and_a_slow_save_never_expires_the_panel() {
        let mut panel = panel(Ok(()));
        let start = Instant::now();
        let (release, gate) = channel::<()>();
        panel.begin(
            test_shot(),
            move |_| {
                let _ = gate.recv_timeout(Duration::from_secs(5));
                Ok(PathBuf::from("/shots/slow.png"))
            },
            start,
        );
        assert_eq!(panel.update(start + SHOW_TIME * 3, None), None);
        assert!(panel.is_shown());
        assert!(release.send(()).is_ok());
        assert_eq!(
            settle(&mut panel, start + SHOW_TIME * 3),
            Some(Outcome::Saved(PathBuf::from("/shots/slow.png")))
        );
        assert_eq!(panel.update(start + SHOW_TIME * 3, None), None);
    }

    #[test]
    fn hovering_the_panel_keeps_it_alive() {
        let mut panel = panel(Ok(()));
        let start = Instant::now();
        panel.begin(test_shot(), saved("/shots/a.png"), start);
        settle(&mut panel, start);
        let l = layout(SIZE);
        panel.set_cursor(l.panel.x + 2.0, l.panel.y + 2.0);
        let late = start + SHOW_TIME - Duration::from_millis(1);
        panel.update(late, Some(SIZE));
        panel.update(late + SHOW_TIME - Duration::from_millis(1), None);
        assert!(panel.is_shown());
        panel.set_cursor(0.0, 0.0);
        panel.update(late + SHOW_TIME * 3, Some(SIZE));
        assert!(!panel.is_shown());
    }

    #[test]
    fn a_failed_save_shows_a_short_error_and_still_expires() {
        let mut panel = panel(Ok(()));
        let start = Instant::now();
        panel.begin(
            test_shot(),
            |_| anyhow::bail!("cannot create the folder\nmore detail"),
            start,
        );
        assert_eq!(
            settle(&mut panel, start),
            Some(Outcome::Failed(
                "cannot create the folder\nmore detail".into()
            ))
        );
        assert_eq!(
            panel.panel.as_ref().map(|p| p.status.clone()),
            Some(Status::Failed("cannot create the folder".into()))
        );
        assert!(click_at(&mut panel, Button::Copy, start));
        assert_eq!(panel.panel.as_ref().and_then(|p| p.notice.clone()), None);
        panel.update(start + SHOW_TIME, None);
        assert!(!panel.is_shown());
    }

    #[test]
    fn buttons_do_nothing_until_the_file_is_saved() {
        let mut panel = panel(Ok(()));
        let start = Instant::now();
        let (release, gate) = channel::<()>();
        panel.begin(
            test_shot(),
            move |_| {
                let _ = gate.recv_timeout(Duration::from_secs(5));
                Ok(PathBuf::from("/shots/b.png"))
            },
            start,
        );
        assert!(click_at(&mut panel, Button::Copy, start));
        assert_eq!(panel.panel.as_ref().and_then(|p| p.notice.clone()), None);
        assert!(release.send(()).is_ok());
        settle(&mut panel, start);
    }

    #[test]
    fn clicks_outside_the_panel_pass_through() {
        let mut panel = panel(Ok(()));
        let start = Instant::now();
        panel.begin(test_shot(), saved("/shots/a.png"), start);
        settle(&mut panel, start);
        panel.set_cursor(1.0, 1.0);
        assert!(!panel.click(SIZE, start));
        let l = layout(SIZE);
        panel.set_cursor(l.panel.x + 1.0, l.panel.y + 1.0);
        assert!(panel.click(SIZE, start));
    }

    #[test]
    fn copy_reports_success_and_extends_the_time() {
        let mut panel = panel(Ok(()));
        let start = Instant::now();
        panel.begin(test_shot(), saved("/shots/a.png"), start);
        settle(&mut panel, start);
        let later = start + Duration::from_secs(4);
        assert!(click_at(&mut panel, Button::Copy, later));
        assert_eq!(
            panel.panel.as_ref().and_then(|p| p.notice.clone()),
            Some(Notice::Copying)
        );
        assert!(click_at(&mut panel, Button::Copy, later));
        settle_copy(&mut panel, later);
        assert_eq!(
            panel.panel.as_ref().and_then(|p| p.notice.clone()),
            Some(Notice::Copied)
        );
        panel.update(start + SHOW_TIME + Duration::from_secs(1), None);
        assert!(panel.is_shown());
    }

    #[test]
    fn copy_errors_are_shown_in_the_panel() {
        let mut panel = panel(Err("The clipboard is busy".into()));
        let start = Instant::now();
        panel.begin(test_shot(), saved("/shots/a.png"), start);
        settle(&mut panel, start);
        assert!(click_at(&mut panel, Button::Copy, start));
        settle_copy(&mut panel, start);
        assert_eq!(
            panel.panel.as_ref().and_then(|p| p.notice.clone()),
            Some(Notice::Error("The clipboard is busy".into()))
        );
    }

    #[test]
    fn open_passes_the_saved_path_and_shows_its_error() {
        use std::sync::Mutex;
        static OPENED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
        let mut panel = ScreenshotPanel::new(
            ImageClipboard::new(Box::new(|_| Ok(()))),
            |path| {
                if let Ok(mut opened) = OPENED.lock() {
                    opened.push(path.to_path_buf());
                }
                if path.ends_with("bad.png") {
                    Err(io::Error::other("no opener"))
                } else {
                    Ok(())
                }
            },
            Some(Arc::new(|_| Ok(LINK.to_owned()))),
        );
        let start = Instant::now();
        panel.begin(test_shot(), saved("/shots/good.png"), start);
        settle(&mut panel, start);
        assert!(click_at(&mut panel, Button::Open, start));
        assert_eq!(panel.panel.as_ref().and_then(|p| p.notice.clone()), None);
        panel.begin(test_shot(), saved("/shots/bad.png"), start);
        settle(&mut panel, start);
        assert!(click_at(&mut panel, Button::Open, start));
        assert_eq!(
            panel.panel.as_ref().and_then(|p| p.notice.clone()),
            Some(Notice::Error("Cannot open the file".into()))
        );
        let opened = OPENED.lock().map(|o| o.clone()).unwrap_or_default();
        assert_eq!(
            opened,
            vec![
                PathBuf::from("/shots/good.png"),
                PathBuf::from("/shots/bad.png")
            ]
        );
    }

    #[test]
    fn a_newer_screenshot_replaces_the_panel_but_the_older_result_is_still_reported() {
        let mut panel = panel(Ok(()));
        let start = Instant::now();
        let (release, gate) = channel::<()>();
        panel.begin(
            test_shot(),
            move |_| {
                let _ = gate.recv_timeout(Duration::from_secs(5));
                Ok(PathBuf::from("/shots/old.png"))
            },
            start,
        );
        panel.begin(test_shot(), saved("/shots/new.png"), start);
        assert_eq!(
            settle(&mut panel, start),
            Some(Outcome::Saved(PathBuf::from("/shots/new.png")))
        );
        assert!(release.send(()).is_ok());
        assert_eq!(
            settle(&mut panel, start),
            Some(Outcome::Saved(PathBuf::from("/shots/old.png")))
        );
        assert!(matches!(
            panel.panel.as_ref().map(|p| &p.status),
            Some(Status::Saved { name, .. }) if name == "new.png"
        ));
    }

    #[test]
    fn a_real_save_writes_a_png_next_to_the_other_screenshots() {
        let dir = std::env::temp_dir().join(format!("mako-panel-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut panel = panel(Ok(()));
        let start = Instant::now();
        let target = dir.clone();
        panel.begin(
            test_shot(),
            move |shot| crate::screenshot::save(&target, shot, std::time::SystemTime::now()),
            start,
        );
        let Some(Outcome::Saved(path)) = settle(&mut panel, start) else {
            panic!("the screenshot was not saved");
        };
        assert!(path.starts_with(&dir) && path.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn publish_uploads_once_and_reports_the_link() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let mut panel = panel_with(
            Ok(()),
            Arc::new(move |shot| {
                counter.fetch_add(1, Ordering::SeqCst);
                assert_eq!((shot.width, shot.height), (2, 1));
                Ok(LINK.to_owned())
            }),
        );
        let start = Instant::now();
        panel.begin(test_shot(), saved("/shots/a.png"), start);
        settle(&mut panel, start);
        let later = start + Duration::from_secs(4);
        assert!(click_at(&mut panel, Button::Publish, later));
        assert_eq!(notice(&panel), Some(Notice::Publishing));
        assert!(!panel.is_idle());
        assert_eq!(
            settle(&mut panel, later),
            Some(Outcome::Published(LINK.to_owned()))
        );
        assert_eq!(notice(&panel), Some(Notice::Published));
        panel.update(start + SHOW_TIME + Duration::from_secs(1), None);
        assert!(panel.is_shown());
        assert!(click_at(&mut panel, Button::Publish, later));
        assert_eq!(
            settle(&mut panel, later),
            Some(Outcome::Published(LINK.to_owned()))
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn publish_waits_for_the_upload_and_ignores_a_second_click() {
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let (release, gate) = channel::<()>();
        let gate = Mutex::new(gate);
        let mut panel = panel_with(
            Ok(()),
            Arc::new(move |_| {
                counter.fetch_add(1, Ordering::SeqCst);
                if let Ok(gate) = gate.lock() {
                    let _ = gate.recv_timeout(Duration::from_secs(5));
                }
                Ok(LINK.to_owned())
            }),
        );
        let start = Instant::now();
        panel.begin(test_shot(), saved("/shots/a.png"), start);
        settle(&mut panel, start);
        assert!(click_at(&mut panel, Button::Publish, start));
        assert_eq!(panel.update(start + SHOW_TIME * 5, None), None);
        assert!(panel.is_shown());
        assert!(click_at(&mut panel, Button::Publish, start));
        assert!(release.send(()).is_ok());
        assert_eq!(
            settle(&mut panel, start + SHOW_TIME * 5),
            Some(Outcome::Published(LINK.to_owned()))
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(panel.is_shown());
    }

    #[test]
    fn publish_errors_are_shown_and_the_button_works_again() {
        use std::sync::Mutex;
        let results = Mutex::new(vec![
            Ok(LINK.to_owned()),
            Err("Too many uploads, wait".to_owned()),
        ]);
        let mut panel = panel_with(
            Ok(()),
            Arc::new(move |_| {
                results
                    .lock()
                    .ok()
                    .and_then(|mut list| list.pop())
                    .unwrap_or_else(|| Err("none".into()))
            }),
        );
        let start = Instant::now();
        panel.begin(test_shot(), saved("/shots/a.png"), start);
        settle(&mut panel, start);
        assert!(click_at(&mut panel, Button::Publish, start));
        for _ in 0..500 {
            panel.update(start, None);
            if notice(&panel) != Some(Notice::Publishing) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            notice(&panel),
            Some(Notice::Error("Too many uploads, wait".into()))
        );
        assert!(click_at(&mut panel, Button::Publish, start));
        assert_eq!(
            settle(&mut panel, start),
            Some(Outcome::Published(LINK.to_owned()))
        );
    }

    #[test]
    fn publish_does_nothing_until_the_file_is_saved() {
        let mut panel = panel(Ok(()));
        let start = Instant::now();
        let (release, gate) = channel::<()>();
        panel.begin(
            test_shot(),
            move |_| {
                let _ = gate.recv_timeout(Duration::from_secs(5));
                Ok(PathBuf::from("/shots/b.png"))
            },
            start,
        );
        assert!(click_at(&mut panel, Button::Publish, start));
        assert_eq!(notice(&panel), None);
        assert!(release.send(()).is_ok());
        settle(&mut panel, start);
    }

    #[test]
    fn without_a_publisher_publish_explains_and_starts_nothing() {
        let mut panel = panel_with_optional(Ok(()), None);
        let start = Instant::now();
        panel.begin(test_shot(), saved("/shots/c.png"), start);
        assert_eq!(
            settle(&mut panel, start),
            Some(Outcome::Saved(PathBuf::from("/shots/c.png")))
        );
        assert!(
            panel
                .panel
                .as_ref()
                .is_some_and(|p| !publish_enabled(p, false))
        );
        let later = start + Duration::from_secs(3);
        assert!(click_at(&mut panel, Button::Publish, later));
        assert_eq!(notice(&panel), Some(Notice::Unavailable));
        assert!(panel.panel.as_ref().is_some_and(|p| !p.publishing));
        assert_eq!(panel.pending, 0);
        assert_eq!(UNAVAILABLE, ellipsize(UNAVAILABLE));
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(panel.update(later, None), None);
        assert!(panel.update(later + SHOW_TIME, None).is_none());
        assert!(panel.is_idle());
    }

    #[test]
    fn a_link_for_a_replaced_panel_is_still_reported_and_leaves_the_new_panel_alone() {
        use std::sync::Mutex;
        let (release, gate) = channel::<()>();
        let gate = Mutex::new(gate);
        let mut panel = panel_with(
            Ok(()),
            Arc::new(move |_| {
                if let Ok(gate) = gate.lock() {
                    let _ = gate.recv_timeout(Duration::from_secs(5));
                }
                Ok(LINK.to_owned())
            }),
        );
        let start = Instant::now();
        panel.begin(test_shot(), saved("/shots/old.png"), start);
        settle(&mut panel, start);
        assert!(click_at(&mut panel, Button::Publish, start));
        panel.begin(test_shot(), saved("/shots/new.png"), start);
        settle(&mut panel, start);
        assert!(release.send(()).is_ok());
        assert_eq!(
            settle(&mut panel, start),
            Some(Outcome::Published(LINK.to_owned()))
        );
        assert_eq!(notice(&panel), None);
    }
}
