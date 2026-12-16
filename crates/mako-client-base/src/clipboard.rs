use mako_inventory::text_edit::Clipboard;

pub struct SystemClipboard {
    inner: Option<arboard::Clipboard>,
}

impl SystemClipboard {
    pub fn new() -> Self {
        let inner = match arboard::Clipboard::new() {
            Ok(clipboard) => Some(clipboard),
            Err(error) => {
                log::warn!("clipboard unavailable: {error}");
                None
            }
        };
        Self { inner }
    }
}

impl Clipboard for SystemClipboard {
    fn get(&mut self) -> Option<String> {
        self.inner.as_mut()?.get_text().ok()
    }

    fn set(&mut self, text: &str) {
        if let Some(clipboard) = self.inner.as_mut()
            && let Err(error) = clipboard.set_text(text.to_owned())
        {
            log::warn!("cannot write the clipboard: {error}");
        }
    }
}
