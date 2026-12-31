#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKey {
    Left,
    Right,
    Home,
    End,
    Delete,
    Backspace,
    SelectAll,
    Copy,
    Cut,
    Paste,
}

pub trait Clipboard {
    fn get(&mut self) -> Option<String>;
    fn set(&mut self, text: &str);
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextEdit {
    chars: Vec<char>,
    cursor: usize,
    anchor: usize,
    max_units: usize,
}

pub fn allowed_char(c: char) -> bool {
    c != '\u{a7}' && c >= ' ' && c != '\u{7f}'
}

fn units(chars: &[char]) -> usize {
    chars.iter().map(|c| c.len_utf16()).sum()
}

impl TextEdit {
    pub fn new(max_units: usize) -> Self {
        Self {
            max_units,
            ..Self::default()
        }
    }

    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn chars(&self) -> &[char] {
        &self.chars
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn selection(&self) -> Option<(usize, usize)> {
        (self.cursor != self.anchor)
            .then(|| (self.cursor.min(self.anchor), self.cursor.max(self.anchor)))
    }

    pub fn selected_text(&self) -> String {
        self.selection()
            .map(|(from, to)| self.chars[from..to].iter().collect())
            .unwrap_or_default()
    }

    pub fn before_cursor(&self) -> String {
        self.chars[..self.cursor].iter().collect()
    }

    pub fn slice(&self, from: usize, to: usize) -> String {
        let to = to.min(self.chars.len());
        let from = from.min(to);
        self.chars[from..to].iter().collect()
    }

    pub fn len(&self) -> usize {
        self.chars.len()
    }

    pub fn set(&mut self, text: &str) {
        self.chars.clear();
        self.cursor = 0;
        self.anchor = 0;
        self.insert(text);
    }

    /// Takes a text as it is, also characters that cannot be typed, up to the length that fits; it
    /// reads no further than that. The cursor goes to its end.
    pub fn set_as_given(&mut self, text: impl IntoIterator<Item = char>) {
        let mut left = self.max_units;
        let fits = text.into_iter().map_while(|c| {
            left = left.checked_sub(c.len_utf16())?;
            Some(c)
        });
        self.chars = fits.collect();
        self.cursor = self.chars.len();
        self.anchor = self.cursor;
    }

    pub fn clear(&mut self) {
        self.set("");
    }

    fn delete_selection(&mut self) -> bool {
        let Some((from, to)) = self.selection() else {
            return false;
        };
        self.chars.drain(from..to);
        self.cursor = from;
        self.anchor = from;
        true
    }

    pub fn insert(&mut self, text: &str) -> bool {
        let changed = self.delete_selection();
        let mut left = self.max_units.saturating_sub(units(&self.chars));
        let typed = text.chars().filter(|c| allowed_char(*c));
        let fits = typed.map_while(|c| {
            left = left.checked_sub(c.len_utf16())?;
            Some(c)
        });
        let after = self.chars.split_off(self.cursor);
        self.chars.extend(fits);
        let inserted = self.chars.len() > self.cursor;
        self.cursor = self.chars.len();
        self.chars.extend(after);
        self.anchor = self.cursor;
        changed || inserted
    }

    fn word_start(&self, from: usize) -> usize {
        let mut at = from;
        while at > 0 && self.chars[at - 1] == ' ' {
            at -= 1;
        }
        while at > 0 && self.chars[at - 1] != ' ' {
            at -= 1;
        }
        at
    }

    fn word_end(&self, from: usize) -> usize {
        let mut at = from;
        while at < self.chars.len() && self.chars[at] != ' ' {
            at += 1;
        }
        while at < self.chars.len() && self.chars[at] == ' ' {
            at += 1;
        }
        at
    }

    pub fn backspace(&mut self, word: bool) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.cursor == 0 {
            return false;
        }
        let from = if word {
            self.word_start(self.cursor)
        } else {
            self.cursor - 1
        };
        self.chars.drain(from..self.cursor);
        self.cursor = from;
        self.anchor = from;
        true
    }

    pub fn delete(&mut self, word: bool) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.cursor >= self.chars.len() {
            return false;
        }
        let to = if word {
            self.word_end(self.cursor)
        } else {
            self.cursor + 1
        };
        self.chars.drain(self.cursor..to);
        self.anchor = self.cursor;
        true
    }

    fn move_to(&mut self, at: usize, select: bool) {
        self.cursor = at.min(self.chars.len());
        if !select {
            self.anchor = self.cursor;
        }
    }

    pub fn left(&mut self, word: bool, select: bool) {
        if !select && let Some((from, _)) = self.selection() {
            self.move_to(from, false);
            return;
        }
        let at = if word {
            self.word_start(self.cursor)
        } else {
            self.cursor.saturating_sub(1)
        };
        self.move_to(at, select);
    }

    pub fn right(&mut self, word: bool, select: bool) {
        if !select && let Some((_, to)) = self.selection() {
            self.move_to(to, false);
            return;
        }
        let at = if word {
            self.word_end(self.cursor)
        } else {
            self.cursor + 1
        };
        self.move_to(at, select);
    }

    pub fn home(&mut self, select: bool) {
        self.move_to(0, select);
    }

    pub fn end(&mut self, select: bool) {
        self.move_to(self.chars.len(), select);
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.chars.len();
    }

    pub fn place_cursor(&mut self, at: usize, select: bool) {
        self.move_to(at, select);
    }

    pub fn apply(
        &mut self,
        key: EditKey,
        word: bool,
        select: bool,
        clipboard: &mut dyn Clipboard,
    ) -> bool {
        match key {
            EditKey::Left => self.left(word, select),
            EditKey::Right => self.right(word, select),
            EditKey::Home => self.home(select),
            EditKey::End => self.end(select),
            EditKey::SelectAll => self.select_all(),
            EditKey::Copy => {
                let text = self.selected_text();
                if !text.is_empty() {
                    clipboard.set(&text);
                }
            }
            EditKey::Cut => {
                return match self.cut() {
                    Some(text) => {
                        clipboard.set(&text);
                        true
                    }
                    None => false,
                };
            }
            EditKey::Paste => {
                return clipboard.get().is_some_and(|text| self.insert(&text));
            }
            EditKey::Delete => return self.delete(word),
            EditKey::Backspace => return self.backspace(word),
        }
        false
    }

    pub fn cut(&mut self) -> Option<String> {
        let text = self.selected_text();
        (!text.is_empty()).then(|| {
            self.delete_selection();
            text
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(text: &str) -> TextEdit {
        let mut edit = TextEdit::new(15);
        edit.set(text);
        edit
    }

    #[test]
    fn a_given_text_is_read_once_and_only_as_far_as_it_fits() {
        let mut e = TextEdit::new(15);
        let mut read = 0;
        e.set_as_given((0..1_000_000).map(|_| {
            read += 1;
            '\u{a7}'
        }));
        assert_eq!((e.len(), e.cursor(), read), (15, 15, 16));
        // The last letter would need the two halves of a pair.
        e.set_as_given("\u{1f600}".repeat(9).chars());
        assert_eq!(e.len(), 7);
        e.set_as_given("a\nb".chars());
        assert_eq!(e.text(), "a\nb");
    }

    #[test]
    fn typing_inserts_at_the_cursor_and_respects_the_limit() {
        let mut e = edit("ac");
        e.left(false, false);
        e.insert("b");
        assert_eq!(e.text(), "abc");
        assert_eq!(e.cursor(), 2);
        e.end(false);
        e.insert("0123456789abcdef");
        assert_eq!(e.text().chars().count(), 15);
    }

    #[test]
    fn a_pasted_text_stops_at_the_first_letter_that_does_not_fit() {
        let mut e = edit("ab");
        e.left(false, false);
        assert!(e.insert("0123456789\n\u{a7}xy\u{1f600}z"));
        assert_eq!(e.text(), "a0123456789xyb");
        assert_eq!(e.cursor(), 13);
        assert!(!e.insert("\u{1f600}"));
        e.select_all();
        assert!(e.insert(""));
        assert!(e.is_empty());
    }

    #[test]
    fn section_signs_and_controls_are_refused() {
        let mut e = edit("");
        assert!(!e.insert("\u{a7}\n\u{7f}"));
        assert!(e.is_empty());
    }

    #[test]
    fn shift_arrows_select_and_typing_replaces() {
        let mut e = edit("hello");
        e.home(false);
        e.right(false, true);
        e.right(false, true);
        assert_eq!(e.selected_text(), "he");
        e.insert("J");
        assert_eq!(e.text(), "Jllo");
        assert_eq!(e.selection(), None);
    }

    #[test]
    fn arrows_without_shift_collapse_the_selection() {
        let mut e = edit("hello");
        e.select_all();
        e.left(false, false);
        assert_eq!(e.cursor(), 0);
        e.select_all();
        e.right(false, false);
        assert_eq!(e.cursor(), 5);
    }

    #[test]
    fn backspace_and_delete_work_around_the_cursor() {
        let mut e = edit("abcd");
        e.left(false, false);
        e.backspace(false);
        assert_eq!(e.text(), "abd");
        e.delete(false);
        assert_eq!(e.text(), "ab");
        assert!(!e.delete(false));
        e.home(false);
        assert!(!e.backspace(false));
    }

    #[test]
    fn word_deletion_skips_spaces_then_the_word() {
        let mut e = edit("ab cd  ");
        e.backspace(true);
        assert_eq!(e.text(), "ab ");
        let mut e = edit("ab  cd");
        e.home(false);
        e.delete(true);
        assert_eq!(e.text(), "cd");
    }

    #[test]
    fn cut_and_paste_move_the_selection() {
        let mut e = edit("abcdef");
        e.home(false);
        e.right(false, true);
        e.right(false, true);
        assert_eq!(e.cut().as_deref(), Some("ab"));
        assert_eq!(e.text(), "cdef");
        e.end(false);
        e.insert("ab");
        assert_eq!(e.text(), "cdefab");
        assert_eq!(e.cut(), None);
    }

    #[test]
    fn word_motion_jumps_between_words() {
        let mut e = edit("one two three");
        e.home(false);
        e.right(true, false);
        assert_eq!(e.cursor(), 4);
        e.end(false);
        e.left(true, false);
        assert_eq!(e.cursor(), 8);
    }

    #[derive(Default)]
    struct Fake(Option<String>);

    impl Clipboard for Fake {
        fn get(&mut self) -> Option<String> {
            self.0.clone()
        }

        fn set(&mut self, text: &str) {
            self.0 = Some(text.to_owned());
        }
    }

    #[test]
    fn clipboard_keys_copy_cut_and_paste() {
        let mut clip = Fake::default();
        let mut e = edit("hello world");
        e.apply(EditKey::SelectAll, false, false, &mut clip);
        e.apply(EditKey::Copy, false, false, &mut clip);
        assert_eq!(clip.0.as_deref(), Some("hello world"));
        assert!(e.apply(EditKey::Cut, false, false, &mut clip));
        assert!(e.is_empty());
        assert!(e.apply(EditKey::Paste, false, false, &mut clip));
        assert_eq!(e.text(), "hello world");
        e.clear();
        clip.0 = Some("a\nb\u{a7}c".into());
        e.apply(EditKey::Paste, false, false, &mut clip);
        assert_eq!(e.text(), "abc");
    }

    #[test]
    fn surrogate_pairs_count_as_two_units() {
        let mut e = TextEdit::new(3);
        e.insert("\u{1f600}\u{1f600}");
        assert_eq!(e.len(), 1);
        e.insert("ab");
        assert_eq!(e.text().chars().count(), 2);
    }
}
