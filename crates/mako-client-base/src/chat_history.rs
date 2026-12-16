const MAX_SENT: usize = 100;

#[derive(Debug, Default)]
pub struct ChatHistory {
    sent: Vec<String>,
    at: Option<usize>,
    draft: String,
}

impl ChatHistory {
    pub fn push(&mut self, text: &str) {
        self.reset();
        if text.trim().is_empty() || self.sent.last().is_some_and(|last| last == text) {
            return;
        }
        if self.sent.len() == MAX_SENT {
            self.sent.remove(0);
        }
        self.sent.push(text.to_string());
    }

    pub fn reset(&mut self) {
        self.at = None;
        self.draft.clear();
    }

    pub fn older(&mut self, current: &str) -> Option<&str> {
        let next = match self.at {
            None => {
                let last = self.sent.len().checked_sub(1)?;
                self.draft = current.to_string();
                last
            }
            Some(0) => return None,
            Some(at) => at - 1,
        };
        self.at = Some(next);
        self.sent.get(next).map(String::as_str)
    }

    pub fn newer(&mut self) -> Option<&str> {
        let next = self.at? + 1;
        if next < self.sent.len() {
            self.at = Some(next);
            self.sent.get(next).map(String::as_str)
        } else {
            self.at = None;
            Some(&self.draft)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn up_and_down_walk_the_sent_messages_and_restore_the_draft() {
        let mut history = ChatHistory::default();
        assert_eq!(history.older("x"), None);
        assert_eq!(history.newer(), None);
        history.push("/play uhc");
        history.push("gg");
        assert_eq!(history.older("dra"), Some("gg"));
        assert_eq!(history.older("gg"), Some("/play uhc"));
        assert_eq!(history.older("/play uhc"), None);
        assert_eq!(history.newer(), Some("gg"));
        assert_eq!(history.newer(), Some("dra"));
        assert_eq!(history.newer(), None);
    }

    #[test]
    fn repeats_and_blanks_are_not_kept_and_the_list_is_capped() {
        let mut history = ChatHistory::default();
        history.push("a");
        history.push("a");
        history.push("  ");
        assert_eq!(history.sent, ["a"]);
        history.push(" /kill");
        assert_eq!(history.older(""), Some(" /kill"));
        for i in 0..250 {
            history.push(&i.to_string());
        }
        assert_eq!(history.sent.len(), MAX_SENT);
        assert_eq!(history.older(""), Some("249"));
    }
}
