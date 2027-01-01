//! Accounts: the chip in the top bar, the account menu and the sign-in dialog.
//!
//! The rules follow `renderAccount`, `accountLabel`, `accountAction` and `launch` in `launcher/app.js`, and the
//! Tauri commands `sign_in`, `cancel_sign_in`, `switch_account` and `remove_account`. The sign-in itself, the
//! keychain names and the roster are `mako_launcher_core::account` (the same code the Tauri launcher runs), so an
//! updated player keeps every account. Nothing here reads or prints a token: the UI only sees names, UUIDs and
//! the 8 by 8 head.
//!
//! Every action that can block runs through `Controller::work` on a worker thread; the results come back with
//! `upgrade_in_event_loop`.

use std::sync::Arc;

use base64::Engine as _;
use mako_launcher_core::account::{self, Phase as AccountPhase, Saved, View};
use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};

use super::Controller;
use super::model::Pending;
use crate::launcher::Snapshot;
use crate::ui::{AccountEntry, AccountState, AppWindow, Page};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub uuid: String,
    pub name: String,
    pub active: bool,
    pub head: Option<String>,
    /// What a click on the active account does while it is not signed in.
    pub detail: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Model {
    pub chip_visible: bool,
    pub label: String,
    pub signed_in: bool,
    /// No account is known and nothing is on its way: the chip stands out as a button.
    pub inviting: bool,
    /// The account is known, but it has to sign in again.
    pub asks: bool,
    /// The head as a `data:image/png;base64,` URL, as the core crate makes it.
    pub head: Option<String>,
    pub entries: Vec<Entry>,
    /// "BETA" or "DEV", and whether it is the orange dev one.
    pub env: Option<(String, bool)>,
    pub busy: bool,
    pub browser: bool,
    pub waiting: bool,
    pub canceling: bool,
    pub user_code: String,
    pub verification: String,
}

/// A dev build with no sign-in configured: the chip shows the offline player name and opens Settings.
pub fn offline_only(view: &View) -> bool {
    view.dev_build && !view.available
}

fn signed_in(view: &View) -> bool {
    matches!(view.phase, AccountPhase::SignedIn { .. })
}

/// `environment` in `app.js`: DEV for a dev build, BETA for a 0.x or pre-release launcher, nothing for a release.
pub fn env_badge(version: &str, dev_build: bool) -> Option<(String, bool)> {
    if dev_build {
        return Some(("DEV".to_owned(), true));
    }
    (version.starts_with("0.") || version.contains('-')).then(|| ("BETA".to_owned(), false))
}

const SIGN_IN: &str = "Sign in";
const SIGNING_IN: &str = "Signing in…";
const SIGN_IN_AGAIN: &str = "Sign in again";
const TRY_AGAIN: &str = "Try again";

fn active(view: &View) -> Option<&account::Listed> {
    view.accounts.iter().find(|listed| listed.active)
}

/// What a click on an account in the menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    Nothing,
    SignIn,
    /// Also for the active account when its last try failed: it uses the saved sign-in again.
    Switch,
}

/// Whether the last check of the active account failed. Its saved sign-in may still be good.
fn has_saved_sign_in(view: &View) -> bool {
    active(view).is_some() && matches!(view.phase, AccountPhase::Failed { .. })
}

fn pick(view: &View, uuid: &str) -> Pick {
    if active(view).is_none_or(|listed| listed.uuid != uuid) {
        return Pick::Switch;
    }
    match view.phase {
        AccountPhase::SignedOut => Pick::SignIn,
        AccountPhase::Failed { .. } => Pick::Switch,
        _ => Pick::Nothing,
    }
}

/// The name on the chip. A known account keeps its name, also when it has to sign in again.
fn label(snapshot: &Snapshot, pending: Pending) -> String {
    let view = &snapshot.account;
    match &view.phase {
        AccountPhase::SignedIn { name, .. } => name.clone(),
        _ if offline_only(view) => snapshot.preferences.player_name.clone(),
        AccountPhase::Starting | AccountPhase::Waiting { .. } | AccountPhase::Browser => {
            SIGNING_IN.to_owned()
        }
        _ if pending == Pending::SignIn => SIGNING_IN.to_owned(),
        phase => match active(view) {
            Some(listed) => listed.name.clone(),
            None if *phase == AccountPhase::Checking => SIGNING_IN.to_owned(),
            None => SIGN_IN.to_owned(),
        },
    }
}

impl Model {
    pub fn build(snapshot: &Snapshot, pending: Pending) -> Self {
        let view = &snapshot.account;
        let (user_code, verification) = match &view.phase {
            AccountPhase::Waiting {
                user_code,
                verification_uri,
            } => (
                user_code.clone(),
                verification_uri
                    .trim_start_matches("https://")
                    .trim_start_matches("www.")
                    .to_owned(),
            ),
            _ => (String::new(), String::new()),
        };
        let detail = match view.phase {
            _ if pending != Pending::Nothing => "",
            AccountPhase::SignedOut => SIGN_IN_AGAIN,
            AccountPhase::Failed { .. } => TRY_AGAIN,
            _ => "",
        };
        let known = active(view);
        let head = match &view.phase {
            AccountPhase::SignedIn { head, .. } => head.clone(),
            _ => None,
        }
        .or_else(|| known.and_then(|listed| listed.head.clone()));
        Self {
            chip_visible: view.available || view.dev_build,
            label: label(snapshot, pending),
            signed_in: signed_in(view),
            inviting: !offline_only(view) && label(snapshot, pending) == SIGN_IN,
            asks: known.is_some() && !detail.is_empty(),
            entries: view
                .accounts
                .iter()
                .map(|listed| Entry {
                    uuid: listed.uuid.clone(),
                    name: listed.name.clone(),
                    active: listed.active,
                    head: if listed.active {
                        head.clone()
                    } else {
                        listed.head.clone()
                    },
                    detail: if listed.active { detail } else { "" },
                })
                .collect(),
            head,
            env: env_badge(crate::VERSION, view.dev_build),
            busy: pending == Pending::SignIn
                || matches!(view.phase, AccountPhase::Starting | AccountPhase::Checking),
            browser: matches!(view.phase, AccountPhase::Browser),
            waiting: matches!(view.phase, AccountPhase::Waiting { .. }),
            canceling: pending == Pending::CancelSignIn,
            user_code,
            verification,
        }
    }
}

/// The RGBA pixels of a head URL from the core crate.
fn decode_head(url: &str) -> Option<(u32, u32, Vec<u8>)> {
    let data = url.strip_prefix("data:image/png;base64,")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    let image = mako_assets::decode_png(&bytes).ok()?;
    Some((image.width, image.height, image.rgba))
}

fn picture(head: Option<&str>) -> Option<Image> {
    let (width, height, rgba) = head.and_then(decode_head)?;
    let pixels = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&rgba, width, height);
    Some(Image::from_rgba8(pixels))
}

/// Copies the account model into the Slint properties. Runs on the main thread.
pub fn apply(app: &AppWindow, model: &Model) {
    let state = app.global::<AccountState>();
    state.set_chip_visible(model.chip_visible);
    state.set_label(model.label.as_str().into());
    state.set_signed_in(model.signed_in);
    state.set_inviting(model.inviting);
    state.set_asks(model.asks);
    let head = picture(model.head.as_deref());
    state.set_has_head(head.is_some());
    if let Some(head) = head {
        state.set_head(head);
    }
    let entries: Vec<AccountEntry> = model
        .entries
        .iter()
        .map(|entry| {
            let head = picture(entry.head.as_deref());
            AccountEntry {
                uuid: entry.uuid.as_str().into(),
                name: entry.name.as_str().into(),
                active: entry.active,
                detail: entry.detail.into(),
                has_head: head.is_some(),
                head: head.unwrap_or_default(),
            }
        })
        .collect();
    if entries.is_empty() {
        state.set_menu_open(false);
    }
    state.set_entries(ModelRc::new(VecModel::from(entries)));
    let (badge, dev) = model
        .env
        .as_ref()
        .map_or(("", false), |(text, dev)| (text.as_str(), *dev));
    state.set_env_badge(badge.into());
    state.set_env_dev(dev);
    state.set_busy(model.busy);
    state.set_browser(model.browser);
    state.set_waiting(model.waiting);
    state.set_canceling(model.canceling);
    state.set_user_code(model.user_code.as_str().into());
    state.set_verification(model.verification.as_str().into());
}

/// Connects the chip, the menu and the dialog to the controller. Main thread, before the event loop starts.
pub fn attach(controller: &Arc<Controller>, app: &AppWindow) {
    let state = app.global::<AccountState>();
    state.on_chip_clicked({
        let controller = controller.clone();
        move || controller.chip_clicked()
    });
    state.on_sign_in({
        let controller = controller.clone();
        move || controller.sign_in(false)
    });
    state.on_sign_in_link({
        let controller = controller.clone();
        move || controller.sign_in(true)
    });
    state.on_cancel_sign_in({
        let controller = controller.clone();
        move || controller.cancel_sign_in()
    });
    state.on_switch_account({
        let controller = controller.clone();
        move |uuid| controller.switch_account(uuid.as_str().to_owned())
    });
    state.on_remove_account({
        let controller = controller.clone();
        move |uuid| controller.remove_account(uuid.as_str().to_owned())
    });
    state.on_add_account({
        let controller = controller.clone();
        move || controller.add_account()
    });
}

impl Controller {
    fn view(&self) -> Option<View> {
        self.last
            .lock()
            .ok()
            .and_then(|last| last.as_ref().map(|snapshot| snapshot.account.clone()))
    }

    fn in_window(&self, change: impl FnOnce(&AppWindow) + Send + 'static) {
        let _ = self.window.upgrade_in_event_loop(move |app| change(&app));
    }

    /// The chip: the menu when there are accounts, Settings for the offline player name of a dev build, the
    /// sign-in dialog otherwise (`#account-button` in `app.js`).
    pub(super) fn chip_clicked(self: &Arc<Self>) {
        let Some(view) = self.view() else {
            return;
        };
        self.in_window(move |app| {
            let state = app.global::<AccountState>();
            if !view.accounts.is_empty() {
                state.set_menu_open(!state.get_menu_open());
            } else if offline_only(&view) {
                // The player name is in the Developer part of About; other builds open Settings as it was.
                let settings = app.global::<crate::ui::SettingsState>();
                if settings.get_dev_build() {
                    settings.set_section(5);
                }
                app.set_page(Page::Settings);
            } else {
                state.set_dialog_open(true);
            }
        });
    }

    pub(super) fn open_dialog(&self) {
        self.in_window(|app| app.global::<AccountState>().set_dialog_open(true));
    }

    pub(super) fn close_dialog(&self) {
        self.in_window(|app| app.global::<AccountState>().set_dialog_open(false));
    }

    pub(super) fn sign_in(self: &Arc<Self>, via_link: bool) {
        let window = self.window.clone();
        self.work(Pending::SignIn, move |handle| {
            let accounts = crate::launcher::lock(handle)?.accounts_for_change()?;
            let launcher = handle.clone();
            accounts
                .sign_in(via_link, move || {
                    super::return_from_browser(&window, &launcher)
                })
                .map_err(anyhow::Error::msg)?;
            Ok(None)
        });
    }

    pub(super) fn cancel_sign_in(self: &Arc<Self>) {
        self.work(Pending::CancelSignIn, |handle| {
            crate::launcher::lock(handle)?.accounts().cancel_sign_in();
            Ok(Some("Sign-in canceled.".into()))
        });
    }

    pub(super) fn switch_account(self: &Arc<Self>, uuid: String) {
        self.in_window(|app| app.global::<AccountState>().set_menu_open(false));
        let Some(view) = self.view() else {
            return;
        };
        match pick(&view, &uuid) {
            Pick::Nothing => return,
            Pick::SignIn => return self.add_account(),
            Pick::Switch => {}
        }
        let changed = active(&view).is_none_or(|listed| listed.uuid != uuid);
        self.work(Pending::Account, move |handle| {
            let accounts = crate::launcher::lock(handle)?.accounts_for_change()?;
            accounts.switch_account(&uuid).map_err(anyhow::Error::msg)?;
            Ok(changed.then(|| "Account changed.".into()))
        });
    }

    pub(super) fn remove_account(self: &Arc<Self>, uuid: String) {
        self.in_window(|app| app.global::<AccountState>().set_menu_open(false));
        self.work(Pending::Account, move |handle| {
            let accounts = crate::launcher::lock(handle)?.accounts_for_change()?;
            accounts.remove_account(&uuid).map_err(anyhow::Error::msg)?;
            Ok(Some("Account removed.".into()))
        });
    }

    /// "Add account" and "Sign in again": starts a browser sign-in and shows the dialog, which keeps the account
    /// that is active until the new one is signed in.
    pub(super) fn add_account(self: &Arc<Self>) {
        self.in_window(|app| app.global::<AccountState>().set_menu_open(false));
        self.sign_in(false);
        self.open_dialog();
    }

    /// Runs on every new snapshot. Closes the dialog when a sign-in finishes, and starts the game that was waiting
    /// for it (`resumeLaunch` in `app.js`).
    pub(super) fn follow_sign_in(self: &Arc<Self>, before: Option<&Snapshot>, now: &Snapshot) {
        let was = before.is_some_and(|snapshot| signed_in(&snapshot.account));
        let is = signed_in(&now.account);
        if is && !was {
            self.close_dialog();
        }
        let Ok(mut ui) = self.ui.lock() else {
            return;
        };
        if !ui.launch_after_sign_in || ui.pending != Pending::Nothing {
            return;
        }
        match now.account.phase {
            AccountPhase::SignedIn { .. } => {
                ui.launch_after_sign_in = false;
                drop(ui);
                self.resume_launch();
            }
            AccountPhase::SignedOut | AccountPhase::Failed { .. } => {
                ui.launch_after_sign_in = false;
            }
            _ => {}
        }
    }

    /// Play was pressed with nobody signed in. A saved sign-in that failed, for example because the computer had no
    /// internet yet, is tried again first; the browser opens only when that does not help.
    pub(super) fn sign_in_then_launch(self: &Arc<Self>) {
        if !self.view().is_some_and(|view| has_saved_sign_in(&view)) {
            return self.sign_in_in_browser_then_launch();
        }
        if !self.begin(Pending::Launching) {
            return;
        }
        let controller = self.clone();
        std::thread::spawn(move || {
            let saved = crate::launcher::lock(&controller.launcher)
                .and_then(|mut launcher| launcher.accounts_for_change())
                .map(|accounts| accounts.retry_saved());
            controller.refresh();
            match saved {
                Ok(Saved::Works) => {
                    controller.finish(Ok(None));
                    if controller.view().is_some_and(|view| signed_in(&view)) {
                        controller.resume_launch();
                    }
                }
                Ok(Saved::Later(text)) => controller.finish(Err(anyhow::Error::msg(text))),
                Ok(Saved::SignInAgain) => {
                    controller.finish(Ok(None));
                    controller.sign_in_in_browser_then_launch();
                }
                Err(error) => controller.finish(Err(error)),
            }
        });
    }

    /// Shows the dialog and starts the browser sign-in; the game starts when it is done.
    fn sign_in_in_browser_then_launch(self: &Arc<Self>) {
        self.set_ui(|ui| ui.launch_after_sign_in = true);
        self.open_dialog();
        let idle = self.view().is_some_and(|view| {
            matches!(
                view.phase,
                AccountPhase::SignedOut | AccountPhase::Failed { .. }
            )
        });
        if idle {
            self.sign_in(false);
        }
    }
}

/// A head the way the core crate makes it, for the screenshot fixtures: an original 8 by 8 picture, with other hair
/// and eyes for every account.
pub fn stand_in_head(index: usize) -> Option<String> {
    let hair = [
        [[0x0b, 0x2b, 0x5c], [0x15, 0x54, 0xa8], [0x1e, 0x3a, 0x8a]],
        [[0x5a, 0x2c, 0x14], [0x8c, 0x4a, 0x22], [0x2f, 0x6b, 0x3f]],
        [[0x26, 0x26, 0x2c], [0x45, 0x45, 0x50], [0x6b, 0x3f, 0x8a]],
    ][index % 3];
    let colors: [[u8; 3]; 5] = [
        hair[0],
        hair[1],
        [0xd9, 0xa5, 0x7f],
        hair[2],
        [0x9a, 0x5b, 0x47],
    ];
    let rows = [
        "00000000", "01111110", "12222221", "23322332", "22222222", "22244222", "22222222",
        "22222222",
    ];
    let mut rgba = Vec::with_capacity(8 * 8 * 4);
    for row in rows {
        for cell in row.bytes() {
            let [red, green, blue] = colors[usize::from(cell - b'0')];
            rgba.extend_from_slice(&[red, green, blue, 255]);
        }
    }
    let png = mako_assets::encode_png(&mako_assets::Image {
        width: 8,
        height: 8,
        rgba,
    })
    .ok()?;
    Some(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    ))
}

/// A signed-in view with the given names; the first one is active.
pub fn fixture_view(names: &[&str]) -> View {
    let listed = names
        .iter()
        .enumerate()
        .map(|(index, name)| account::Listed {
            uuid: format!("00000000-0000-0000-0000-00000000000{index}"),
            name: (*name).to_owned(),
            active: index == 0,
            head: stand_in_head(index),
        })
        .collect::<Vec<_>>();
    let first = listed.first().cloned();
    View {
        available: true,
        accounts: listed,
        dev_build: false,
        warning: None,
        beta: mako_launcher_core::beta::View {
            state: mako_launcher_core::beta::State::Open,
            offline: false,
        },
        phase: match first {
            Some(first) => AccountPhase::SignedIn {
                name: first.name,
                uuid: first.uuid,
                head: stand_in_head(0),
            },
            None => AccountPhase::SignedOut,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::super::model::tests::snapshot;
    use super::*;

    fn signed_in_snapshot(names: &[&str]) -> Snapshot {
        let mut state = snapshot();
        state.account = fixture_view(names);
        state
    }

    #[test]
    fn the_label_follows_the_phase() {
        let mut state = snapshot();
        assert_eq!(label(&state, Pending::Nothing), "Sign in");
        assert_eq!(label(&state, Pending::SignIn), "Signing in…");
        for phase in [
            AccountPhase::Starting,
            AccountPhase::Browser,
            AccountPhase::Checking,
            AccountPhase::Waiting {
                user_code: "A".into(),
                verification_uri: "https://www.microsoft.com/link".into(),
            },
        ] {
            state.account.phase = phase;
            assert_eq!(label(&state, Pending::Nothing), "Signing in…");
        }
        state.account.phase = AccountPhase::Failed {
            message: "x".into(),
        };
        assert_eq!(label(&state, Pending::Nothing), "Sign in");
        assert_eq!(
            label(&signed_in_snapshot(&["Alex"]), Pending::Nothing),
            "Alex"
        );
    }

    #[test]
    fn a_dev_build_without_sign_in_shows_the_player_name() {
        let mut state = snapshot();
        state.account.dev_build = true;
        state.account.available = false;
        assert!(offline_only(&state.account));
        assert_eq!(label(&state, Pending::Nothing), "MakoDev");
        assert!(Model::build(&state, Pending::Nothing).chip_visible);
        state.account.dev_build = false;
        assert!(!Model::build(&state, Pending::Nothing).chip_visible);
    }

    #[test]
    fn the_dialog_follows_the_sign_in_phase() {
        let mut state = snapshot();
        state.account.phase = AccountPhase::Waiting {
            user_code: "ABCD-1234".into(),
            verification_uri: "https://www.microsoft.com/link".into(),
        };
        let model = Model::build(&state, Pending::Nothing);
        assert!(model.waiting && !model.browser);
        assert_eq!(model.user_code, "ABCD-1234");
        assert_eq!(model.verification, "microsoft.com/link");
        state.account.phase = AccountPhase::Browser;
        let model = Model::build(&state, Pending::CancelSignIn);
        assert!(model.browser && model.canceling && !model.waiting);
        state.account.phase = AccountPhase::Checking;
        assert!(Model::build(&state, Pending::Nothing).busy);
        assert!(Model::build(&snapshot(), Pending::SignIn).busy);
        assert!(!Model::build(&snapshot(), Pending::Nothing).busy);
    }

    #[test]
    fn the_chip_invites_only_players_who_have_to_sign_in() {
        let inviting = |state: &Snapshot, pending| Model::build(state, pending).inviting;
        assert!(inviting(&snapshot(), Pending::Nothing));
        assert!(!inviting(&snapshot(), Pending::SignIn));
        assert!(!inviting(&signed_in_snapshot(&["Alex"]), Pending::Nothing));
        let mut state = snapshot();
        state.account.phase = AccountPhase::Browser;
        assert!(!inviting(&state, Pending::Nothing));
        // The offline player name of a dev build stays a plain name.
        let mut state = snapshot();
        state.account.dev_build = true;
        state.account.available = false;
        assert!(!inviting(&state, Pending::Nothing));
    }

    #[test]
    fn a_known_account_keeps_its_name_and_head_when_the_sign_in_is_gone() {
        let mut state = signed_in_snapshot(&["Alex", "Sam"]);
        for (phase, detail) in [
            (AccountPhase::SignedOut, SIGN_IN_AGAIN),
            (
                AccountPhase::Failed {
                    message: "offline".into(),
                },
                TRY_AGAIN,
            ),
        ] {
            state.account.phase = phase;
            let model = Model::build(&state, Pending::Nothing);
            assert_eq!(model.label, "Alex");
            assert_eq!(model.head, state.account.accounts[0].head);
            assert!(model.head.is_some() && model.asks && !model.inviting && !model.signed_in);
            let details: Vec<_> = model.entries.iter().map(|entry| entry.detail).collect();
            assert_eq!(details, [detail, ""]);
        }
        state.account.phase = AccountPhase::Checking;
        let model = Model::build(&state, Pending::Nothing);
        assert_eq!((model.label.as_str(), model.asks), ("Alex", false));
        state.account.phase = AccountPhase::Browser;
        let model = Model::build(&state, Pending::Nothing);
        assert_eq!((model.label.as_str(), model.asks), ("Signing in…", false));
        assert!(model.head.is_some());
        let model = Model::build(&signed_in_snapshot(&["Alex"]), Pending::Nothing);
        assert!(!model.asks && model.entries[0].detail.is_empty());
    }

    #[test]
    fn a_click_on_the_active_account_signs_in_only_when_it_has_to() {
        let mut view = fixture_view(&["Alex", "Sam"]);
        let ids: Vec<_> = view.accounts.iter().map(|a| a.uuid.clone()).collect();
        assert_eq!(pick(&view, &ids[0]), Pick::Nothing);
        assert_eq!(pick(&view, &ids[1]), Pick::Switch);
        view.phase = AccountPhase::SignedOut;
        assert_eq!(pick(&view, &ids[0]), Pick::SignIn);
        assert_eq!(pick(&view, &ids[1]), Pick::Switch);
        view.phase = AccountPhase::Failed {
            message: "offline".into(),
        };
        assert_eq!(
            pick(&view, &ids[0]),
            Pick::Switch,
            "tries the saved one again"
        );
        view.phase = AccountPhase::Checking;
        assert_eq!(pick(&view, &ids[0]), Pick::Nothing);
    }

    #[test]
    fn play_tries_a_saved_sign_in_that_failed_before_the_browser() {
        let mut view = fixture_view(&["Alex", "Sam"]);
        assert!(!has_saved_sign_in(&view), "signed in");
        view.phase = AccountPhase::SignedOut;
        assert!(!has_saved_sign_in(&view), "no saved sign-in is left");
        view.phase = AccountPhase::Failed {
            message: "offline".into(),
        };
        assert!(has_saved_sign_in(&view));
        view.accounts.clear();
        assert!(!has_saved_sign_in(&view), "the first sign-in failed");
    }

    #[test]
    fn every_account_in_the_menu_has_its_own_head() {
        let model = Model::build(&signed_in_snapshot(&["Alex", "Sam"]), Pending::Nothing);
        let heads: Vec<_> = model.entries.iter().map(|entry| &entry.head).collect();
        assert!(heads.iter().all(|head| head.is_some()));
        assert_ne!(heads[0], heads[1]);
    }

    #[test]
    fn several_accounts_list_with_the_active_one_marked() {
        let model = Model::build(
            &signed_in_snapshot(&["Alex", "Sam", "Kim"]),
            Pending::Nothing,
        );
        let names: Vec<_> = model
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(names, ["Alex", "Sam", "Kim"]);
        assert_eq!(
            model
                .entries
                .iter()
                .map(|entry| entry.active)
                .collect::<Vec<_>>(),
            [true, false, false]
        );
        assert!(model.signed_in && model.head.is_some());
    }

    #[test]
    fn the_environment_badge() {
        assert_eq!(env_badge("0.1.28", false), Some(("BETA".into(), false)));
        assert_eq!(env_badge("1.0.0-rc.1", false), Some(("BETA".into(), false)));
        assert_eq!(env_badge("1.0.0", false), None);
        assert_eq!(env_badge("1.0.0", true), Some(("DEV".into(), true)));
    }

    #[test]
    fn the_stand_in_head_decodes() {
        let head = stand_in_head(0);
        let decoded = head.as_deref().and_then(decode_head);
        assert!(decoded.is_some_and(|(width, height, rgba)| {
            (width, height) == (8, 8) && rgba.len() == 8 * 8 * 4
        }));
        assert!(decode_head("data:image/png;base64,@@@").is_none());
        assert!(decode_head("https://example.com/head.png").is_none());
    }
}
