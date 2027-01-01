//! The screen of a command block and of a minecart with one: the command with the chat's suggestions,
//! what it answered last and what makes it run. Places, colours, keys and packets were read off the
//! real client (`1.21.11-screens-command-block`, oracle run 52960607910).
//!
//! The screen opens with the click, before the server has said what is in the block. Until then the
//! box is empty, only Cancel can be clicked, and what is typed is replaced by the block's command.

use std::collections::HashMap;
use std::time::Instant;

use mako_inventory::text_edit::{Clipboard, EditKey, TextEdit};
use mako_protocol::v774::hud::clientbound::CommandCompletions;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::screens::MAX_COMMAND_BLOCK_CHARS;
use mako_protocol::v774::screens::serverbound::{
    CommandBlockMode, ProgramCommandBlock, ProgramCommandBlockMinecart,
};
use mako_render::{Ui, Weight, rgb};
use winit::keyboard::KeyCode;

use crate::text_field::{blink, edit_key};
use crate::v774_chat::{
    Commands, InputState, LinePlace, OffersPlace, Send, bare_text, shadowed_text, shown_part,
};
use crate::v774_containers::draw_dim;
use crate::v774_frames;
use crate::v774_options::draw_button;
use crate::v774_server_screens::{ScreenSend, nearest};
use crate::widgets::Rect;

type Lang = HashMap<String, String>;

const TEXT_SIZE: f32 = 8.0;
const TITLE: u32 = 0xfcfcfc;
const LABEL: u32 = 0x9e9e9e;
/// Text that cannot be edited.
const OUTPUT: u32 = 0x707070;
const SELECTION: u32 = 0x0000ff;
const TITLE_TOP: f32 = 20.0;
const COMMAND_TOP: f32 = 50.0;
const OUTPUT_TOP: f32 = 135.0;
/// A minecart has no row of buttons under the output, which stands lower instead.
const CART_OUTPUT_TOP: f32 = 150.0;
const FIELD_H: f32 = 20.0;
/// The text of a field starts here, and its room is that much narrower on both sides.
const INSET: f32 = 4.0;
const TEXT_DOWN: f32 = 6.0;
const CARET: f32 = 11.0;
/// How far the cursor stands behind the last letter.
const CARET_GAP: f32 = 1.0;
/// Below the command, on top of everything else. The suggestions start a pixel higher than the
/// usage, and the black behind both is lighter than in the chat.
const OFFERS_PLACE: OffersPlace = OffersPlace::Below {
    list: 71.0,
    lines: 72.0,
};
const OFFERS_ALPHA: f32 = 128.0 / 255.0;
const OFFERED_ROWS: usize = 7;
/// What stands for the output of a block that does not keep it.
const NOT_TRACKED: &str = "-";

/// What was clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandTarget {
    Block(BlockPos),
    /// A minecart by its entity id.
    Minecart(i32),
}

/// What a command block does without the player: the state of the block itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandBlockState {
    pub mode: CommandBlockMode,
    pub conditional: bool,
}

impl CommandBlockState {
    const PLAIN: Self = Self {
        mode: CommandBlockMode::Impulse,
        conditional: false,
    };

    /// `name` is the block's, with its namespace; `None` for any other block.
    pub fn of(name: &str, conditional: bool) -> Option<Self> {
        let mode = match name {
            "minecraft:command_block" => CommandBlockMode::Impulse,
            "minecraft:chain_command_block" => CommandBlockMode::Chain,
            "minecraft:repeating_command_block" => CommandBlockMode::Repeat,
            _ => return None,
        };
        Some(Self { mode, conditional })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    Command,
    Output,
    Track,
    Mode,
    Conditional,
    Auto,
    Done,
    Cancel,
}

/// What a key or a click did to the screen.
#[derive(Debug, PartialEq)]
pub enum Step {
    Stays,
    Closes(Option<ScreenSend>),
}

pub struct CommandBlockScreen {
    target: CommandTarget,
    line: InputState,
    /// What the block's data says it answered last.
    last_output: String,
    /// What the second box shows: that or [`NOT_TRACKED`].
    output: TextEdit,
    command_letters: Letters,
    output_letters: Letters,
    opened: Instant,
    state: CommandBlockState,
    always_active: bool,
    track_output: bool,
    /// The block's data is not there yet.
    waiting: bool,
    focus: Spot,
    commands: Commands,
    next_id: i32,
    asked: Vec<Send>,
    list: Option<[f32; 4]>,
    size: (f32, f32),
    cursor: (f32, f32),
}

impl CommandBlockScreen {
    pub fn new(target: CommandTarget, commands: Commands, now: Instant) -> Self {
        let edit = TextEdit::new(MAX_COMMAND_BLOCK_CHARS);
        let mut screen = Self {
            target,
            line: InputState::command_block(edit, OFFERED_ROWS, now),
            last_output: String::new(),
            output: TextEdit::new(MAX_COMMAND_BLOCK_CHARS),
            command_letters: Letters::default(),
            output_letters: Letters::default(),
            opened: now,
            state: CommandBlockState::PLAIN,
            always_active: false,
            track_output: true,
            waiting: true,
            focus: Spot::Command,
            commands,
            next_id: 0,
            asked: Vec::new(),
            list: None,
            size: (427.0, 240.0),
            cursor: (-1.0, -1.0),
        };
        screen.suggest(false);
        screen
    }

    pub fn target(&self) -> CommandTarget {
        self.target
    }

    /// The block the screen still waits for.
    pub fn waits_for(&self) -> Option<BlockPos> {
        match self.target {
            CommandTarget::Block(pos) if self.waiting => Some(pos),
            _ => None,
        }
    }

    /// Shows the last output out of what the client already knew about the block.
    pub fn show_output(&mut self, data: &Nbt, lang: &Lang) {
        let on = |key: &str| {
            data.get(key)
                .and_then(Nbt::as_f64)
                .map(|value| value != 0.0)
        };
        self.track_output = on("TrackOutput").unwrap_or(true);
        self.set_last_output(data.get("LastOutput"), lang);
    }

    /// The block's data came: from now on it can be changed.
    pub fn fill_block(&mut self, data: &Nbt, state: Option<CommandBlockState>, lang: &Lang) {
        self.state = state.unwrap_or(CommandBlockState::PLAIN);
        self.always_active = data
            .get("auto")
            .and_then(Nbt::as_f64)
            .is_some_and(|value| value != 0.0);
        self.show_output(data, lang);
        self.fill(data.get("Command").and_then(Nbt::as_str).unwrap_or(""));
    }

    pub fn fill_minecart(&mut self, command: &str, output: Option<&Nbt>, lang: &Lang) {
        self.set_last_output(output, lang);
        self.fill(command);
    }

    fn fill(&mut self, command: &str) {
        self.waiting = false;
        self.line.edit.set_as_given(command.chars());
        self.suggest(false);
    }

    fn set_last_output(&mut self, output: Option<&Nbt>, lang: &Lang) {
        self.last_output = output.map_or_else(String::new, |text| bare_text(text, lang));
        self.write_output();
    }

    fn write_output(&mut self) {
        let shown = match self.track_output {
            true => &self.last_output,
            false => NOT_TRACKED,
        };
        self.output.set_as_given(shown.chars());
    }

    /// The commands or the names of the server changed.
    pub fn set_commands(&mut self, commands: Commands) {
        self.commands = commands;
        self.line.forget_reading();
    }

    pub fn completions(&mut self, packet: &CommandCompletions) {
        // The real client counts its questions from 0 again once the last one is answered, also
        // when the line is another one by then.
        if packet.transaction_id == self.next_id.wrapping_sub(1) {
            self.next_id = 0;
        }
        self.line.completions(packet);
        self.focus_on(self.focus);
    }

    pub fn take_request(&mut self) -> Option<Send> {
        (!self.asked.is_empty()).then(|| self.asked.remove(0))
    }

    fn suggest(&mut self, tab: bool) {
        let asked = self.line.suggest(&self.commands, &mut self.next_id, tab);
        self.asked.extend(asked);
    }

    fn is_minecart(&self) -> bool {
        matches!(self.target, CommandTarget::Minecart(_))
    }

    /// Everything Tab goes through, in its order.
    fn spots(&self) -> impl Iterator<Item = Spot> + use<> {
        let minecart = self.is_minecart();
        [
            Spot::Command,
            Spot::Output,
            Spot::Track,
            Spot::Mode,
            Spot::Conditional,
            Spot::Auto,
            Spot::Done,
            Spot::Cancel,
        ]
        .into_iter()
        .filter(move |spot| {
            !minecart || !matches!(spot, Spot::Mode | Spot::Conditional | Spot::Auto)
        })
    }

    fn enabled(&self, spot: Spot) -> bool {
        !self.waiting || matches!(spot, Spot::Command | Spot::Output | Spot::Cancel)
    }

    fn output_shown(&self) -> bool {
        !self.output.is_empty()
    }

    fn rect(&self, spot: Spot) -> Rect {
        let middle = (self.size.0 / 2.0).floor();
        let bottom = (self.size.1 / 4.0).floor() + 132.0;
        let output = match self.is_minecart() {
            true => CART_OUTPUT_TOP,
            false => OUTPUT_TOP,
        };
        let (x, y, w) = match spot {
            Spot::Command => (-150.0, COMMAND_TOP, 300.0),
            Spot::Output => (-150.0, output, 276.0),
            Spot::Track => (130.0, output, 20.0),
            Spot::Mode => (-154.0, 165.0, 100.0),
            Spot::Conditional => (-50.0, 165.0, 100.0),
            Spot::Auto => (54.0, 165.0, 100.0),
            Spot::Done => (-154.0, bottom, 150.0),
            Spot::Cancel => (4.0, bottom, 150.0),
        };
        Rect::new(middle + x, y, w, FIELD_H)
    }

    /// The list of suggestions is there only while the command has the keyboard.
    fn focus_on(&mut self, spot: Spot) {
        self.focus = spot;
        if spot != Spot::Command {
            self.line.hide_list();
        }
    }

    fn tab(&mut self, back: bool) {
        let spots: Vec<Spot> = self.spots().filter(|&spot| self.enabled(spot)).collect();
        let at = spots.iter().position(|&spot| spot == self.focus);
        let step = if back { spots.len() - 1 } else { 1 };
        let next = at.map_or(0, |at| (at + step) % spots.len());
        self.focus_on(spots[next]);
    }

    fn arrow(&mut self, code: KeyCode) {
        let spots: Vec<(Spot, Rect)> = self
            .spots()
            .filter(|&spot| spot != self.focus && self.enabled(spot))
            .map(|spot| (spot, self.rect(spot)))
            .collect();
        if let Some((spot, _)) = nearest(&spots, self.rect(self.focus), code) {
            self.focus_on(spot);
        }
    }

    /// Enter, Space or a click on a button.
    fn activate(&mut self, spot: Spot, back: bool) -> Step {
        use CommandBlockMode::{Chain, Impulse, Repeat};
        match spot {
            Spot::Done => return self.done(),
            Spot::Cancel => return Step::Closes(None),
            Spot::Track => {
                self.track_output = !self.track_output;
                self.write_output();
            }
            Spot::Mode => {
                self.state.mode = match (self.state.mode, back) {
                    (Impulse, false) | (Repeat, true) => Chain,
                    (Chain, false) | (Impulse, true) => Repeat,
                    (Repeat, false) | (Chain, true) => Impulse,
                };
            }
            Spot::Conditional => self.state.conditional = !self.state.conditional,
            Spot::Auto => self.always_active = !self.always_active,
            Spot::Command | Spot::Output => {}
        }
        Step::Stays
    }

    fn done(&self) -> Step {
        let command = self.line.edit.text();
        let track_output = self.track_output;
        Step::Closes(Some(match self.target {
            CommandTarget::Block(pos) => ScreenSend::CommandBlock(ProgramCommandBlock {
                pos,
                command,
                mode: self.state.mode,
                track_output,
                conditional: self.state.conditional,
                always_active: self.always_active,
            }),
            CommandTarget::Minecart(entity) => {
                ScreenSend::CommandMinecart(ProgramCommandBlockMinecart {
                    entity,
                    command,
                    track_output,
                })
            }
        }))
    }

    pub fn key(
        &mut self,
        code: KeyCode,
        text: Option<&str>,
        (ctrl, shift): (bool, bool),
        clipboard: &mut dyn Clipboard,
    ) -> Step {
        let on_command = self.focus == Spot::Command;
        let on_button = !matches!(self.focus, Spot::Command | Spot::Output);
        match code {
            KeyCode::Escape if self.line.list_open() => self.line.hide_list(),
            KeyCode::Escape => return Step::Closes(None),
            KeyCode::Tab if on_command && self.line.has_list() => self.line.take_next(shift),
            KeyCode::Tab => self.tab(shift),
            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space if on_button => {
                return self.activate(self.focus, shift);
            }
            KeyCode::Enter | KeyCode::NumpadEnter => return self.done(),
            KeyCode::ArrowUp if self.line.list_open() => self.line.select(-1),
            KeyCode::ArrowDown if self.line.list_open() => self.line.select(1),
            KeyCode::ArrowUp | KeyCode::ArrowDown => self.arrow(code),
            KeyCode::ArrowLeft | KeyCode::ArrowRight if on_button => self.arrow(code),
            _ if on_command => {
                let edit = &mut self.line.edit;
                let changed = match edit_key(code, ctrl) {
                    Some(
                        key @ (EditKey::Copy | EditKey::Cut | EditKey::Paste | EditKey::Delete),
                    ) => edit.apply(key, ctrl, shift, clipboard),
                    // The keys that move the cursor look for suggestions also where it is.
                    Some(key) => {
                        edit.apply(key, ctrl, shift, clipboard);
                        true
                    }
                    None if code == KeyCode::Backspace => edit.backspace(ctrl),
                    None => !ctrl && text.is_some_and(|text| edit.insert(text)),
                };
                if changed {
                    self.suggest(false);
                }
            }
            _ if self.focus == Spot::Output => match edit_key(code, ctrl) {
                Some(EditKey::Delete | EditKey::Paste) | None => {}
                Some(EditKey::Cut) => {
                    self.output.apply(EditKey::Copy, ctrl, shift, clipboard);
                }
                Some(key) => {
                    self.output.apply(key, ctrl, shift, clipboard);
                }
            },
            _ => {}
        }
        Step::Stays
    }

    /// A left click.
    pub fn press(&mut self, cursor: (f32, f32), size: (f32, f32), shift: bool) -> Step {
        self.size = size;
        if self.line.list_open()
            && let Some(rect) = self.list
            && Rect::new(rect[0], rect[1], rect[2], rect[3]).contains(cursor)
        {
            self.line.take_at(rect, cursor);
            return Step::Stays;
        }
        let hit = self.spots().find(|&spot| self.rect(spot).contains(cursor));
        let Some(spot) =
            hit.filter(|&spot| self.enabled(spot) && (spot != Spot::Output || self.output_shown()))
        else {
            return Step::Stays;
        };
        self.focus_on(spot);
        match spot {
            Spot::Command => {
                let at = self.command_letters.at(cursor.0);
                if at != self.line.edit.cursor() {
                    self.line.edit.place_cursor(at, shift);
                    self.suggest(false);
                }
                Step::Stays
            }
            Spot::Output => {
                let at = self.output_letters.at(cursor.0);
                self.output.place_cursor(at, shift);
                Step::Stays
            }
            _ => self.activate(spot, shift),
        }
    }

    /// A wheel turned over the list or over a button that has several states.
    pub fn wheel(&mut self, notches: i32) {
        if self.line.list_open()
            && let Some(rect) = self.list
            && Rect::new(rect[0], rect[1], rect[2], rect[3]).contains(self.cursor)
        {
            self.line.scroll_list(-notches.signum() as isize);
            return;
        }
        let turns = [Spot::Track, Spot::Mode, Spot::Conditional, Spot::Auto];
        let over = self
            .spots()
            .find(|spot| turns.contains(spot) && self.rect(*spot).contains(self.cursor));
        if let Some(spot) = over.filter(|&spot| self.enabled(spot) && notches != 0) {
            self.activate(spot, notches > 0);
        }
    }

    fn label<'a>(&self, spot: Spot, lang: &'a Lang) -> &'a str {
        let (key, english) = match spot {
            Spot::Track if self.track_output => return "O",
            Spot::Track => return "X",
            Spot::Mode => match self.state.mode {
                CommandBlockMode::Chain => ("advMode.mode.sequence", "Chain"),
                CommandBlockMode::Repeat => ("advMode.mode.auto", "Repeat"),
                CommandBlockMode::Impulse => ("advMode.mode.redstone", "Impulse"),
            },
            Spot::Conditional if self.state.conditional => {
                ("advMode.mode.conditional", "Conditional")
            }
            Spot::Conditional => ("advMode.mode.unconditional", "Unconditional"),
            Spot::Auto if self.always_active => ("advMode.mode.autoexec.bat", "Always Active"),
            Spot::Auto => ("advMode.mode.redstoneTriggered", "Needs Redstone"),
            Spot::Done => ("gui.done", "Done"),
            Spot::Cancel => ("gui.cancel", "Cancel"),
            Spot::Command => ("advMode.command", "Console Command"),
            Spot::Output => ("advMode.previousOutput", "Previous Output"),
        };
        lang.get(key).map_or(english, String::as_str)
    }

    pub fn draw(&mut self, ui: &mut Ui, cursor: (f32, f32), lang: &Lang) {
        self.size = ui.size();
        let moved = std::mem::replace(&mut self.cursor, cursor) != cursor;
        draw_dim(ui);
        let title = lang
            .get("advMode.setCommand")
            .map_or("Set Console Command for Block", String::as_str);
        let width = ui.text_width(title, TEXT_SIZE, Weight::Regular);
        let x = ((self.size.0 - width) / 2.0).floor();
        shadowed_text(ui, x, TITLE_TOP, title, TITLE);
        for spot in self.spots() {
            let rect = self.rect(spot);
            let label = self.label(spot, lang);
            let focused = self.focus == spot;
            match spot {
                Spot::Output if !self.output_shown() => {}
                Spot::Command | Spot::Output => {
                    shadowed_text(ui, rect.x + 1.0, rect.y - 10.0, label, LABEL);
                    v774_frames::field(ui, rect, focused);
                }
                _ => {
                    let over = rect.contains(cursor) || focused;
                    draw_button(ui, rect, label, self.enabled(spot), over, 0xffffff);
                }
            }
        }
        if self.output_shown() {
            self.draw_output(ui);
        }
        let rect = self.rect(Spot::Command);
        let place = LinePlace {
            x: rect.x + INSET,
            y: rect.y + TEXT_DOWN,
            room: rect.w - 2.0 * INSET,
            gap: CARET_GAP,
            caret: CARET,
            offers_x: rect.x + 1.0,
            usage_x: rect.x,
            offers: OFFERS_PLACE,
            offers_alpha: OFFERS_ALPHA,
        };
        let edit = &self.line.edit;
        let letters = &mut self.command_letters;
        letters.measure(ui, edit, self.line.scrolled(), (place.x, place.room));
        letters.mark_selection(ui, edit, place.y);
        self.line.read_command(&self.commands, lang);
        self.line.draw_line(ui, &place, self.focus == Spot::Command);
        self.list = self.line.draw_offers(ui, &place, cursor, moved);
    }

    fn draw_output(&mut self, ui: &mut Ui) {
        let rect = self.rect(Spot::Output);
        let (x, y) = (rect.x + INSET, rect.y + TEXT_DOWN);
        let (edit, letters) = (&self.output, &mut self.output_letters);
        letters.measure(ui, edit, letters.first, (x, rect.w - 2.0 * INSET));
        letters.mark_selection(ui, edit, y);
        let shown = edit.slice(letters.first, letters.first + letters.ends.len());
        shadowed_text(ui, x, y, &shown, OUTPUT);
        if self.focus == Spot::Output && blink(self.opened.elapsed().as_millis()) {
            let at = letters.place(edit.cursor());
            if edit.cursor() < edit.len() {
                ui.rect(at, y - 1.0, 1.0, CARET, rgb(OUTPUT), 0.0);
            } else {
                shadowed_text(ui, at + CARET_GAP, y, "_", OUTPUT);
            }
        }
    }
}

/// The shown letters of a box, as they were drawn last.
#[derive(Default)]
struct Letters {
    /// The number of the first one.
    first: usize,
    start: f32,
    /// Where each of them ends.
    ends: Vec<f32>,
}

impl Letters {
    fn measure(&mut self, ui: &mut Ui, edit: &TextEdit, scroll: usize, (x, room): (f32, f32)) {
        let (first, last) = shown_part(ui, edit, scroll, room);
        self.first = first;
        self.start = x;
        self.ends.clear();
        let mut end = x;
        for c in &edit.chars()[first..last] {
            end += ui.text_width(c.encode_utf8(&mut [0; 4]), TEXT_SIZE, Weight::Regular);
            self.ends.push(end);
        }
    }

    /// The letter a click at `x` puts the cursor in front of.
    fn at(&self, x: f32) -> usize {
        self.first + self.ends.iter().take_while(|&&end| end <= x).count()
    }

    /// The left end of a letter, or of the box's end when it is not shown.
    fn place(&self, letter: usize) -> f32 {
        let before = letter.saturating_sub(self.first).min(self.ends.len());
        match before {
            0 => self.start,
            _ => self.ends[before - 1],
        }
    }

    fn mark_selection(&self, ui: &mut Ui, edit: &TextEdit, y: f32) {
        if let Some((from, to)) = edit.selection() {
            let (left, right) = (self.place(from), self.place(to));
            ui.rect(left, y - 1.0, right - left, CARET, rgb(SELECTION), 0.0);
        }
    }
}

#[cfg(test)]
#[path = "v774_command_block_tests.rs"]
mod tests;
