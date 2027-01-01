//! What macOS expects of an app and Slint's window code does not do by itself: the menu bar, coming back from the
//! Dock while the window is hidden, and staying alive for a running game when the Dock or a logout ends the app.

use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, Result};
use muda::accelerator::{Key, KeyAccelerator, Modifiers};
use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSScreen};
use objc2_foundation::{NSString, NSUserDefaults};
use slint::platform::WindowEvent;
use slint::winit_030::winit::event::WindowEvent as WinitEvent;
use slint::winit_030::winit::event_loop::ActiveEventLoop;
use slint::winit_030::winit::platform::macos::WindowAttributesExtMacOS;
use slint::winit_030::winit::window::{Window as WinitWindow, WindowId};
use slint::winit_030::{CustomApplicationHandler, EventResult};
use slint::{ComponentHandle, Weak};

use crate::launcher::{self, Handle};
use crate::ui::{AppWindow, Page, UpdateState};
use crate::{pages, placement};

const GAME_POLL: Duration = Duration::from_millis(500);

const SETTINGS: &str = "settings";
const UPDATES: &str = "updates";
const MINIMIZE: &str = "minimize";
const ZOOM: &str = "zoom";
const CLOSE: &str = "close";
const QUIT: &str = "quit";

/// The backend is chosen before the window and the launcher exist.
static APP: OnceLock<(Weak<AppWindow>, Handle)> = OnceLock::new();

/// Call before the first window. The title bar settings only show in a window that has the system's frame.
pub fn select_backend() -> Result<()> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attributes| {
            attributes
                .with_titlebar_transparent(true)
                .with_title_hidden(true)
                .with_fullsize_content_view(true)
        })
        .with_winit_custom_application_handler(Handler::default())
        .select()
        .context("connect to the window server")
}

pub fn attach(app: &AppWindow, launcher: Handle) {
    let _ = APP.set((app.as_weak(), launcher));
    MenuEvent::set_event_handler(Some(|event: MenuEvent| {
        if let Some((app, _)) = APP.get() {
            let _ = app.upgrade_in_event_loop(move |app| run_command(&app, &event.id.0));
        }
    }));
}

/// The part of the main screen that the menu bar and the Dock leave free, in points.
pub fn free_screen() -> Option<(f64, f64)> {
    let screen = NSScreen::mainScreen(MainThreadMarker::new()?)?;
    let size = screen.visibleFrame().size;
    Some((size.width, size.height))
}

/// Hides the app, not only its window, so that a click on its Dock icon activates it again.
pub fn hide_app() {
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).hide(None);
    }
}

/// Undoes [`hide_app`]. While the app is hidden its window does not count as visible, and winit gives the focus only
/// to a visible window.
pub fn unhide_app() {
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).unhide(None);
    }
}

/// System Settings → Desktop & Dock → "Double-click a window's title bar to": `Maximize`, `Minimize` or `None`.
pub fn title_bar_double_click() -> Option<String> {
    NSUserDefaults::standardUserDefaults()
        .stringForKey(&NSString::from_str("AppleActionOnDoubleClick"))
        .map(|action| action.to_string())
}

fn run_command(app: &AppWindow, id: &str) {
    let window = app.window();
    match id {
        SETTINGS => {
            pages::show_window(app);
            app.set_page(Page::Settings);
        }
        UPDATES => {
            pages::show_window(app);
            app.global::<UpdateState>().invoke_check();
        }
        MINIMIZE => window.set_minimized(true),
        ZOOM => window.set_maximized(!window.is_maximized()),
        // Closing the window ends the launcher, or hides it while a game runs.
        CLOSE | QUIT => window.dispatch_event(WindowEvent::CloseRequested),
        _ => {}
    }
}

fn game_runs(launcher: &Handle) -> bool {
    launcher::lock(launcher).is_ok_and(|mut launcher| launcher.running())
}

/// There is no Edit menu: its shortcuts would never reach Slint's text fields.
fn menu_bar(updates: bool) -> muda::Result<(Menu, Submenu)> {
    let item = |id: &str, text: &str, enabled: bool, key: Option<&str>| -> muda::Result<MenuItem> {
        let item = MenuItem::with_id(id, text, enabled, None);
        item.set_key_accelerator(
            key.map(|key| KeyAccelerator::new(Modifiers::META, Key::Character(key.into()))),
        )?;
        Ok(item)
    };
    let app = Submenu::with_items(
        "Mako Client",
        true,
        &[
            &PredefinedMenuItem::about(Some("About Mako Client"), None),
            &item(UPDATES, "Check for Updates…", updates, None)?,
            &PredefinedMenuItem::separator(),
            &item(SETTINGS, "Settings…", true, Some(","))?,
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::services(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(Some("Hide Mako Client")),
            &PredefinedMenuItem::hide_others(None),
            &PredefinedMenuItem::show_all(None),
            &PredefinedMenuItem::separator(),
            &item(QUIT, "Quit Mako Client", true, Some("q"))?,
        ],
    )?;
    let window = Submenu::with_items(
        "Window",
        true,
        &[
            &item(MINIMIZE, "Minimize", true, Some("m"))?,
            &item(ZOOM, "Zoom", true, None)?,
            &item(CLOSE, "Close", true, Some("w"))?,
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::bring_all_to_front(None),
        ],
    )?;
    Ok((Menu::with_items(&[&app, &window])?, window))
}

#[derive(Default)]
struct Handler {
    menu: Option<(Menu, Submenu)>,
    menu_replaced: bool,
    active: bool,
}

impl Handler {
    /// Slint puts its own menu back each time the window becomes active.
    fn show_menu(&mut self, launcher: &Handle) {
        if self.menu.is_none() {
            let updates =
                launcher::lock(launcher).is_ok_and(|launcher| launcher.updates().enabled());
            match menu_bar(updates) {
                Ok(menu) => self.menu = Some(menu),
                Err(error) => eprintln!("Could not make the menu bar: {error}"),
            }
        }
        if let Some((menu, window)) = &self.menu {
            menu.init_for_nsapp();
            window.set_as_windows_menu_for_nsapp();
        }
    }
}

impl CustomApplicationHandler for Handler {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) -> EventResult {
        placement::before_first_window(event_loop);
        EventResult::Propagate
    }

    fn window_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        _winit_window: Option<&WinitWindow>,
        _slint_window: Option<&slint::Window>,
        event: &WinitEvent,
    ) -> EventResult {
        self.menu_replaced |= matches!(event, WinitEvent::Focused(true));
        EventResult::Propagate
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) -> EventResult {
        let (Some((app, launcher)), Some(mtm)) = (APP.get(), MainThreadMarker::new()) else {
            return EventResult::Propagate;
        };
        if std::mem::take(&mut self.menu_replaced) {
            self.show_menu(launcher);
        }
        // winit does not pass on a click on the Dock icon, but the app becomes active with it.
        let active = NSApplication::sharedApplication(mtm).isActive();
        if active
            && !self.active
            && let Some(app) = app.upgrade()
            && !app.window().is_visible()
        {
            let _ = app
                .as_weak()
                .upgrade_in_event_loop(|app| pages::show_window(&app));
        }
        self.active = active;
        EventResult::Propagate
    }

    /// macOS ends the process right after this when the player quits from the Dock. The game still writes its log
    /// to the launcher and asks it for the account, so the launcher waits for it, without a window or Dock icon.
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) -> EventResult {
        let Some((app, launcher)) = APP.get() else {
            return EventResult::Propagate;
        };
        if game_runs(launcher) {
            if let Some(app) = app.upgrade() {
                let _ = app.hide();
            }
            if let Some(mtm) = MainThreadMarker::new() {
                NSApplication::sharedApplication(mtm)
                    .setActivationPolicy(NSApplicationActivationPolicy::Accessory);
            }
            while game_runs(launcher) {
                std::thread::sleep(GAME_POLL);
            }
        }
        EventResult::Propagate
    }
}
