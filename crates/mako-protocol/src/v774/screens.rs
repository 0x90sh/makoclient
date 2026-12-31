//! Packets behind the server-driven screens: the sign editor, dialogs, server
//! links, books and advancements. Ids and layouts follow minecraft-data
//! `pc/1.21.11` (the protocol wiki's tables for protocol 774).
//!
//! Every string a server sends is capped here, and every list by a number or by
//! the bytes left in the packet, so no packet from a hostile server can make us
//! reserve memory or hand a screen a huge text.

use super::configuration::whole_body;
use super::nbt::{Nbt, read_network_nbt, write_network_nbt};
use super::nbt_order::as_sent;
use super::play::BlockPos;
use super::slot::Slot;
use super::wire::{read_byte_array, read_string, read_var_int};
use super::{read_count, write_count};
use crate::codec::{
    MAX_STRING_CHARS, read_bool, read_f32, read_i32, read_i64, read_u8, write_bool,
    write_byte_array, write_f32, write_i32, write_i64, write_string, write_var_int,
};
use crate::error::{Error, Result};
use crate::packet::Packet;

/// A sign line is at most 384 characters on the wire.
pub const MAX_SIGN_LINE_CHARS: usize = 384;
pub const MAX_BOOK_PAGES: usize = 100;
pub const MAX_BOOK_PAGE_CHARS: usize = 1024;
pub const MAX_BOOK_TITLE_CHARS: usize = 128;
pub const MAX_SERVER_LINKS: usize = 256;
/// What the box of a command block takes (`16_long` in `scenarios/1.21.11-screens-command-block`).
pub const MAX_COMMAND_BLOCK_CHARS: usize = 32_500;
const MAX_ID_CHARS: usize = 512;
pub const MAX_URL_CHARS: usize = 4096;
const MAX_CLICK_PAYLOAD: usize = 1 << 20;
const TAG_END: u8 = 0;

/// Where a dialog comes from: a registry entry the server sent in
/// configuration, or the dialog itself.
#[derive(Debug, Clone, PartialEq)]
pub enum DialogRef {
    Registry(i32),
    Inline(Nbt),
}

fn read_id(r: &mut &[u8]) -> Result<String> {
    read_string(r, MAX_ID_CHARS)
}

pub mod clientbound {
    use super::*;

    /// Open Sign Editor: the sign at `pos` asks for its front or back text.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct OpenSignEditor {
        pub pos: BlockPos,
        pub front: bool,
    }

    impl Packet for OpenSignEditor {
        const ID: i32 = 0x3a;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_i64(out, self.pos.to_packed());
            write_bool(out, self.front);
            Ok(())
        }

        slice_body!(|s| {
            Ok(Self {
                pos: BlockPos::from_packed(read_i64(s)?),
                front: read_bool(s)?,
            })
        });
    }

    /// Open Book: the written book in `hand` (0 main, 1 off hand).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct OpenBook {
        pub hand: i32,
    }

    impl Packet for OpenBook {
        const ID: i32 = 0x38;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.hand);
            Ok(())
        }

        slice_body!(|s| {
            Ok(Self {
                hand: read_var_int(s)?,
            })
        });
    }

    /// Show Dialog (play): a registry id plus one, or 0 and the dialog as NBT.
    #[derive(Debug, Clone, PartialEq)]
    pub struct ShowDialog {
        pub dialog: DialogRef,
    }

    impl Packet for ShowDialog {
        const ID: i32 = 0x8a;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            match &self.dialog {
                DialogRef::Registry(id) => write_var_int(out, id + 1),
                DialogRef::Inline(tag) => {
                    write_var_int(out, 0);
                    write_network_nbt(out, tag)?;
                }
            }
            Ok(())
        }

        slice_body!(|s| {
            let raw = read_var_int(s)?;
            let dialog = match raw {
                0 => DialogRef::Inline(read_network_nbt(s)?),
                n if n > 0 => DialogRef::Registry(n - 1),
                n => return Err(Error::NegativeLength(i64::from(n))),
            };
            Ok(Self { dialog })
        });
    }

    /// Clear Dialog: close whatever dialog the server opened.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ClearDialog;

    impl Packet for ClearDialog {
        const ID: i32 = 0x89;

        fn encode_body(&self, _: &mut Vec<u8>) -> Result<()> {
            Ok(())
        }

        slice_body!(|_| Ok(Self));
    }

    /// One entry of Server Links: a known label id or a custom text component.
    #[derive(Debug, Clone, PartialEq)]
    pub enum ServerLinkLabel {
        Known(i32),
        Custom(Nbt),
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct ServerLink {
        pub label: ServerLinkLabel,
        pub url: String,
    }

    /// Server Links, in play and in configuration (ids 0x87 and 0x10).
    #[derive(Debug, Clone, PartialEq, Default)]
    pub struct ServerLinks {
        pub links: Vec<ServerLink>,
    }

    pub const CONFIG_SERVER_LINKS_ID: i32 = 0x10;

    impl ServerLinks {
        pub fn write(&self, out: &mut Vec<u8>) -> Result<()> {
            write_count(out, self.links.len())?;
            for link in &self.links {
                match &link.label {
                    ServerLinkLabel::Known(id) => {
                        write_bool(out, true);
                        write_var_int(out, *id);
                    }
                    ServerLinkLabel::Custom(tag) => {
                        write_bool(out, false);
                        write_network_nbt(out, tag)?;
                    }
                }
                write_string(out, &link.url, MAX_URL_CHARS)?;
            }
            Ok(())
        }

        pub fn read(s: &mut &[u8]) -> Result<Self> {
            let count = read_count(s, 3)?;
            if count > MAX_SERVER_LINKS {
                return Err(Error::TooManyEntries {
                    len: count,
                    max: MAX_SERVER_LINKS,
                });
            }
            let mut links = Vec::with_capacity(count);
            for _ in 0..count {
                let label = if read_bool(s)? {
                    ServerLinkLabel::Known(read_var_int(s)?)
                } else {
                    ServerLinkLabel::Custom(read_network_nbt(s)?)
                };
                links.push(ServerLink {
                    label,
                    url: read_string(s, MAX_URL_CHARS)?,
                });
            }
            Ok(Self { links })
        }
    }

    impl Packet for ServerLinks {
        const ID: i32 = 0x87;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            self.write(out)
        }

        slice_body!(Self::read);
    }

    /// Select Advancements Tab: the server opens (or clears) a tab.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct SelectAdvancementsTab {
        pub id: Option<String>,
    }

    impl Packet for SelectAdvancementsTab {
        const ID: i32 = 0x53;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_bool(out, self.id.is_some());
            if let Some(id) = &self.id {
                write_string(out, id, MAX_ID_CHARS)?;
            }
            Ok(())
        }

        slice_body!(|s| {
            Ok(Self {
                id: if read_bool(s)? {
                    Some(read_id(s)?)
                } else {
                    None
                },
            })
        });
    }

    pub const FRAME_TASK: i32 = 0;
    pub const FRAME_CHALLENGE: i32 = 1;
    pub const FRAME_GOAL: i32 = 2;
    pub const FLAG_BACKGROUND: i32 = 1;
    pub const FLAG_TOAST: i32 = 2;
    pub const FLAG_HIDDEN: i32 = 4;

    #[derive(Debug, Clone, PartialEq)]
    pub struct AdvancementDisplay {
        pub title: Nbt,
        pub description: Nbt,
        pub icon: Slot,
        pub frame: i32,
        pub flags: i32,
        pub background: Option<String>,
        pub x: f32,
        pub y: f32,
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct Advancement {
        pub id: String,
        pub parent: Option<String>,
        pub display: Option<AdvancementDisplay>,
        pub requirements: Vec<Vec<String>>,
        pub sends_telemetry: bool,
    }

    /// One criterion's progress: the time it was obtained, if it was.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct CriterionProgress {
        pub criterion: String,
        pub obtained: Option<i64>,
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct AdvancementProgress {
        pub id: String,
        pub criteria: Vec<CriterionProgress>,
    }

    /// Update Advancements.
    #[derive(Debug, Clone, PartialEq)]
    pub struct UpdateAdvancements {
        pub reset: bool,
        pub added: Vec<Advancement>,
        pub removed: Vec<String>,
        pub progress: Vec<AdvancementProgress>,
        pub show: bool,
    }

    impl Packet for UpdateAdvancements {
        const ID: i32 = 0x80;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_bool(out, self.reset);
            write_count(out, self.added.len())?;
            for a in &self.added {
                write_string(out, &a.id, MAX_ID_CHARS)?;
                write_bool(out, a.parent.is_some());
                if let Some(p) = &a.parent {
                    write_string(out, p, MAX_ID_CHARS)?;
                }
                write_bool(out, a.display.is_some());
                if let Some(d) = &a.display {
                    write_network_nbt(out, &d.title)?;
                    write_network_nbt(out, &d.description)?;
                    d.icon.write(out)?;
                    write_var_int(out, d.frame);
                    write_i32(out, d.flags);
                    if let Some(bg) = &d.background {
                        write_string(out, bg, MAX_ID_CHARS)?;
                    }
                    write_f32(out, d.x);
                    write_f32(out, d.y);
                }
                write_count(out, a.requirements.len())?;
                for group in &a.requirements {
                    write_count(out, group.len())?;
                    for c in group {
                        write_string(out, c, MAX_ID_CHARS)?;
                    }
                }
                write_bool(out, a.sends_telemetry);
            }
            write_count(out, self.removed.len())?;
            for id in &self.removed {
                write_string(out, id, MAX_ID_CHARS)?;
            }
            write_count(out, self.progress.len())?;
            for p in &self.progress {
                write_string(out, &p.id, MAX_ID_CHARS)?;
                write_count(out, p.criteria.len())?;
                for c in &p.criteria {
                    write_string(out, &c.criterion, MAX_ID_CHARS)?;
                    write_bool(out, c.obtained.is_some());
                    if let Some(t) = c.obtained {
                        write_i64(out, t);
                    }
                }
            }
            write_bool(out, self.show);
            Ok(())
        }

        slice_body!(|s| {
            let reset = read_bool(s)?;
            let n = read_count(s, 5)?;
            let mut added = Vec::with_capacity(n.min(64));
            for _ in 0..n {
                let id = read_id(s)?;
                let parent = if read_bool(s)? {
                    Some(read_id(s)?)
                } else {
                    None
                };
                let display = if read_bool(s)? {
                    let title = read_network_nbt(s)?;
                    let description = read_network_nbt(s)?;
                    let icon = Slot::read(s)?;
                    let frame = read_var_int(s)?;
                    let flags = read_i32(s)?;
                    let background = if flags & FLAG_BACKGROUND != 0 {
                        Some(read_id(s)?)
                    } else {
                        None
                    };
                    Some(AdvancementDisplay {
                        title,
                        description,
                        icon,
                        frame,
                        flags,
                        background,
                        x: read_f32(s)?,
                        y: read_f32(s)?,
                    })
                } else {
                    None
                };
                let groups = read_count(s, 1)?;
                let mut requirements = Vec::with_capacity(groups.min(16));
                for _ in 0..groups {
                    let m = read_count(s, 1)?;
                    let mut group = Vec::with_capacity(m.min(16));
                    for _ in 0..m {
                        group.push(read_id(s)?);
                    }
                    requirements.push(group);
                }
                added.push(Advancement {
                    id,
                    parent,
                    display,
                    requirements,
                    sends_telemetry: read_bool(s)?,
                });
            }
            let n = read_count(s, 1)?;
            let mut removed = Vec::with_capacity(n.min(64));
            for _ in 0..n {
                removed.push(read_id(s)?);
            }
            let n = read_count(s, 2)?;
            let mut progress = Vec::with_capacity(n.min(64));
            for _ in 0..n {
                let id = read_id(s)?;
                let m = read_count(s, 2)?;
                let mut criteria = Vec::with_capacity(m.min(16));
                for _ in 0..m {
                    let criterion = read_id(s)?;
                    let obtained = if read_bool(s)? {
                        Some(read_i64(s)?)
                    } else {
                        None
                    };
                    criteria.push(CriterionProgress {
                        criterion,
                        obtained,
                    });
                }
                progress.push(AdvancementProgress { id, criteria });
            }
            Ok(Self {
                reset,
                added,
                removed,
                progress,
                show: read_bool(s)?,
            })
        });
    }
}

pub mod serverbound {
    use super::*;

    /// Update Sign: the four lines of the editor. The real client sends more than the 384 characters
    /// a server reads.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct UpdateSign {
        pub pos: BlockPos,
        pub front: bool,
        pub lines: [String; 4],
    }

    impl Packet for UpdateSign {
        const ID: i32 = 0x3b;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_i64(out, self.pos.to_packed());
            write_bool(out, self.front);
            for line in &self.lines {
                write_string(out, line, MAX_STRING_CHARS)?;
            }
            Ok(())
        }

        slice_body!(|s| {
            let pos = BlockPos::from_packed(read_i64(s)?);
            let front = read_bool(s)?;
            let mut lines: [String; 4] = Default::default();
            for line in &mut lines {
                *line = read_string(s, MAX_SIGN_LINE_CHARS)?;
            }
            Ok(Self { pos, front, lines })
        });
    }

    /// The three blocks a command block can be, as its packet counts them.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum CommandBlockMode {
        Chain,
        Repeat,
        Impulse,
    }

    /// Program Command Block: what the player set in a command block's screen.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ProgramCommandBlock {
        pub pos: BlockPos,
        pub command: String,
        pub mode: CommandBlockMode,
        pub track_output: bool,
        pub conditional: bool,
        /// It runs without redstone.
        pub always_active: bool,
    }

    impl Packet for ProgramCommandBlock {
        const ID: i32 = 0x35;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_i64(out, self.pos.to_packed());
            write_string(out, &self.command, MAX_STRING_CHARS)?;
            write_var_int(
                out,
                match self.mode {
                    CommandBlockMode::Chain => 0,
                    CommandBlockMode::Repeat => 1,
                    CommandBlockMode::Impulse => 2,
                },
            );
            out.push(
                u8::from(self.track_output)
                    | u8::from(self.conditional) << 1
                    | u8::from(self.always_active) << 2,
            );
            Ok(())
        }

        slice_body!(|s| {
            let pos = BlockPos::from_packed(read_i64(s)?);
            let command = read_string(s, MAX_STRING_CHARS)?;
            let mode = match read_var_int(s)? {
                0 => CommandBlockMode::Chain,
                1 => CommandBlockMode::Repeat,
                2 => CommandBlockMode::Impulse,
                _ => return Err(Error::InvalidNbt("unknown command block mode")),
            };
            let flags = read_u8(s)?;
            Ok(Self {
                pos,
                command,
                mode,
                track_output: flags & 1 != 0,
                conditional: flags & 2 != 0,
                always_active: flags & 4 != 0,
            })
        });
    }

    /// Program Command Block Minecart: the same screen for a minecart with a command block.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ProgramCommandBlockMinecart {
        pub entity: i32,
        pub command: String,
        pub track_output: bool,
    }

    impl Packet for ProgramCommandBlockMinecart {
        const ID: i32 = 0x36;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.entity);
            write_string(out, &self.command, MAX_STRING_CHARS)?;
            write_bool(out, self.track_output);
            Ok(())
        }

        slice_body!(|s| {
            Ok(Self {
                entity: read_var_int(s)?,
                command: read_string(s, MAX_STRING_CHARS)?,
                track_output: read_bool(s)?,
            })
        });
    }

    /// Edit Book: the pages and, when signing, the title.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct EditBook {
        /// The inventory slot of the book: 0 to 8 for the hotbar, 40 for the off hand.
        pub slot: i32,
        pub pages: Vec<String>,
        pub title: Option<String>,
    }

    impl Packet for EditBook {
        const ID: i32 = 0x17;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.slot);
            write_count(out, self.pages.len())?;
            for page in &self.pages {
                write_string(out, page, MAX_BOOK_PAGE_CHARS)?;
            }
            write_bool(out, self.title.is_some());
            if let Some(title) = &self.title {
                write_string(out, title, MAX_BOOK_TITLE_CHARS)?;
            }
            Ok(())
        }

        slice_body!(|s| {
            let slot = read_var_int(s)?;
            let n = read_count(s, 1)?;
            if n > MAX_BOOK_PAGES {
                return Err(Error::TooManyEntries {
                    len: n,
                    max: MAX_BOOK_PAGES,
                });
            }
            let mut pages = Vec::with_capacity(n);
            for _ in 0..n {
                pages.push(read_string(s, MAX_BOOK_PAGE_CHARS)?);
            }
            let title = if read_bool(s)? {
                Some(read_string(s, MAX_BOOK_TITLE_CHARS)?)
            } else {
                None
            };
            Ok(Self { slot, pages, title })
        });
    }

    /// Custom Click Action: a dialog button with the `custom` action. The
    /// same layout is sent in play (0x41) and in configuration (0x08). The payload has its
    /// length in front; none is a single end tag (`click_*` in `scenarios/1.21.11-network`). Its
    /// fields go out in the order of [`as_sent`].
    #[derive(Debug, Clone, PartialEq)]
    pub struct CustomClickAction {
        pub id: String,
        pub payload: Option<Nbt>,
    }

    pub const CONFIG_CUSTOM_CLICK_ID: i32 = 0x08;

    impl CustomClickAction {
        pub fn write(&self, out: &mut Vec<u8>) -> Result<()> {
            write_string(out, &self.id, MAX_ID_CHARS)?;
            let mut payload = Vec::new();
            match &self.payload {
                Some(tag) => write_network_nbt(&mut payload, &as_sent(tag))?,
                None => payload.push(TAG_END),
            }
            write_byte_array(out, &payload, MAX_CLICK_PAYLOAD)
        }

        pub fn read(s: &mut &[u8]) -> Result<Self> {
            let id = read_id(s)?;
            let payload = read_byte_array(s, MAX_CLICK_PAYLOAD)?;
            let payload = match payload.as_slice() {
                [TAG_END] => None,
                mut tag => Some(whole_body(&mut tag, read_network_nbt)?),
            };
            Ok(Self { id, payload })
        }
    }

    impl Packet for CustomClickAction {
        const ID: i32 = 0x41;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            self.write(out)
        }

        slice_body!(Self::read);
    }

    /// Seen Advancements: the player opened a tab or closed the screen.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum AdvancementTab {
        Open(String),
        Close,
    }

    impl Packet for AdvancementTab {
        const ID: i32 = 0x31;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            match self {
                Self::Open(id) => {
                    write_var_int(out, 0);
                    write_string(out, id, MAX_ID_CHARS)?;
                }
                Self::Close => write_var_int(out, 1),
            }
            Ok(())
        }

        slice_body!(|s| match read_var_int(s)? {
            0 => Ok(Self::Open(read_id(s)?)),
            1 => Ok(Self::Close),
            _ => Err(Error::InvalidNbt("unknown advancement tab action")),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::clientbound::*;
    use super::serverbound::*;
    use super::*;
    use crate::packet::Packet;

    fn text(s: &str) -> Nbt {
        Nbt::String(s.into())
    }

    // The fixtures below are written byte by byte from the protocol tables,
    // not produced by our encoder, so a mistake in both directions shows.
    #[test]
    fn open_sign_editor_fixture() {
        let mut wire = vec![0x3a];
        let pos = BlockPos { x: 1, y: 64, z: -2 };
        wire.extend_from_slice(&pos.to_packed().to_be_bytes());
        wire.push(0);
        let p = OpenSignEditor::decode(&wire).unwrap();
        assert_eq!(p, OpenSignEditor { pos, front: false });
        assert_eq!(p.encode().unwrap(), wire);
    }

    #[test]
    fn update_sign_wire_bytes() {
        let pos = BlockPos { x: 3, y: 70, z: 5 };
        let p = UpdateSign {
            pos,
            front: true,
            lines: ["ab".into(), String::new(), "c".into(), String::new()],
        };
        let mut wire = vec![0x3b];
        wire.extend_from_slice(&pos.to_packed().to_be_bytes());
        wire.extend_from_slice(&[1, 2, b'a', b'b', 0, 1, b'c', 0]);
        assert_eq!(p.encode().unwrap(), wire);
        assert_eq!(UpdateSign::decode(&wire).unwrap(), p);
    }

    /// The bytes after the packet id are the real client's (`14_buttons`, `18_states` and
    /// `17_minecart` in `scenarios/1.21.11-screens-command-block`, run 52960607910).
    #[test]
    fn program_command_block_matches_the_real_clients_bytes() {
        let at = [0, 0, 0, 0, 0, 0, 0x20, 0x05];
        for (body, command, mode, [track_output, conditional, always_active]) in [
            (
                &b"\x06say hi\x02\x01"[..],
                "say hi",
                CommandBlockMode::Impulse,
                [true, false, false],
            ),
            (
                b"\x06say hi\x01\x06",
                "say hi",
                CommandBlockMode::Repeat,
                [false, true, true],
            ),
            (
                b"\x01a\x00\x07",
                "a",
                CommandBlockMode::Chain,
                [true, true, true],
            ),
            (
                b"\x00\x02\x01",
                "",
                CommandBlockMode::Impulse,
                [true, false, false],
            ),
        ] {
            let wire = [&[0x35], &at[..], body].concat();
            let packet = ProgramCommandBlock {
                pos: BlockPos { x: 0, y: 5, z: 2 },
                command: command.into(),
                mode,
                track_output,
                conditional,
                always_active,
            };
            assert_eq!(packet.encode().unwrap(), wire);
            assert_eq!(ProgramCommandBlock::decode(&wire).unwrap(), packet);
        }
        let unknown = [&[0x35], &at[..], b"\x00\x03\x01"].concat();
        assert!(ProgramCommandBlock::decode(&unknown).is_err());

        let packet = ProgramCommandBlockMinecart {
            entity: 3,
            command: "say cart".into(),
            track_output: true,
        };
        let wire = b"\x36\x03\x08say cart\x01";
        assert_eq!(packet.encode().unwrap(), wire);
        assert_eq!(ProgramCommandBlockMinecart::decode(wire).unwrap(), packet);
    }

    #[test]
    fn open_book_and_clear_dialog_fixtures() {
        assert_eq!(OpenBook::decode(&[0x38, 1]).unwrap(), OpenBook { hand: 1 });
        assert_eq!(ClearDialog::decode(&[0x89, 1]).unwrap(), ClearDialog);
        assert!(ClearDialog::decode(&[0x89, 1, 0]).is_err());
    }

    #[test]
    fn show_dialog_registry_and_inline() {
        let reg = ShowDialog::decode(&[0x8a, 1, 3]).unwrap();
        assert_eq!(reg.dialog, DialogRef::Registry(2));
        let inline = ShowDialog {
            dialog: DialogRef::Inline(Nbt::Compound(vec![
                ("type".into(), text("minecraft:notice")),
                ("title".into(), text("Hi")),
            ])),
        };
        let wire = inline.encode().unwrap();
        assert_eq!(wire[..4], [0x8a, 1, 0, 10]);
        assert_eq!(ShowDialog::decode(&wire).unwrap(), inline);
        assert!(ShowDialog::decode(&[0x8a, 1, 0xff, 0xff, 0xff, 0xff, 0x0f]).is_err());
    }

    #[test]
    fn server_links_known_and_custom() {
        let mut wire = vec![0x87, 1, 2, 1, 6];
        wire.extend_from_slice(&[4, b'h', b't', b't', b'p']);
        wire.push(0);
        wire.extend_from_slice(&[8, 0, 1, b'x']);
        wire.extend_from_slice(&[1, b'u']);
        let p = ServerLinks::decode(&wire).unwrap();
        assert_eq!(p.links.len(), 2);
        assert_eq!(p.links[0].label, ServerLinkLabel::Known(6));
        assert_eq!(p.links[1].label, ServerLinkLabel::Custom(text("x")));
        assert_eq!(p.encode().unwrap(), wire);
    }

    #[test]
    fn server_links_cap_and_lying_count() {
        assert!(ServerLinks::decode(&[0x87, 1, 0xff, 0xff, 0x03]).is_err());
        let mut wire = vec![0x87, 1];
        write_var_int(&mut wire, (MAX_SERVER_LINKS + 1) as i32);
        wire.extend(std::iter::repeat_n(0u8, 5 * (MAX_SERVER_LINKS + 1)));
        assert!(ServerLinks::decode(&wire).is_err());
    }

    #[test]
    fn custom_click_action_wire_bytes() {
        let p = CustomClickAction {
            id: "a:b".into(),
            payload: Some(Nbt::Compound(vec![("k".into(), Nbt::Byte(1))])),
        };
        let wire = p.encode().unwrap();
        assert_eq!(
            wire,
            [0x41, 3, b'a', b':', b'b', 7, 10, 1, 0, 1, b'k', 1, 0]
        );
        assert_eq!(CustomClickAction::decode(&wire).unwrap(), p);
        let none = CustomClickAction {
            id: "a:b".into(),
            payload: None,
        };
        let wire = none.encode().unwrap();
        assert_eq!(wire, [0x41, 3, b'a', b':', b'b', 1, 0]);
        assert_eq!(CustomClickAction::decode(&wire).unwrap(), none);
        assert!(CustomClickAction::decode(&[0x41, 1, b'a', 9, 0]).is_err());
    }

    #[test]
    fn edit_book_wire_bytes_and_caps() {
        let p = EditBook {
            slot: 4,
            pages: vec!["hi".into()],
            title: Some("T".into()),
        };
        assert_eq!(p.encode().unwrap(), [0x17, 4, 1, 2, b'h', b'i', 1, 1, b'T']);
        assert_eq!(EditBook::decode(&p.encode().unwrap()).unwrap(), p);
        let mut wire = vec![0x17, 0];
        write_var_int(&mut wire, 101);
        wire.extend(std::iter::repeat_n(0u8, 101));
        wire.push(0);
        assert!(EditBook::decode(&wire).is_err());
    }

    #[test]
    fn advancement_tab_wire_bytes() {
        assert_eq!(AdvancementTab::Close.encode().unwrap(), [0x31, 1]);
        let open = AdvancementTab::Open("a:b".into());
        assert_eq!(open.encode().unwrap(), [0x31, 0, 3, b'a', b':', b'b']);
        assert_eq!(
            AdvancementTab::decode(&open.encode().unwrap()).unwrap(),
            open
        );
        assert!(AdvancementTab::decode(&[0x31, 2]).is_err());
    }

    #[test]
    fn select_tab_option() {
        assert_eq!(
            SelectAdvancementsTab::decode(&[0x53, 0]).unwrap(),
            SelectAdvancementsTab { id: None }
        );
        let p = SelectAdvancementsTab {
            id: Some("m:n".into()),
        };
        assert_eq!(
            SelectAdvancementsTab::decode(&p.encode().unwrap()).unwrap(),
            p
        );
    }

    #[test]
    fn update_advancements_round_trip_and_flags() {
        let p = UpdateAdvancements {
            reset: true,
            added: vec![
                Advancement {
                    id: "minecraft:story/root".into(),
                    parent: None,
                    display: Some(AdvancementDisplay {
                        title: text("Minecraft"),
                        description: text("The heart"),
                        icon: Slot::empty(),
                        frame: FRAME_TASK,
                        flags: FLAG_BACKGROUND,
                        background: Some("minecraft:gui/x.png".into()),
                        x: 0.0,
                        y: 0.0,
                    }),
                    requirements: vec![vec!["a".into()], vec!["b".into(), "c".into()]],
                    sends_telemetry: true,
                },
                Advancement {
                    id: "minecraft:story/mine_stone".into(),
                    parent: Some("minecraft:story/root".into()),
                    display: None,
                    requirements: vec![],
                    sends_telemetry: false,
                },
            ],
            removed: vec!["gone:x".into()],
            progress: vec![AdvancementProgress {
                id: "minecraft:story/root".into(),
                criteria: vec![
                    CriterionProgress {
                        criterion: "a".into(),
                        obtained: Some(1234),
                    },
                    CriterionProgress {
                        criterion: "b".into(),
                        obtained: None,
                    },
                ],
            }],
            show: true,
        };
        let wire = p.encode().unwrap();
        assert_eq!(UpdateAdvancements::decode(&wire).unwrap(), p);
        assert_eq!(wire[..4], [0x80, 1, 1, 2]);
    }

    #[test]
    fn update_advancements_hostile_counts_fail() {
        let mut wire = vec![0x80, 1, 0];
        write_var_int(&mut wire, i32::MAX);
        assert!(UpdateAdvancements::decode(&wire).is_err());
        assert!(UpdateAdvancements::decode(&[0x80, 1]).is_err());
        let mut groups = vec![0x80, 1, 1, 1, 1, b'a', 0, 0];
        write_var_int(&mut groups, 1000);
        groups.resize(groups.len() + 999, 0);
        assert!(matches!(
            UpdateAdvancements::decode(&groups),
            Err(Error::TooManyEntries {
                len: 1000,
                max: 999
            })
        ));
    }

    /// A data pack's goal for every item of the game: each criterion is a group of its own.
    #[test]
    fn an_advancement_with_over_a_thousand_criteria_is_read() {
        let names = || (0..1300).map(|at| format!("item_{at}"));
        let p = UpdateAdvancements {
            reset: true,
            added: vec![Advancement {
                id: "pack:every_item".into(),
                parent: None,
                display: None,
                requirements: names().map(|name| vec![name]).collect(),
                sends_telemetry: false,
            }],
            removed: Vec::new(),
            progress: vec![AdvancementProgress {
                id: "pack:every_item".into(),
                criteria: names()
                    .map(|criterion| CriterionProgress {
                        criterion,
                        obtained: Some(1),
                    })
                    .collect(),
            }],
            show: false,
        };
        let wire = p.encode().unwrap();
        assert_eq!(UpdateAdvancements::decode(&wire).unwrap(), p);
    }
}
