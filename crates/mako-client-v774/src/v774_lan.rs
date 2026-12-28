//! The LAN World screen behind Open to LAN: what others may do in the player's own world, and the
//! port. Places, colours and the order of the modes are from the real 1.21.11 client
//! (`1.21.11-screens-lan`, run 52335791051).

use std::net::{Ipv4Addr, TcpListener};

use mako_integrated_server::v774::{Guests, PlayerMode};
use mako_render::{Ui, rgb};
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use crate::v774_chat::{FlatSpan, draw_tooltip, wrap_spans};
use crate::v774_edit::{Field, Mods};
use crate::v774_focus::{Way, step};
use crate::v774_options::{Lang, draw_button, draw_text_at, shadowed};
use crate::widgets::Rect;

const WHITE: u32 = 0xffffff;
const EDGE: u32 = 0xa0a0a0;
const TEXT: u32 = 0xe0e0e0;
const WRONG: u32 = 0xdf5050;
const HINT: u32 = 0x555555;
const WIDTH: f32 = 150.0;
const HEIGHT: f32 = 20.0;
const TITLE_Y: f32 = 50.0;
const OTHERS_Y: f32 = 82.0;
const SETTINGS_Y: f32 = 100.0;
const PORT_LABEL_Y: f32 = 142.0;
const PORT_Y: f32 = 160.0;
const PORTS: std::ops::RangeInclusive<u16> = 1024..=65535;
const MAX_TEXT: usize = 32;
const TOOLTIP_W: f32 = 170.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Mode,
    Commands,
    Port,
    Start,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanAction {
    None,
    Cancel,
    /// Open the world on this port.
    Start(Guests, u16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Port {
    Good(u16),
    Invalid,
    Taken,
}

#[derive(Debug)]
pub struct LanScreen {
    guests: Guests,
    text: Field,
    port: Port,
    /// The port for an empty box, which shows it in grey.
    free: u16,
    focus: Option<Part>,
    /// A key pressed a button.
    clicked: bool,
}

impl LanScreen {
    /// `guests` as the world has it for its owner.
    pub fn new(guests: Guests) -> Self {
        let free = free_port().unwrap_or(mako_integrated_server::v774::DEFAULT_PORT);
        Self {
            guests,
            text: Field::new(MAX_TEXT),
            port: Port::Good(free),
            free,
            focus: None,
            clicked: false,
        }
    }

    /// Whether the box takes this key.
    pub fn writes(&self, code: KeyCode) -> bool {
        self.focus == Some(Part::Port)
            && !matches!(
                code,
                KeyCode::Escape | KeyCode::Tab | KeyCode::ArrowUp | KeyCode::ArrowDown
            )
    }

    /// Whether a key pressed a button since the last call.
    pub fn take_click(&mut self) -> bool {
        std::mem::take(&mut self.clicked)
    }

    fn parts((w, h): (f32, f32)) -> [(Part, Rect); 5] {
        let centre = (w / 2.0).floor();
        let at = |x: f32, y: f32| Rect::new(centre + x, y, WIDTH, HEIGHT);
        [
            (Part::Mode, at(-155.0, SETTINGS_Y)),
            (Part::Commands, at(5.0, SETTINGS_Y)),
            (Part::Port, at(-75.0, PORT_Y)),
            (Part::Start, at(-155.0, h - 28.0)),
            (Part::Cancel, at(5.0, h - 28.0)),
        ]
    }

    pub fn press(
        &mut self,
        button: MouseButton,
        cursor: (f32, f32),
        size: (f32, f32),
    ) -> LanAction {
        if button != MouseButton::Left {
            return LanAction::None;
        }
        let hit = Self::parts(size)
            .into_iter()
            .find(|(_, rect)| rect.contains(cursor));
        let Some((part, _)) = hit.filter(|(part, _)| self.works(*part)) else {
            return LanAction::None;
        };
        self.focus = Some(part);
        self.activate(part)
    }

    fn works(&self, part: Part) -> bool {
        part != Part::Start || matches!(self.port, Port::Good(_))
    }

    fn activate(&mut self, part: Part) -> LanAction {
        match (part, self.port) {
            (Part::Mode, _) => self.guests.mode = next_mode(self.guests.mode),
            (Part::Commands, _) => self.guests.commands = !self.guests.commands,
            (Part::Start, Port::Good(port)) => return LanAction::Start(self.guests, port),
            (Part::Cancel, _) => return LanAction::Cancel,
            _ => {}
        }
        LanAction::None
    }

    pub fn key(
        &mut self,
        code: KeyCode,
        typed: Option<&str>,
        mods: Mods,
        size: (f32, f32),
    ) -> LanAction {
        let writing = self.focus == Some(Part::Port);
        let way = Way::of(code, mods.shift)
            .filter(|way| !writing || !matches!(way, Way::Left | Way::Right));
        if code == KeyCode::Escape {
            return LanAction::Cancel;
        }
        if let Some(way) = way {
            let mut parts = Self::parts(size).to_vec();
            parts.retain(|(part, _)| self.works(*part));
            self.focus = step(&parts, self.focus, way).or(self.focus);
        } else if writing {
            if self.text.key(code, typed, mods) {
                self.read_port();
            }
        } else if matches!(code, KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space)
            && let Some(part) = self.focus
        {
            self.clicked = true;
            return self.activate(part);
        }
        LanAction::None
    }

    fn read_port(&mut self) {
        let text = self.text.text();
        self.port = if text.is_empty() {
            Port::Good(self.free)
        } else {
            match text.parse().ok().filter(|port| PORTS.contains(port)) {
                Some(port) if is_free(port) => Port::Good(port),
                Some(_) => Port::Taken,
                None => Port::Invalid,
            }
        };
    }

    /// The port could not be opened after all.
    pub fn refused(&mut self) {
        self.port = Port::Taken;
    }

    pub fn draw(&self, ui: &mut Ui, cursor: (f32, f32), lang: &Lang) {
        let tr = |key: &str, english: &'static str| {
            lang.get(key)
                .map_or_else(|| english.to_owned(), String::clone)
        };
        draw_text_at(ui, TITLE_Y, &tr("lanServer.title", "LAN World"), WHITE);
        let others = tr("lanServer.otherPlayers", "Settings for Other Players");
        draw_text_at(ui, OTHERS_Y, &others, WHITE);
        let port = tr("lanServer.port", "Port Number");
        draw_text_at(ui, PORT_LABEL_Y, &port, WHITE);
        let size = ui.size();
        for (part, rect) in Self::parts(size) {
            let label = match part {
                Part::Port => {
                    self.draw_port(ui, rect);
                    continue;
                }
                Part::Mode => {
                    let (key, name) = mode_name(self.guests.mode);
                    let name = tr(&format!("selectWorld.gameMode.{key}"), name);
                    format!("{}: {name}", tr("selectWorld.gameMode", "Game Mode"))
                }
                Part::Commands => {
                    let state = if self.guests.commands {
                        tr("options.on", "ON")
                    } else {
                        tr("options.off", "OFF")
                    };
                    let name = tr("selectWorld.allowCommands.new", "Allow Commands");
                    format!("{name}: {state}")
                }
                Part::Start => tr("lanServer.start", "Start LAN World"),
                Part::Cancel => tr("gui.cancel", "Cancel"),
            };
            let works = self.works(part);
            let lit = rect.contains(cursor) || self.focus == Some(part);
            draw_button(ui, rect, &label, works, works && lit, TEXT);
        }
        let ports = [*PORTS.start(), *PORTS.end()].map(|port| port.to_string());
        let problem = match self.port {
            Port::Good(_) => return,
            Port::Invalid => tr(
                "lanServer.port.invalid.new",
                "Not a valid port.\nLeave the edit box empty or enter a number between %s and %s.",
            ),
            Port::Taken => tr(
                "lanServer.port.unavailable.new",
                "Port not available.\nLeave the edit box empty or enter a different number between %s and %s.",
            ),
        };
        let problem = problem
            .replacen("%s", &ports[0], 1)
            .replacen("%s", &ports[1], 1);
        let rect = Self::parts(size)[2].1;
        let x = if rect.contains(cursor) {
            cursor.0
        } else if self.focus == Some(Part::Port) {
            rect.x - 9.0
        } else {
            return;
        };
        let mut lines = Vec::new();
        for line in problem.lines() {
            let span = FlatSpan {
                events: None,
                text: line.to_owned(),
                color: WHITE,
                bold: false,
                marks: 0,
            };
            lines.extend(wrap_spans(ui, &[span], TOOLTIP_W));
        }
        draw_tooltip(ui, &lines, (x, rect.y + rect.h + 16.0));
    }

    fn draw_port(&self, ui: &mut Ui, rect: Rect) {
        let focused = self.focus == Some(Part::Port);
        let edge = if focused { WHITE } else { EDGE };
        ui.rect(rect.x, rect.y, rect.w, rect.h, rgb(edge), 0.0);
        let inside = (rect.x + 1.0, rect.y + 1.0, rect.w - 2.0, rect.h - 2.0);
        ui.rect(inside.0, inside.1, inside.2, inside.3, rgb(0), 0.0);
        let (x, y) = (rect.x + 4.0, rect.y + 6.0);
        if self.text.text().is_empty() && !focused {
            shadowed(ui, x, y, &self.free.to_string(), HINT);
            return;
        }
        let color = if matches!(self.port, Port::Good(_)) {
            TEXT
        } else {
            WRONG
        };
        let place = (x, y, rect.w - 8.0, 11.0);
        self.text.draw(ui, place, color, 0, focused);
    }
}

fn next_mode(mode: PlayerMode) -> PlayerMode {
    match mode {
        PlayerMode::Survival => PlayerMode::Spectator,
        PlayerMode::Spectator => PlayerMode::Creative,
        PlayerMode::Creative => PlayerMode::Adventure,
        PlayerMode::Adventure => PlayerMode::Survival,
    }
}

fn mode_name(mode: PlayerMode) -> (&'static str, &'static str) {
    match mode {
        PlayerMode::Survival => ("survival", "Survival"),
        PlayerMode::Creative => ("creative", "Creative"),
        PlayerMode::Adventure => ("adventure", "Adventure"),
        PlayerMode::Spectator => ("spectator", "Spectator"),
    }
}

fn free_port() -> Option<u16> {
    let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    Some(listener.local_addr().ok()?.port())
}

fn is_free(port: u16) -> bool {
    TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f32, f32) = (427.0, 240.0);
    const OWNER: Guests = Guests {
        mode: PlayerMode::Survival,
        commands: true,
    };

    fn tab(screen: &mut LanScreen) -> Option<Part> {
        screen.key(KeyCode::Tab, None, Mods::default(), SIZE);
        screen.focus
    }

    fn write(screen: &mut LanScreen, text: &str) -> Port {
        screen.text.clear();
        screen.key(KeyCode::KeyA, Some(text), Mods::default(), SIZE);
        screen.port
    }

    #[test]
    fn buttons_and_box_are_where_the_real_ones_are() {
        let places = LanScreen::parts(SIZE).map(|(_, rect)| (rect.x, rect.y, rect.w, rect.h));
        assert_eq!(
            places,
            [
                (58.0, 100.0, 150.0, 20.0),
                (218.0, 100.0, 150.0, 20.0),
                (138.0, 160.0, 150.0, 20.0),
                (58.0, 212.0, 150.0, 20.0),
                (218.0, 212.0, 150.0, 20.0),
            ]
        );
    }

    #[test]
    fn the_mode_goes_round_as_recorded() {
        let mut screen = LanScreen::new(OWNER);
        assert_eq!(tab(&mut screen), Some(Part::Mode));
        let modes = [(); 4].map(|()| {
            screen.key(KeyCode::Enter, None, Mods::default(), SIZE);
            screen.guests.mode
        });
        assert_eq!(
            modes,
            [
                PlayerMode::Spectator,
                PlayerMode::Creative,
                PlayerMode::Adventure,
                PlayerMode::Survival,
            ]
        );
    }

    #[test]
    fn only_a_port_that_can_be_opened_starts_the_world() {
        let mut screen = LanScreen::new(OWNER);
        for part in [Part::Mode, Part::Commands, Part::Port] {
            assert_eq!(tab(&mut screen), Some(part));
        }
        for wrong in ["80", "abc", "655359", "1023", "65536", "-5"] {
            assert_eq!(write(&mut screen, wrong), Port::Invalid, "{wrong}");
        }
        let start = LanScreen::parts(SIZE)[3].1;
        let on_start = (start.x + 5.0, start.y + 5.0);
        assert_eq!(
            screen.press(MouseButton::Left, on_start, SIZE),
            LanAction::None
        );
        assert_eq!(tab(&mut screen), Some(Part::Cancel));

        let taken = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
        let port = taken.local_addr().unwrap().port();
        screen.focus = Some(Part::Port);
        assert_eq!(write(&mut screen, &port.to_string()), Port::Taken);
        drop(taken);
        assert_eq!(write(&mut screen, &port.to_string()), Port::Good(port));
        assert_eq!(
            screen.press(MouseButton::Left, on_start, SIZE),
            LanAction::Start(OWNER, port)
        );
        assert_eq!(write(&mut screen, ""), Port::Good(screen.free));
    }
}
