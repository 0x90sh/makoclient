//! Writing, signing and reading books (`1.21.11-own-books`, run 52884573391).

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::screens::clientbound::OpenBook;
use mako_protocol::v774::screens::serverbound::EditBook;
use mako_protocol::v774::slot::{
    DataComponent, FilterableNbt, FilterableString, WrittenBookContent,
};

use super::body::OFF_HAND;
use super::{HOTBAR_MENU_FIRST, Output, Session, SessionError};

const WRITABLE_BOOK: &str = "minecraft:writable_book";
const WRITTEN_BOOK: &str = "minecraft:written_book";
/// The off hand as the packet counts the slots.
const OFF_HAND_SLOT: i32 = 40;
const MAX_TITLE_CHARS: usize = 32;

impl Session {
    /// Puts the pages into the book, which a title closes for good. The packet itself holds no more
    /// than 100 pages of 1024 characters.
    pub(super) fn edit_book(
        &mut self,
        edit: EditBook,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        let menu = match edit.slot {
            0..=8 => HOTBAR_MENU_FIRST + edit.slot as usize,
            OFF_HAND_SLOT => OFF_HAND,
            _ => return Ok(()),
        };
        let too_long = |title: &String| title.chars().count() > MAX_TITLE_CHARS;
        let items = &self.config.items;
        let writable = items.index(WRITABLE_BOOK).map(i32::from);
        let book = &mut self.inventory.player_slots[menu];
        if book.is_empty()
            || Some(book.item_id) != writable
            || edit.title.as_ref().is_some_and(too_long)
        {
            return Ok(());
        }
        let content = match edit.title {
            None => DataComponent::WritableBookContent(edit.pages.into_iter().map(plain).collect()),
            Some(title) => {
                let Some(written) = items.index(WRITTEN_BOOK).map(i32::from) else {
                    return Ok(());
                };
                book.item_id = written;
                let page = |text| FilterableNbt {
                    raw: Nbt::String(text),
                    filtered: None,
                };
                DataComponent::WrittenBookContent(Box::new(WrittenBookContent {
                    title: plain(title),
                    author: self.name.clone(),
                    generation: 0,
                    pages: edit.pages.into_iter().map(page).collect(),
                    // Plain text holds nothing that has to be filled in at the first look.
                    resolved: true,
                }))
            }
        };
        book.added
            .retain(|component| !matches!(component, DataComponent::WritableBookContent(_)));
        book.added.push(content);
        self.send_slot_updates(&[menu], out)
    }

    /// Lets the client show the written book in `hand`; false when there is none.
    pub(super) fn open_book(&self, hand: i32, out: &mut Output) -> Result<bool, SessionError> {
        if self.hand_item_name(hand).as_deref() != Some(WRITTEN_BOOK) {
            return Ok(false);
        }
        out.send(&OpenBook { hand })?;
        Ok(true)
    }
}

fn plain(raw: String) -> FilterableString {
    FilterableString {
        raw,
        filtered: None,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mako_protocol::packet::{Packet, packet_id};
    use mako_protocol::v774::slot::Slot;
    use mako_protocol::v774::slot::clientbound::ContainerSetSlot;
    use mako_world_v774::ItemRegistry;

    use super::*;
    use crate::v774::session::ServerConfig;

    const ITEMS: &[u8] = br#"{"minecraft:air": {}, "minecraft:writable_book": {},
        "minecraft:written_book": {}, "minecraft:stone": {}}"#;

    fn item(session: &Session, name: &str) -> i32 {
        i32::from(session.config.items.index(name).unwrap())
    }

    /// A player with a book and quill in the third slot and the off hand, and stone beside it.
    fn session() -> Session {
        let items = ItemRegistry::from_items_report(ITEMS).unwrap();
        let mut session = Session::new(ServerConfig {
            items: Arc::new(items),
            ..Default::default()
        });
        session.name = "Writer".into();
        for (menu, name) in [
            (HOTBAR_MENU_FIRST + 2, WRITABLE_BOOK),
            (HOTBAR_MENU_FIRST + 3, "minecraft:stone"),
            (OFF_HAND, WRITABLE_BOOK),
        ] {
            let item_id = item(&session, name);
            session.inventory.player_slots[menu] = Slot {
                count: 1,
                item_id,
                added: vec![DataComponent::CustomName(Nbt::String("Diary".into()))],
                removed: Vec::new(),
            };
        }
        session
    }

    fn edit(slot: i32, pages: &[&str], title: Option<&str>) -> EditBook {
        EditBook {
            slot,
            pages: pages.iter().map(|page| page.to_string()).collect(),
            title: title.map(Into::into),
        }
    }

    fn pages(stack: &Slot) -> Vec<String> {
        let content = stack.added.iter().find_map(|component| match component {
            DataComponent::WritableBookContent(pages) => Some(pages),
            _ => None,
        });
        content
            .unwrap()
            .iter()
            .map(|page| page.raw.clone())
            .collect()
    }

    #[test]
    fn the_pages_stay_in_the_book_and_are_told_to_the_client() {
        let mut session = session();
        for (slot, menu) in [(2, HOTBAR_MENU_FIRST + 2), (40, OFF_HAND)] {
            for text in [&["one", "", "three"][..], &["other"], &[]] {
                let mut out = Output::default();
                session.edit_book(edit(slot, text, None), &mut out).unwrap();
                let told = ContainerSetSlot::decode(&out.own[0]).unwrap();
                assert_eq!((told.slot, out.own.len()), (menu as i16, 1));
                assert_eq!(told.item, session.inventory.player_slots[menu]);
                assert_eq!(pages(&told.item), text);
                assert_eq!(told.item.added.len(), 2, "the name and one text");
                assert_eq!(told.item.item_id, item(&session, WRITABLE_BOOK));
            }
        }
    }

    #[test]
    fn a_signed_book_is_closed_and_opens_to_be_read() {
        let mut session = session();
        session.inventory.set_held_slot(2);
        let mut out = Output::default();
        assert!(!session.open_book(0, &mut out).unwrap());
        session
            .edit_book(edit(2, &["one", "two"], Some("My Book")), &mut out)
            .unwrap();
        let book = session.inventory.player_slots[HOTBAR_MENU_FIRST + 2].clone();
        assert_eq!(book.item_id, item(&session, WRITTEN_BOOK));
        let [
            DataComponent::CustomName(_),
            DataComponent::WrittenBookContent(content),
        ] = &book.added[..]
        else {
            panic!("{:?}", book.added);
        };
        assert_eq!(content.title.raw, "My Book");
        assert_eq!((&*content.author, content.generation), ("Writer", 0));
        let text: Vec<_> = content.pages.iter().map(|p| p.raw.as_str()).collect();
        assert_eq!(text, [Some("one"), Some("two")]);

        // The recorded answer to the next use click.
        let mut out = Output::default();
        assert!(session.open_book(0, &mut out).unwrap());
        assert_eq!(packet_id(&out.own[0]).unwrap(), OpenBook::ID);
        assert_eq!(OpenBook::decode(&out.own[0]).unwrap().hand, 0);

        session
            .edit_book(edit(2, &["changed"], None), &mut out)
            .unwrap();
        assert_eq!(session.inventory.player_slots[HOTBAR_MENU_FIRST + 2], book);
    }

    #[test]
    fn only_a_book_and_quill_takes_text() {
        let mut session = session();
        let before = session.inventory.player_slots.clone();
        let long = "t".repeat(MAX_TITLE_CHARS + 1);
        let mut out = Output::default();
        for refused in [
            edit(3, &["on stone"], None),
            edit(4, &["on nothing"], Some("Title")),
            edit(9, &["not in a hand"], None),
            edit(-1, &["nowhere"], None),
            edit(i32::MAX, &["nowhere"], None),
            edit(2, &["title too long"], Some(&long)),
        ] {
            session.edit_book(refused, &mut out).unwrap();
        }
        assert_eq!(session.inventory.player_slots, before);
        assert!(out.own.is_empty());
        let too_many = edit(2, &["p"; 101], None).encode();
        assert!(too_many.is_err() || EditBook::decode(&too_many.unwrap()).is_err());
        assert!(edit(2, &[&"x".repeat(1025)], None).encode().is_err());
    }
}
