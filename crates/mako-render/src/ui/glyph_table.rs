const PAGE: usize = 64;

/// Glyphs by character. Text is measured and drawn one character at a time, so a lookup is two array
/// reads instead of a hash.
pub(super) struct GlyphTable<T> {
    pages: Vec<Option<Box<[Option<T>; PAGE]>>>,
}

impl<T: Copy> GlyphTable<T> {
    pub(super) fn new() -> Self {
        Self { pages: Vec::new() }
    }

    #[inline]
    pub(super) fn get(&self, ch: char) -> Option<T> {
        let at = ch as usize;
        self.pages.get(at / PAGE)?.as_ref()?[at % PAGE]
    }

    pub(super) fn insert(&mut self, ch: char, glyph: T) {
        let at = ch as usize;
        let page = at / PAGE;
        if self.pages.len() <= page {
            self.pages.resize_with(page + 1, || None);
        }
        self.pages[page].get_or_insert_with(|| Box::new([None; PAGE]))[at % PAGE] = Some(glyph);
    }

    pub(super) fn clear(&mut self) {
        self.pages.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_was_put_in_and_nothing_else() {
        let mut table = GlyphTable::new();
        for (value, ch) in ['\0', 'A', '?', '@', '\u{4e2d}', char::MAX]
            .into_iter()
            .enumerate()
        {
            assert_eq!(table.get(ch), None);
            table.insert(ch, value);
            assert_eq!(table.get(ch), Some(value));
        }
        assert_eq!(table.get('A'), Some(1));
        assert_eq!(table.get('B'), None);
        table.insert('A', 9);
        assert_eq!(table.get('A'), Some(9));
        table.clear();
        assert_eq!(table.get('A'), None);
    }
}
