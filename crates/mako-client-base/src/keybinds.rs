use winit::event::MouseButton;
use winit::keyboard::KeyCode;

const MOUSE_BASE: i32 = -100;
const MAX_MOUSE_BUTTONS: u8 = 16;
pub const RESERVED_CODE: i32 = 54;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bind {
    None,
    Key(KeyCode),
    Mouse(u8),
}

const KEYS: &[(KeyCode, i32, &str)] = &[
    (KeyCode::Escape, 1, "ESCAPE"),
    (KeyCode::Digit1, 2, "1"),
    (KeyCode::Digit2, 3, "2"),
    (KeyCode::Digit3, 4, "3"),
    (KeyCode::Digit4, 5, "4"),
    (KeyCode::Digit5, 6, "5"),
    (KeyCode::Digit6, 7, "6"),
    (KeyCode::Digit7, 8, "7"),
    (KeyCode::Digit8, 9, "8"),
    (KeyCode::Digit9, 10, "9"),
    (KeyCode::Digit0, 11, "0"),
    (KeyCode::Minus, 12, "MINUS"),
    (KeyCode::Equal, 13, "EQUALS"),
    (KeyCode::Backspace, 14, "BACK"),
    (KeyCode::Tab, 15, "TAB"),
    (KeyCode::KeyQ, 16, "Q"),
    (KeyCode::KeyW, 17, "W"),
    (KeyCode::KeyE, 18, "E"),
    (KeyCode::KeyR, 19, "R"),
    (KeyCode::KeyT, 20, "T"),
    (KeyCode::KeyY, 21, "Y"),
    (KeyCode::KeyU, 22, "U"),
    (KeyCode::KeyI, 23, "I"),
    (KeyCode::KeyO, 24, "O"),
    (KeyCode::KeyP, 25, "P"),
    (KeyCode::BracketLeft, 26, "LBRACKET"),
    (KeyCode::BracketRight, 27, "RBRACKET"),
    (KeyCode::Enter, 28, "RETURN"),
    (KeyCode::ControlLeft, 29, "LCONTROL"),
    (KeyCode::KeyA, 30, "A"),
    (KeyCode::KeyS, 31, "S"),
    (KeyCode::KeyD, 32, "D"),
    (KeyCode::KeyF, 33, "F"),
    (KeyCode::KeyG, 34, "G"),
    (KeyCode::KeyH, 35, "H"),
    (KeyCode::KeyJ, 36, "J"),
    (KeyCode::KeyK, 37, "K"),
    (KeyCode::KeyL, 38, "L"),
    (KeyCode::Semicolon, 39, "SEMICOLON"),
    (KeyCode::Quote, 40, "APOSTROPHE"),
    (KeyCode::Backquote, 41, "GRAVE"),
    (KeyCode::ShiftLeft, 42, "LSHIFT"),
    (KeyCode::Backslash, 43, "BACKSLASH"),
    (KeyCode::KeyZ, 44, "Z"),
    (KeyCode::KeyX, 45, "X"),
    (KeyCode::KeyC, 46, "C"),
    (KeyCode::KeyV, 47, "V"),
    (KeyCode::KeyB, 48, "B"),
    (KeyCode::KeyN, 49, "N"),
    (KeyCode::KeyM, 50, "M"),
    (KeyCode::Comma, 51, "COMMA"),
    (KeyCode::Period, 52, "PERIOD"),
    (KeyCode::Slash, 53, "SLASH"),
    (KeyCode::ShiftRight, RESERVED_CODE, "RSHIFT"),
    (KeyCode::NumpadMultiply, 55, "MULTIPLY"),
    (KeyCode::AltLeft, 56, "LMENU"),
    (KeyCode::Space, 57, "SPACE"),
    (KeyCode::CapsLock, 58, "CAPITAL"),
    (KeyCode::F1, 59, "F1"),
    (KeyCode::F2, 60, "F2"),
    (KeyCode::F3, 61, "F3"),
    (KeyCode::F4, 62, "F4"),
    (KeyCode::F5, 63, "F5"),
    (KeyCode::F6, 64, "F6"),
    (KeyCode::F7, 65, "F7"),
    (KeyCode::F8, 66, "F8"),
    (KeyCode::F9, 67, "F9"),
    (KeyCode::F10, 68, "F10"),
    (KeyCode::NumLock, 69, "NUMLOCK"),
    (KeyCode::ScrollLock, 70, "SCROLL"),
    (KeyCode::Numpad7, 71, "NUMPAD7"),
    (KeyCode::Numpad8, 72, "NUMPAD8"),
    (KeyCode::Numpad9, 73, "NUMPAD9"),
    (KeyCode::NumpadSubtract, 74, "SUBTRACT"),
    (KeyCode::Numpad4, 75, "NUMPAD4"),
    (KeyCode::Numpad5, 76, "NUMPAD5"),
    (KeyCode::Numpad6, 77, "NUMPAD6"),
    (KeyCode::NumpadAdd, 78, "ADD"),
    (KeyCode::Numpad1, 79, "NUMPAD1"),
    (KeyCode::Numpad2, 80, "NUMPAD2"),
    (KeyCode::Numpad3, 81, "NUMPAD3"),
    (KeyCode::Numpad0, 82, "NUMPAD0"),
    (KeyCode::NumpadDecimal, 83, "DECIMAL"),
    (KeyCode::F11, 87, "F11"),
    (KeyCode::F12, 88, "F12"),
    (KeyCode::F13, 100, "F13"),
    (KeyCode::F14, 101, "F14"),
    (KeyCode::F15, 102, "F15"),
    (KeyCode::F16, 103, "F16"),
    (KeyCode::F17, 104, "F17"),
    (KeyCode::F18, 105, "F18"),
    (KeyCode::F19, 113, "F19"),
    (KeyCode::NumpadEqual, 141, "NUMPADEQUALS"),
    (KeyCode::NumpadEnter, 156, "NUMPADENTER"),
    (KeyCode::ControlRight, 157, "RCONTROL"),
    (KeyCode::NumpadComma, 179, "NUMPADCOMMA"),
    (KeyCode::NumpadDivide, 181, "DIVIDE"),
    (KeyCode::PrintScreen, 183, "SYSRQ"),
    (KeyCode::AltRight, 184, "RMENU"),
    (KeyCode::Pause, 197, "PAUSE"),
    (KeyCode::Home, 199, "HOME"),
    (KeyCode::ArrowUp, 200, "UP"),
    (KeyCode::PageUp, 201, "PRIOR"),
    (KeyCode::ArrowLeft, 203, "LEFT"),
    (KeyCode::ArrowRight, 205, "RIGHT"),
    (KeyCode::End, 207, "END"),
    (KeyCode::ArrowDown, 208, "DOWN"),
    (KeyCode::PageDown, 209, "NEXT"),
    (KeyCode::Insert, 210, "INSERT"),
    (KeyCode::Delete, 211, "DELETE"),
    (KeyCode::SuperLeft, 219, "LMETA"),
    (KeyCode::SuperRight, 220, "RMETA"),
];

impl Bind {
    pub fn key(code: KeyCode) -> Option<Self> {
        KEYS.iter()
            .any(|(k, _, _)| *k == code)
            .then_some(Self::Key(code))
    }

    pub fn mouse(button: MouseButton) -> Option<Self> {
        let index = match button {
            MouseButton::Left => 0,
            MouseButton::Right => 1,
            MouseButton::Middle => 2,
            MouseButton::Back => 3,
            MouseButton::Forward => 4,
            MouseButton::Other(n) => u8::try_from(n).ok()?,
        };
        (index < MAX_MOUSE_BUTTONS).then_some(Self::Mouse(index))
    }

    pub fn code(self) -> i32 {
        match self {
            Self::None => 0,
            Self::Mouse(index) => MOUSE_BASE + i32::from(index),
            Self::Key(key) => KEYS
                .iter()
                .find(|(k, _, _)| *k == key)
                .map_or(0, |(_, code, _)| *code),
        }
    }

    pub fn from_code(code: i32) -> Option<Self> {
        if code == 0 {
            return Some(Self::None);
        }
        if (MOUSE_BASE..MOUSE_BASE + i32::from(MAX_MOUSE_BUTTONS)).contains(&code) {
            return u8::try_from(code - MOUSE_BASE).ok().map(Self::Mouse);
        }
        KEYS.iter()
            .find(|(_, c, _)| *c == code)
            .map(|(key, _, _)| Self::Key(*key))
    }

    pub fn is_reserved(self) -> bool {
        self == Self::Key(KeyCode::ShiftRight)
    }

    pub fn name(self) -> String {
        match self {
            Self::None => "NONE".into(),
            Self::Mouse(index) => format!("Button {}", u32::from(index) + 1),
            Self::Key(key) => KEYS
                .iter()
                .find(|(k, _, _)| *k == key)
                .map_or_else(|| "NONE".into(), |(_, _, name)| (*name).to_string()),
        }
    }
}

pub fn key_label(key: KeyCode) -> String {
    let mut out = String::new();
    write_key_label(&mut out, key);
    out
}

/// Appends the shown name of a key without allocating once `out` has room.
pub fn write_key_label(out: &mut String, key: KeyCode) {
    use std::fmt::Write as _;
    let fixed = match key {
        KeyCode::AltLeft => "Left Alt",
        KeyCode::AltRight => "Right Alt",
        KeyCode::ControlLeft => "Left Ctrl",
        KeyCode::ControlRight => "Right Ctrl",
        KeyCode::ShiftLeft => "Left Shift",
        KeyCode::ShiftRight => "Right Shift",
        KeyCode::SuperLeft if cfg!(target_os = "macos") => "Left Cmd",
        KeyCode::SuperRight if cfg!(target_os = "macos") => "Right Cmd",
        KeyCode::SuperLeft => "Left Super",
        KeyCode::SuperRight => "Right Super",
        KeyCode::CapsLock => "Caps Lock",
        KeyCode::Backquote => "`",
        KeyCode::Minus => "-",
        KeyCode::Equal => "=",
        KeyCode::BracketLeft => "[",
        KeyCode::BracketRight => "]",
        KeyCode::Backslash => "\\",
        KeyCode::Semicolon => ";",
        KeyCode::Quote => "'",
        KeyCode::Comma => ",",
        KeyCode::Period => ".",
        KeyCode::Slash => "/",
        KeyCode::PageUp => "Page Up",
        KeyCode::PageDown => "Page Down",
        _ => "",
    };
    if !fixed.is_empty() {
        out.push_str(fixed);
        return;
    }
    let start = out.len();
    let _ = write!(out, "{key:?}");
    for prefix in ["Key", "Digit", "Arrow"] {
        if out[start..].starts_with(prefix) {
            out.replace_range(start..start + prefix.len(), "");
            return;
        }
    }
    if out[start..].starts_with("Numpad") {
        out.insert(start + "Numpad".len(), ' ');
    }
}

pub fn code_label(code: i32) -> String {
    match Bind::from_code(code) {
        Some(Bind::Mouse(index)) => format!("Mouse {}", u32::from(index) + 1),
        Some(Bind::Key(key)) => key_label(key),
        _ => "None".to_string(),
    }
}

pub fn bind_label(bind: mako_mods::KeyBind) -> String {
    if bind.is_empty() {
        return "None".to_string();
    }
    bind.codes().map(code_label).collect::<Vec<_>>().join(" + ")
}

pub fn input_code(key: Option<KeyCode>, mouse: Option<MouseButton>) -> Option<i32> {
    let bind = match (key, mouse) {
        (Some(key), _) => Bind::key(key)?,
        (None, Some(button)) => Bind::mouse(button)?,
        (None, None) => return None,
    };
    Some(bind.code())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    Gameplay,
    Inventory,
    Misc,
    Movement,
    Multiplayer,
    Stream,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Self::Gameplay => "Gameplay",
            Self::Inventory => "Inventory",
            Self::Misc => "Miscellaneous",
            Self::Movement => "Movement",
            Self::Multiplayer => "Multiplayer",
            Self::Stream => "Streaming",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Attack,
    Use,
    Forward,
    Left,
    Back,
    Right,
    Jump,
    Sneak,
    Sprint,
    Drop,
    Inventory,
    Chat,
    PlayerList,
    PickBlock,
    Command,
    Screenshot,
    TogglePerspective,
    SmoothCamera,
    StreamStartStop,
    StreamPauseUnpause,
    StreamCommercials,
    StreamToggleMic,
    Fullscreen,
    SpectatorOutlines,
    Hotbar(u8),
}

pub const ACTION_COUNT: usize = 33;

impl Action {
    pub const ALL: [Action; ACTION_COUNT] = [
        Self::Attack,
        Self::Use,
        Self::Forward,
        Self::Left,
        Self::Back,
        Self::Right,
        Self::Jump,
        Self::Sneak,
        Self::Sprint,
        Self::Drop,
        Self::Inventory,
        Self::Chat,
        Self::PlayerList,
        Self::PickBlock,
        Self::Command,
        Self::Screenshot,
        Self::TogglePerspective,
        Self::SmoothCamera,
        Self::StreamStartStop,
        Self::StreamPauseUnpause,
        Self::StreamCommercials,
        Self::StreamToggleMic,
        Self::Fullscreen,
        Self::SpectatorOutlines,
        Self::Hotbar(0),
        Self::Hotbar(1),
        Self::Hotbar(2),
        Self::Hotbar(3),
        Self::Hotbar(4),
        Self::Hotbar(5),
        Self::Hotbar(6),
        Self::Hotbar(7),
        Self::Hotbar(8),
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|a| *a == self).unwrap_or(0)
    }

    pub fn id(self) -> String {
        let id = match self {
            Self::Attack => "key.attack",
            Self::Use => "key.use",
            Self::Forward => "key.forward",
            Self::Left => "key.left",
            Self::Back => "key.back",
            Self::Right => "key.right",
            Self::Jump => "key.jump",
            Self::Sneak => "key.sneak",
            Self::Sprint => "key.sprint",
            Self::Drop => "key.drop",
            Self::Inventory => "key.inventory",
            Self::Chat => "key.chat",
            Self::PlayerList => "key.playerlist",
            Self::PickBlock => "key.pickItem",
            Self::Command => "key.command",
            Self::Screenshot => "key.screenshot",
            Self::TogglePerspective => "key.togglePerspective",
            Self::SmoothCamera => "key.smoothCamera",
            Self::StreamStartStop => "key.streamStartStop",
            Self::StreamPauseUnpause => "key.streamPauseUnpause",
            Self::StreamCommercials => "key.streamCommercial",
            Self::StreamToggleMic => "key.streamToggleMic",
            Self::Fullscreen => "key.fullscreen",
            Self::SpectatorOutlines => "key.spectatorOutlines",
            Self::Hotbar(slot) => return format!("key.hotbar.{}", u32::from(slot) + 1),
        };
        id.to_string()
    }

    pub fn label(self) -> String {
        let label = match self {
            Self::Attack => "Attack/Destroy",
            Self::Use => "Use Item/Place Block",
            Self::Forward => "Walk Forwards",
            Self::Left => "Strafe Left",
            Self::Back => "Walk Backwards",
            Self::Right => "Strafe Right",
            Self::Jump => "Jump",
            Self::Sneak => "Sneak",
            Self::Sprint => "Sprint",
            Self::Drop => "Drop Item",
            Self::Inventory => "Inventory",
            Self::Chat => "Open Chat",
            Self::PlayerList => "List Players",
            Self::PickBlock => "Pick Block",
            Self::Command => "Open Command",
            Self::Screenshot => "Take Screenshot",
            Self::TogglePerspective => "Toggle Perspective",
            Self::SmoothCamera => "Toggle Cinematic Camera",
            Self::StreamStartStop => "Start/Stop Stream",
            Self::StreamPauseUnpause => "Pause/Unpause Stream",
            Self::StreamCommercials => "Show Stream Commercials",
            Self::StreamToggleMic => "Push To Talk/Mute",
            Self::Fullscreen => "Toggle Fullscreen",
            Self::SpectatorOutlines => "Highlight Players (Spectators)",
            Self::Hotbar(slot) => return format!("Hotbar Slot {}", u32::from(slot) + 1),
        };
        label.to_string()
    }

    pub fn category(self) -> Category {
        match self {
            Self::Attack | Self::Use | Self::PickBlock | Self::Drop => Category::Gameplay,
            Self::Inventory | Self::Hotbar(_) => Category::Inventory,
            Self::Screenshot
            | Self::TogglePerspective
            | Self::SmoothCamera
            | Self::Fullscreen
            | Self::SpectatorOutlines => Category::Misc,
            Self::Forward
            | Self::Left
            | Self::Back
            | Self::Right
            | Self::Jump
            | Self::Sneak
            | Self::Sprint => Category::Movement,
            Self::Chat | Self::PlayerList | Self::Command => Category::Multiplayer,
            Self::StreamStartStop
            | Self::StreamPauseUnpause
            | Self::StreamCommercials
            | Self::StreamToggleMic => Category::Stream,
        }
    }

    pub fn default_bind(self) -> Bind {
        let code = match self {
            Self::Attack => MOUSE_BASE,
            Self::Use => MOUSE_BASE + 1,
            Self::PickBlock => MOUSE_BASE + 2,
            Self::Forward => 17,
            Self::Left => 30,
            Self::Back => 31,
            Self::Right => 32,
            Self::Jump => 57,
            Self::Sneak => 42,
            Self::Sprint => 29,
            Self::Drop => 16,
            Self::Inventory => 18,
            Self::Chat => 20,
            Self::PlayerList => 15,
            Self::Command => 53,
            Self::Screenshot => 60,
            Self::TogglePerspective => 63,
            Self::SmoothCamera
            | Self::SpectatorOutlines
            | Self::StreamCommercials
            | Self::StreamToggleMic => 0,
            Self::StreamStartStop => 64,
            Self::StreamPauseUnpause => 65,
            Self::Fullscreen => 87,
            Self::Hotbar(slot) => 2 + i32::from(slot),
        };
        Bind::from_code(code).unwrap_or(Bind::None)
    }
}

pub fn sorted_actions() -> Vec<Action> {
    let mut actions = Action::ALL.to_vec();
    actions.sort_by(|a, b| {
        a.category()
            .label()
            .cmp(b.category().label())
            .then_with(|| a.label().cmp(&b.label()))
    });
    actions
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyBinds {
    binds: [Bind; ACTION_COUNT],
}

impl Default for KeyBinds {
    fn default() -> Self {
        Self {
            binds: Action::ALL.map(Action::default_bind),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reserved;

impl KeyBinds {
    pub fn get(&self, action: Action) -> Bind {
        self.binds[action.index()]
    }

    pub fn set(&mut self, action: Action, bind: Bind) -> Result<(), Reserved> {
        if bind.is_reserved() {
            return Err(Reserved);
        }
        self.binds[action.index()] = bind;
        Ok(())
    }

    pub fn reset_all(&mut self) {
        *self = Self::default();
    }

    pub fn is_default(&self, action: Action) -> bool {
        self.get(action) == action.default_bind()
    }

    pub fn all_default(&self) -> bool {
        Action::ALL.iter().all(|a| self.is_default(*a))
    }

    pub fn conflicts(&self, action: Action) -> bool {
        let bind = self.get(action);
        bind != Bind::None
            && Action::ALL
                .iter()
                .any(|other| *other != action && self.get(*other) == bind)
    }

    pub fn action_for(&self, bind: Bind) -> Option<Action> {
        if bind == Bind::None {
            return None;
        }
        Action::ALL
            .iter()
            .rev()
            .find(|a| self.get(**a) == bind)
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_vanilla_codes() {
        let binds = KeyBinds::default();
        let code = |a| binds.get(a).code();
        assert_eq!(code(Action::Forward), 17);
        assert_eq!(code(Action::Left), 30);
        assert_eq!(code(Action::Back), 31);
        assert_eq!(code(Action::Right), 32);
        assert_eq!(code(Action::Jump), 57);
        assert_eq!(code(Action::Sneak), 42);
        assert_eq!(code(Action::Sprint), 29);
        assert_eq!(code(Action::Inventory), 18);
        assert_eq!(code(Action::Drop), 16);
        assert_eq!(code(Action::Chat), 20);
        assert_eq!(code(Action::Command), 53);
        assert_eq!(code(Action::PlayerList), 15);
        assert_eq!(code(Action::PickBlock), -98);
        assert_eq!(code(Action::Attack), -100);
        assert_eq!(code(Action::Use), -99);
        assert_eq!(code(Action::Screenshot), 60);
        assert_eq!(code(Action::TogglePerspective), 63);
        assert_eq!(code(Action::SmoothCamera), 0);
        assert_eq!(code(Action::Fullscreen), 87);
        assert_eq!(code(Action::SpectatorOutlines), 0);
        assert_eq!(code(Action::StreamStartStop), 64);
        assert_eq!(code(Action::StreamPauseUnpause), 65);
        assert_eq!(code(Action::StreamCommercials), 0);
        assert_eq!(code(Action::StreamToggleMic), 0);
        for slot in 0..9u8 {
            assert_eq!(code(Action::Hotbar(slot)), 2 + i32::from(slot));
        }
        assert!(Action::ALL.iter().all(|a| !binds.conflicts(*a)));
        assert!(binds.all_default());
    }

    #[test]
    fn codes_and_names_round_trip() {
        for (key, code, name) in KEYS {
            assert_eq!(Bind::from_code(*code), Some(Bind::Key(*key)));
            assert_eq!(Bind::Key(*key).code(), *code);
            assert_eq!(Bind::Key(*key).name(), *name);
        }
        assert_eq!(Bind::from_code(-100), Some(Bind::Mouse(0)));
        assert_eq!(Bind::Mouse(2).name(), "Button 3");
        assert_eq!(Bind::None.name(), "NONE");
        assert_eq!(Bind::from_code(0), Some(Bind::None));
        assert_eq!(Bind::from_code(-101), None);
        assert_eq!(Bind::from_code(999), None);
        assert_eq!(Bind::key(KeyCode::Fn), None);
        assert_eq!(Bind::mouse(MouseButton::Middle), Some(Bind::Mouse(2)));
        assert_eq!(Bind::mouse(MouseButton::Other(400)), None);
    }

    #[test]
    fn conflicting_binds_are_both_marked_and_the_last_registered_one_wins() {
        let mut binds = KeyBinds::default();
        binds.set(Action::Drop, Bind::Key(KeyCode::KeyW)).unwrap();
        assert!(binds.conflicts(Action::Drop));
        assert!(binds.conflicts(Action::Forward));
        assert!(!binds.conflicts(Action::Jump));
        assert_eq!(
            binds.action_for(Bind::Key(KeyCode::KeyW)),
            Some(Action::Drop)
        );
        binds.set(Action::Drop, Bind::None).unwrap();
        binds.set(Action::SpectatorOutlines, Bind::None).unwrap();
        assert!(!binds.conflicts(Action::Drop));
        assert!(!binds.conflicts(Action::SmoothCamera));
        assert_eq!(binds.action_for(Bind::None), None);
        assert!(!binds.all_default());
        binds.reset_all();
        assert!(binds.all_default());
    }

    #[test]
    fn mod_bind_labels_read_like_other_clients() {
        use mako_mods::KeyBind;
        assert_eq!(bind_label(KeyBind::NONE), "None");
        assert_eq!(bind_label(KeyBind::single(56)), "Left Alt");
        assert_eq!(bind_label(KeyBind::single(46)), "C");
        assert_eq!(bind_label(KeyBind::single(-97)), "Mouse 4");
        assert_eq!(bind_label(KeyBind::combo(29, 46)), "Left Ctrl + C");
        assert_eq!(code_label(2), "1");
        assert_eq!(code_label(200), "Up");
        assert_eq!(code_label(75), "Numpad 4");
        assert_eq!(code_label(59), "F1");
        assert_eq!(code_label(113), "F19");
        let command = if cfg!(target_os = "macos") {
            "Left Cmd"
        } else {
            "Left Super"
        };
        assert_eq!(code_label(219), command);
        assert_eq!(input_code(Some(KeyCode::KeyV), None), Some(47));
        assert_eq!(input_code(None, Some(MouseButton::Forward)), Some(-96));
        assert_eq!(input_code(Some(KeyCode::Fn), None), None);
    }

    #[test]
    fn right_shift_cannot_be_bound() {
        let mut binds = KeyBinds::default();
        assert_eq!(
            binds.set(Action::Jump, Bind::Key(KeyCode::ShiftRight)),
            Err(Reserved)
        );
        assert_eq!(binds.get(Action::Jump), Bind::Key(KeyCode::Space));
        assert!(Bind::from_code(RESERVED_CODE).is_some_and(Bind::is_reserved));
        assert!(Action::ALL.iter().all(|a| !a.default_bind().is_reserved()));
    }

    #[test]
    fn list_is_sorted_by_category_then_name() {
        let sorted = sorted_actions();
        assert_eq!(sorted.len(), ACTION_COUNT);
        assert_eq!(sorted[0], Action::Attack);
        assert_eq!(sorted[1], Action::Drop);
        assert_eq!(sorted[3], Action::Use);
        assert_eq!(sorted[4], Action::Hotbar(0));
        assert_eq!(sorted[13], Action::Inventory);
        let movement: Vec<Action> = sorted
            .iter()
            .copied()
            .filter(|a| a.category() == Category::Movement)
            .collect();
        assert_eq!(
            movement,
            [
                Action::Jump,
                Action::Sneak,
                Action::Sprint,
                Action::Left,
                Action::Right,
                Action::Back,
                Action::Forward
            ]
        );
        assert_eq!(sorted.last(), Some(&Action::StreamStartStop));
    }
}
