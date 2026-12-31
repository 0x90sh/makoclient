//! The 1.8.9 screen of a command block and of a minecart with one. Places, colours, keys and packets
//! were read off the real client (`1.8.9-command-block`, oracle runs 52960826472 and 52969425864).
//!
//! Protocol 47 never tells a client whether its player is an operator. The real client therefore
//! opens the screen for everyone in Creative mode, and the server refuses the command of a player
//! who may not set it.

use std::time::Instant;

use mako_inventory::text_edit::{Clipboard, EditKey, TextEdit};
use mako_protocol::codec::{MAX_STRING_CHARS, write_string};
use mako_protocol::play::ClientPacket;
use mako_protocol::play::serverbound::{MAX_PLUGIN_DATA, PluginMessage};
use mako_render::{Ui, rgb};
use mako_world::{StoredCommand, TileData, TileKind, World};
use winit::keyboard::KeyCode;

use crate::chat::{self, Translations};
use crate::font::BitmapFont;
use crate::text_field::{self, FieldView};
use crate::widgets::{self, BUTTON_H, FIELD_H, Rect};

const CHANNEL: &str = "MC|AdvCdm";
const FOR_BLOCK: u8 = 0;
const FOR_MINECART: u8 = 1;
/// Stands for the output when there is none or when it is not kept.
const NO_OUTPUT: &str = "-";

const TITLE_TOP: f32 = 20.0;
const LEFT: f32 = -150.0;
const LABELS: [(f32, &str, &str); 6] = [
    (37.0, "advMode.command", "Console Command"),
    (
        75.0,
        "advMode.nearestPlayer",
        "Use \"@p\" to target nearest player",
    ),
    (
        84.0,
        "advMode.randomPlayer",
        "Use \"@r\" to target random player",
    ),
    (
        93.0,
        "advMode.allPlayers",
        "Use \"@a\" to target all players",
    ),
    (
        102.0,
        "advMode.allEntities",
        "Use \"@e\" to target all entities",
    ),
    (136.0, "advMode.previousOutput", "Previous Output"),
];
const TITLE_COLOR: u32 = 0xffffff;
const LABEL_COLOR: u32 = 0xa0a0a0;
const COMMAND_COLOR: u32 = 0xe0e0e0;
/// Text that can be selected but not changed.
const OUTPUT_COLOR: u32 = 0x707070;

/// What was clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Block([i32; 3]),
    /// A minecart by its entity id.
    Minecart(i32),
}

pub fn in_block(world: &World, at: [i32; 3]) -> Option<Target> {
    let tile = world.tiles.get(at)?;
    (tile.kind == TileKind::CommandBlock).then_some(Target::Block(at))
}

pub fn in_minecart(world: &World, id: i32) -> Option<Target> {
    world.entities.command(id).map(|_| Target::Minecart(id))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Done,
    Cancel,
    TrackOutput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextBox {
    Command,
    Output,
}

impl Button {
    pub fn rect(self, (w, h): (f32, f32)) -> Rect {
        let middle = (w / 2.0).floor();
        let bottom = (h / 4.0).floor() + 132.0;
        let (x, y, width) = match self {
            Self::Done => (-154.0, bottom, 150.0),
            Self::Cancel => (4.0, bottom, 150.0),
            Self::TrackOutput => (130.0, 150.0, 20.0),
        };
        Rect::new(middle + x, y, width, BUTTON_H)
    }
}

impl TextBox {
    pub fn rect(self, w: f32) -> Rect {
        let (y, width) = match self {
            Self::Command => (50.0, 300.0),
            Self::Output => (150.0, 276.0),
        };
        Rect::new((w / 2.0).floor() + LEFT, y, width, FIELD_H)
    }

    fn text_width(self) -> f32 {
        widgets::field_text(self.rect(0.0)).2
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    edit: TextEdit,
    scroll: usize,
}

impl Line {
    fn new(text: &str) -> Self {
        let mut edit = TextEdit::new(MAX_STRING_CHARS);
        edit.set_as_given(text.chars());
        Self { edit, scroll: 0 }
    }

    fn view(&self, font: &BitmapFont, width: f32) -> FieldView {
        let mut view = FieldView::at(self.scroll);
        view.follow(font, &self.edit, width);
        view
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandBlockEdit {
    target: Target,
    command: Line,
    output: Line,
    last_output: String,
    track_output: bool,
    focus: Option<TextBox>,
    focused_at: Instant,
}

impl CommandBlockEdit {
    /// `None` when there is no command block at the target.
    pub fn open(target: Target, world: &World, lang: &Translations, now: Instant) -> Option<Self> {
        let stored = match target {
            Target::Block(at) => {
                in_block(world, at)?;
                match world.tiles.get(at).map(|tile| &tile.data) {
                    Some(TileData::Command(stored)) => stored.clone(),
                    _ => StoredCommand::default(),
                }
            }
            Target::Minecart(id) => world.entities.command(id)?,
        };
        let last_output = match stored.output.as_str() {
            "" | "null" => NO_OUTPUT.to_owned(),
            json => chat::plain(&chat::parse(json, lang)),
        };
        let mut edit = Self {
            target,
            command: Line::new(&stored.command),
            output: Line::new(""),
            last_output,
            track_output: stored.track_output,
            focus: Some(TextBox::Command),
            focused_at: now,
        };
        edit.show_output();
        Some(edit)
    }

    pub fn target(&self) -> Target {
        self.target
    }

    pub fn command(&self) -> String {
        self.command.edit.text()
    }

    pub fn shown_output(&self) -> String {
        self.output.edit.text()
    }

    pub fn tracks_output(&self) -> bool {
        self.track_output
    }

    pub fn focus(&self) -> Option<TextBox> {
        self.focus
    }

    /// The cursor and the other end of the selection in one of the boxes.
    pub fn cursor(&self, of: TextBox) -> (usize, usize) {
        let edit = &self.line(of).edit;
        edit.selection().unwrap_or((edit.cursor(), edit.cursor()))
    }

    fn line(&self, of: TextBox) -> &Line {
        match of {
            TextBox::Command => &self.command,
            TextBox::Output => &self.output,
        }
    }

    fn line_mut(&mut self, of: TextBox) -> &mut Line {
        match of {
            TextBox::Command => &mut self.command,
            TextBox::Output => &mut self.output,
        }
    }

    fn show_output(&mut self) {
        self.output = Line::new(match self.track_output {
            true => &self.last_output,
            false => NO_OUTPUT,
        });
    }

    pub fn toggle_output(&mut self) {
        self.track_output = !self.track_output;
        self.show_output();
    }

    /// What Done sends. `None` while the command is blank, and for one that no packet can carry.
    pub fn packet(&self) -> Option<ClientPacket> {
        if self.command.edit.chars().iter().all(|&c| c <= ' ') {
            return None;
        }
        let mut data = Vec::new();
        match self.target {
            Target::Block(at) => {
                data.push(FOR_BLOCK);
                data.extend(at.iter().flat_map(|v| v.to_be_bytes()));
            }
            Target::Minecart(id) => {
                data.push(FOR_MINECART);
                data.extend(id.to_be_bytes());
            }
        }
        write_string(&mut data, &self.command(), MAX_STRING_CHARS).ok()?;
        data.push(u8::from(self.track_output));
        (data.len() <= MAX_PLUGIN_DATA).then(|| {
            ClientPacket::PluginMessage(PluginMessage {
                channel: CHANNEL.to_string(),
                data,
            })
        })
    }

    /// The choice counts for the player from Done on, also when the server refuses the command: the
    /// next time the screen opens it shows what was chosen.
    pub fn keep_output_choice(&self, world: &mut World) {
        match self.target {
            Target::Block(at) => {
                if let Some(TileData::Command(stored)) = world.tiles.get(at).map(|tile| &tile.data)
                {
                    let mut stored = stored.clone();
                    stored.track_output = self.track_output;
                    world.tiles.set_data(at, TileData::Command(stored));
                }
            }
            Target::Minecart(id) => world.entities.track_command_output(id, self.track_output),
        }
    }

    pub fn button_at(&self, size: (f32, f32), cursor: (f32, f32)) -> Option<Button> {
        [Button::Done, Button::Cancel, Button::TrackOutput]
            .into_iter()
            .find(|button| button.rect(size).contains(cursor))
            .filter(|button| *button != Button::Done || self.packet().is_some())
    }

    /// A click into a box puts the cursor there. Any other click takes the keyboard away from both.
    pub fn press_mouse(
        &mut self,
        font: &BitmapFont,
        size: (f32, f32),
        cursor: (f32, f32),
        now: Instant,
    ) {
        let hit = [TextBox::Command, TextBox::Output]
            .into_iter()
            .find(|of| of.rect(size.0).contains(cursor));
        if hit != self.focus {
            self.focus = hit;
            self.focused_at = now;
        }
        if let Some(of) = hit {
            let (left, _, width) = widgets::field_text(of.rect(size.0));
            let line = self.line_mut(of);
            let at = line.view(font, width).cursor_at(cursor.0 - left);
            line.edit.place_cursor(at, false);
        }
    }

    pub fn type_text(&mut self, font: &BitmapFont, text: &str) {
        if self.focus == Some(TextBox::Command) && !text.chars().all(char::is_control) {
            self.command.edit.insert(text);
            self.keep_cursor_in_view(font, TextBox::Command);
        }
    }

    /// `false` for a key that types a letter.
    pub fn press_key(
        &mut self,
        font: &BitmapFont,
        code: KeyCode,
        ctrl: bool,
        shift: bool,
        clipboard: &mut dyn Clipboard,
    ) -> bool {
        let key = match code {
            KeyCode::Backspace => Some(EditKey::Backspace),
            _ => text_field::edit_key(code, ctrl),
        };
        let Some(key) = key else {
            return false;
        };
        let key = match (self.focus, key) {
            (Some(TextBox::Output), EditKey::Cut) => EditKey::Copy,
            (Some(TextBox::Output), EditKey::Delete | EditKey::Backspace | EditKey::Paste) => {
                return true;
            }
            (_, key) => key,
        };
        if let Some(of) = self.focus {
            self.line_mut(of).edit.apply(key, ctrl, shift, clipboard);
            self.keep_cursor_in_view(font, of);
        }
        true
    }

    fn keep_cursor_in_view(&mut self, font: &BitmapFont, of: TextBox) {
        let line = self.line_mut(of);
        line.scroll = line.view(font, of.text_width()).scroll();
    }

    pub fn draw(
        &self,
        ui: &mut Ui,
        font: &BitmapFont,
        lang: &Translations,
        size: (f32, f32),
        cursor: (f32, f32),
        now: Instant,
    ) {
        widgets::dim(ui);
        let middle = (size.0 / 2.0).floor();
        let title = lang
            .get("advMode.setCommand")
            .unwrap_or("Set Console Command for Block");
        font.draw_centered(ui, middle, TITLE_TOP, title, rgb(TITLE_COLOR));
        for (y, key, fallback) in LABELS {
            let text = lang.get(key).unwrap_or(fallback);
            font.draw(ui, middle + LEFT, y, text, rgb(LABEL_COLOR));
        }
        let shown_for = now.saturating_duration_since(self.focused_at).as_millis();
        for (of, color) in [
            (TextBox::Command, COMMAND_COLOR),
            (TextBox::Output, OUTPUT_COLOR),
        ] {
            let rect = of.rect(size.0);
            let focused = self.focus == Some(of);
            widgets::field_box(ui, rect, focused);
            text_field::draw(
                ui,
                font,
                &self.line(of).edit,
                &mut FieldView::at(self.line(of).scroll),
                widgets::field_text(rect),
                color,
                focused && text_field::blink(shown_for),
                MAX_STRING_CHARS,
            );
        }
        let track = match self.track_output {
            true => "O",
            false => "X",
        };
        let done = self.packet().is_some();
        for (button, label, enabled) in [
            (Button::Done, lang.get("gui.done").unwrap_or("Done"), done),
            (
                Button::Cancel,
                lang.get("gui.cancel").unwrap_or("Cancel"),
                true,
            ),
            (Button::TrackOutput, track, true),
        ] {
            widgets::button(ui, font, button.rect(size), label, enabled, cursor);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mako_world::{BlockState, Column, ColumnPos, Entity, EntityKind, FixedPos, MetaValue};

    const AT: [i32; 3] = [-2, 64, 5];
    const SIZE: (f32, f32) = (427.0, 240.0);

    fn font() -> BitmapFont {
        BitmapFont::from_atlas(&[])
    }

    fn world_with(stored: StoredCommand) -> World {
        let mut world = World::new();
        world.insert_column(ColumnPos { x: -1, z: 0 }, Column::empty());
        world.set_block(AT[0], AT[1], AT[2], BlockState::new(137, 0));
        world.tiles.set_data(AT, TileData::Command(stored));
        world
    }

    fn open(command: &str, output: &str) -> CommandBlockEdit {
        let world = world_with(StoredCommand {
            command: command.into(),
            output: output.into(),
            track_output: true,
        });
        let lang = Translations::default();
        CommandBlockEdit::open(Target::Block(AT), &world, &lang, Instant::now()).unwrap()
    }

    fn draw(edit: &CommandBlockEdit) {
        let mut ui = Ui::new();
        ui.begin(854, 480, 2.0);
        let lang = Translations::default();
        edit.draw(&mut ui, &font(), &lang, SIZE, (0.0, 0.0), Instant::now());
        // Only what fits into the boxes is drawn, however long the texts are.
        assert!(ui.vertex_count() < 8000, "{}", ui.vertex_count());
    }

    fn bytes(edit: &CommandBlockEdit) -> Vec<u8> {
        edit.packet().unwrap().encode().unwrap()
    }

    #[test]
    fn done_for_a_block_sends_kind_position_command_and_tracking() {
        let mut edit = open("say h\u{e9}", "");
        let mut documented = vec![0x17, 9];
        documented.extend(b"MC|AdvCdm");
        documented.push(0);
        documented.extend([0xff, 0xff, 0xff, 0xfe]);
        documented.extend([0, 0, 0, 64]);
        documented.extend([0, 0, 0, 5]);
        documented.push(7);
        documented.extend("say h\u{e9}".as_bytes());
        documented.push(1);
        assert_eq!(bytes(&edit), documented);
        edit.toggle_output();
        *documented.last_mut().unwrap() = 0;
        assert_eq!(bytes(&edit), documented);
    }

    #[test]
    fn done_for_a_minecart_sends_its_entity_id() {
        let mut world = World::new();
        let kind = EntityKind::Object { kind: 10, data: 6 };
        let pos = FixedPos { x: 0, y: 0, z: 0 };
        world.entities.spawn(258, Entity::new(kind, pos, 0, 0));
        world
            .entities
            .apply_meta(258, 23, MetaValue::Text("seed".into()));
        world
            .entities
            .apply_meta(258, 24, MetaValue::Text("null".into()));
        let lang = Translations::default();
        let target = in_minecart(&world, 258).unwrap();
        let edit = CommandBlockEdit::open(target, &world, &lang, Instant::now()).unwrap();
        assert_eq!(edit.shown_output(), "-");
        let mut documented = vec![0x17, 9];
        documented.extend(b"MC|AdvCdm");
        documented.extend([1, 0, 0, 1, 2]);
        documented.extend([4, b's', b'e', b'e', b'd', 1]);
        assert_eq!(bytes(&edit), documented);
    }

    #[test]
    fn a_blank_command_cannot_be_sent() {
        for blank in ["", "   "] {
            let edit = open(blank, "");
            assert!(edit.packet().is_none());
            let done = Button::Done.rect(SIZE);
            assert_eq!(edit.button_at(SIZE, (done.x, done.y)), None);
        }
    }

    #[test]
    fn very_long_texts_are_cut_shown_and_never_make_a_packet_that_is_too_big() {
        let mut edit = open(&"a\u{a7}\n".repeat(20_000), &"\"".repeat(60_000));
        assert_eq!(edit.command().chars().count(), MAX_STRING_CHARS);
        assert_eq!(edit.shown_output().chars().count(), MAX_STRING_CHARS);
        assert!(edit.packet().is_none());
        draw(&edit);
        edit.type_text(&font(), "b");
        assert_eq!(edit.command().chars().count(), MAX_STRING_CHARS);
        let mut nothing = NoClipboard;
        for _ in 0..40 {
            assert!(edit.press_key(&font(), KeyCode::Backspace, false, false, &mut nothing));
        }
        assert!(edit.packet().is_none(), "two bytes for each section sign");
        draw(&edit);
        let edit = open(&"a".repeat(MAX_PLUGIN_DATA - 17), "");
        assert_eq!(bytes(&edit).len(), 11 + MAX_PLUGIN_DATA);
        assert!(
            open(&"a".repeat(MAX_PLUGIN_DATA - 16), "")
                .packet()
                .is_none()
        );
    }

    #[test]
    fn output_that_is_no_json_is_shown_as_it_is() {
        for broken in ["{\"text\":", "}{", "[[[[", "\u{0}\u{a7}"] {
            draw(&open("say", broken));
        }
        assert_eq!(open("say", "{\"text\":").shown_output(), "{\"text\":");
        assert_eq!(open("say", "{\"text\":\"hi\"}").shown_output(), "hi");
        let deep = format!("{}1{}", "[".repeat(30_000), "]".repeat(30_000));
        draw(&open("say", &deep));
    }

    #[test]
    fn the_choice_about_the_output_counts_from_done_on() {
        let mut world = world_with(StoredCommand {
            command: "seed".into(),
            output: "\"Seed: 1\"".into(),
            track_output: true,
        });
        let lang = Translations::default();
        let open = |world: &World| {
            CommandBlockEdit::open(Target::Block(AT), world, &lang, Instant::now()).unwrap()
        };
        let mut edit = open(&world);
        edit.toggle_output();
        assert_eq!(edit.shown_output(), "-");
        assert!(open(&world).tracks_output());
        edit.keep_output_choice(&mut world);
        assert!(!open(&world).tracks_output());
        assert_eq!(open(&world).command(), "seed");
        edit.toggle_output();
        assert_eq!(edit.shown_output(), "Seed: 1");
    }

    #[derive(Default)]
    struct NoClipboard;

    impl Clipboard for NoClipboard {
        fn get(&mut self) -> Option<String> {
            Some("pasted".into())
        }

        fn set(&mut self, _: &str) {}
    }

    #[test]
    fn the_output_can_be_selected_but_not_changed() {
        let mut edit = open("say", "\"abc\"");
        let output = TextBox::Output.rect(SIZE.0);
        edit.press_mouse(&font(), SIZE, (output.x + 5.0, output.y), Instant::now());
        assert_eq!(edit.focus(), Some(TextBox::Output));
        for key in [KeyCode::KeyA, KeyCode::KeyX, KeyCode::KeyV] {
            assert!(edit.press_key(&font(), key, true, false, &mut NoClipboard));
        }
        for key in [KeyCode::Delete, KeyCode::Backspace] {
            assert!(edit.press_key(&font(), key, false, false, &mut NoClipboard));
        }
        edit.type_text(&font(), "x");
        assert_eq!(edit.shown_output(), "abc");
        assert_eq!(edit.cursor(TextBox::Output), (0, 3));
        assert_eq!(edit.command(), "say");
    }
}
