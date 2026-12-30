//! What players say to each other. Which packet a line travels in, who gets it in which order and
//! what sends a guest away is what a real host did (Oracle traces runs 52818416406, where guests may
//! use commands, and 52818421797, where they may not). Only the signatures are missing here: every
//! line goes out like the one of a guest without a chat key.

use mako_protocol::packet::Packet;
use mako_protocol::v774::hud::clientbound::{DisguisedChat, PlayerChat};
use mako_protocol::v774::hud::{ChatTypeBound, ChatTypeHolder, FilterMask};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::clientbound::SystemChat;

use super::super::commands::{string, tr};
use super::super::guests::{TOO_FAST, UNREADABLE, goodbye};
use super::super::session::Phase;
use super::State;
use crate::save::now_ms;

/// What a line or a command adds to a guest's haste, which falls by one with every tick, and the
/// haste that sends the guest away. It was the tenth line at once, the eleventh at ten a second and
/// the nineteenth at two a second; one a second was never too much.
const HASTE_OF_A_LINE: u32 = 20;
const MOST_HASTE: u32 = 200;
/// The chat modes of the Client Information packet.
const CHAT_SHOWN: i32 = 0;
const CHAT_HIDDEN: i32 = 2;

/// How a line looks, by its place in the game's registry `minecraft:chat_type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub(super) enum Way {
    Line = 0,
    Emote = 1,
    WhisperToYou = 2,
    WhisperOfYours = 3,
    Say = 4,
}

/// Something a player said, on its way to one other or to everybody.
pub(super) struct Said<'a> {
    pub sender: u64,
    pub text: &'a str,
    /// It came in a packet with no room for signatures. The others then get only the name with it,
    /// not the account.
    pub bare: bool,
}

/// The characters that send a guest away, with a line and with a command.
fn unreadable(typed: &str) -> bool {
    typed
        .chars()
        .any(|c| c == '\u{a7}' || c < ' ' || c == '\u{7f}')
}

impl State {
    /// A line without a slash in front.
    pub(super) fn say(&mut self, id: u64, text: &str) {
        if self.turned_away(id, text) {
            return;
        }
        let Some(peer) = self.peers.get(&id) else {
            return;
        };
        if peer.session.chat_mode() == CHAT_HIDDEN {
            let mut content = tr("chat.disabled.options", Vec::new());
            if let Nbt::Compound(parts) = &mut content {
                parts.push(("color".to_owned(), string("red")));
            }
            let action_bar = false;
            let line = SystemChat {
                content,
                action_bar,
            };
            if let Ok(payload) = line.encode() {
                let _ = peer.tx.send(payload);
            }
            return;
        }
        let bare = false;
        self.tell_everybody(
            Way::Line,
            &Said {
                sender: id,
                text,
                bare,
            },
        );
    }

    pub(super) fn tell_everybody(&mut self, way: Way, said: &Said<'_>) {
        let everybody: Vec<u64> = self.peers.keys().copied().collect();
        for receiver in everybody {
            self.tell(receiver, way, None, said);
        }
    }

    /// Hands a line to one player. `whispered_to` is whom the sender of a whisper spoke to.
    pub(super) fn tell(
        &mut self,
        receiver: u64,
        way: Way,
        whispered_to: Option<Nbt>,
        said: &Said<'_>,
    ) {
        let Some(sender) = self.peers.get(&said.sender).map(|peer| &peer.session) else {
            return;
        };
        let chat_type = ChatTypeBound {
            chat_type: ChatTypeHolder::Registry(way as i32),
            name: sender.chat_name(),
            target_name: whispered_to,
        };
        let uuid = sender.uuid();
        let Some(peer) = self.peers.get_mut(&receiver) else {
            return;
        };
        // Whoever is not in the world yet does not know the sender either.
        if !peer.announced
            || peer.session.phase() != Phase::Play
            || peer.session.chat_mode() != CHAT_SHOWN
        {
            return;
        }
        if said.bare {
            let message = string(said.text);
            if let Ok(payload) = (DisguisedChat { message, chat_type }).encode() {
                let _ = peer.tx.send(payload);
            }
            return;
        }
        let line = PlayerChat {
            global_index: peer.lines_told,
            sender: uuid,
            index: 0,
            signature: None,
            plain_message: said.text.to_owned(),
            timestamp: now_ms(),
            salt: 0,
            previous_messages: Vec::new(),
            unsigned_content: None,
            filter_mask: FilterMask::PassThrough,
            chat_type,
        };
        if let Ok(payload) = line.encode() {
            // A client leaves when a number is missing, so only a line that is sent counts.
            peer.lines_told = peer.lines_told.wrapping_add(1);
            let _ = peer.tx.send(payload);
        }
    }

    /// Sends a guest away that typed what nobody can type in the game. The owner stays; what they
    /// typed is dropped.
    pub(super) fn turned_away(&mut self, id: u64, typed: &str) -> bool {
        if !unreadable(typed) {
            return false;
        }
        self.send_away(id, UNREADABLE);
        true
    }

    /// Counts a line or a command. Who may use commands is never too fast.
    pub(super) fn hurry(&mut self, id: u64) {
        let Some(peer) = self.peers.get_mut(&id) else {
            return;
        };
        if !peer.session.is_guest() || peer.session.may_command() {
            return;
        }
        peer.haste = peer.haste.saturating_add(HASTE_OF_A_LINE);
        if peer.haste >= MOST_HASTE {
            self.send_away(id, TOO_FAST);
        }
    }

    fn send_away(&mut self, id: u64, reason: &str) {
        let Some(peer) = self.peers.get(&id).filter(|peer| peer.session.is_guest()) else {
            return;
        };
        if let Some(payload) = goodbye(peer.session.phase(), reason) {
            let _ = peer.tx.send(payload);
        }
        self.leave(id);
    }
}
