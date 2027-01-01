//! Text with parts that may be cut, such as the name of a world, so that the words around them stay.

const CUT: &str = "...";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fitted(Vec<Part>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Part {
    text: String,
    may_be_cut: bool,
}

impl From<String> for Fitted {
    fn from(text: String) -> Self {
        Self::default().keep(&text)
    }
}

impl From<&str> for Fitted {
    fn from(text: &str) -> Self {
        Self::default().keep(text)
    }
}

impl Fitted {
    pub fn keep(self, text: &str) -> Self {
        self.with(text, false)
    }

    /// Long parts are cut before short ones.
    pub fn may_cut(self, text: &str) -> Self {
        self.with(text, true)
    }

    fn with(mut self, text: &str, may_be_cut: bool) -> Self {
        self.0.push(Part {
            text: text.into(),
            may_be_cut,
        });
        self
    }

    /// The whole text.
    pub fn text(&self) -> String {
        self.0.iter().map(|part| part.text.as_str()).collect()
    }

    /// The text in at most `most` lines of the width `max`. If cutting the parts that may be cut is
    /// not enough, the end is cut too.
    pub fn lines(&self, most: usize, max: f32, mut width: impl FnMut(&str) -> f32) -> Vec<String> {
        let whole = wrap(&self.text(), max, &mut width);
        if whole.len() <= most {
            return whole;
        }
        let longest = self.0.iter().filter(|part| part.may_be_cut);
        let longest = longest.map(|part| part.text.chars().count()).max();
        let mut best = None;
        let (mut low, mut high) = (0, longest.unwrap_or(0));
        while low < high {
            let chars = low.midpoint(high);
            let lines = wrap(&self.cut_to(chars), max, &mut width);
            if lines.len() <= most {
                best = Some(lines);
                low = chars + 1;
            } else {
                high = chars;
            }
        }
        best.unwrap_or_else(|| {
            let mut lines = wrap(&self.cut_to(0), max, &mut width);
            if lines.len() > most {
                lines.truncate(most);
                if let Some(last) = lines.last_mut() {
                    while !last.is_empty() && width(&format!("{last}{CUT}")) > max {
                        last.pop();
                    }
                    last.push_str(CUT);
                }
            }
            lines
        })
    }

    fn cut_to(&self, chars: usize) -> String {
        let mut text = String::new();
        for part in &self.0 {
            if part.may_be_cut && part.text.chars().count() > chars {
                text.extend(part.text.chars().take(chars));
                text.truncate(text.trim_end().len());
                text.push_str(CUT);
            } else {
                text.push_str(&part.text);
            }
        }
        text
    }
}

fn wrap(text: &str, max: f32, width: &mut impl FnMut(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let longer = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if width(&longer) <= max {
            line = longer;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        for c in word.chars() {
            line.push(c);
            if line.chars().nth(1).is_some() && width(&line) > max {
                line.pop();
                lines.push(std::mem::replace(&mut line, c.to_string()));
            }
        }
    }
    lines.push(line);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &Fitted, most: usize, max: f32) -> Vec<String> {
        let lines = text.lines(most, max, |text| text.chars().count() as f32);
        assert!(lines.len() <= most);
        assert!(lines.iter().all(|line| line.chars().count() as f32 <= max));
        lines
    }

    #[test]
    fn a_name_is_cut_and_the_words_after_it_stay() {
        let title = |name| Fitted::from("'").may_cut(name).keep("' is damaged");
        assert_eq!(lines(&title("Hills"), 1, 20.0), ["'Hills' is damaged"]);
        assert_eq!(
            lines(&title("Hills of Home"), 1, 21.0),
            ["'Hills...' is damaged"]
        );
        assert_eq!(
            lines(&title("Hills of Home"), 1, 16.0),
            ["'...' is damaged"]
        );
        assert_eq!(title("Hills").text(), "'Hills' is damaged");
    }

    #[test]
    fn two_lines_are_used_before_anything_is_cut() {
        let message = Fitted::from("'")
            .may_cut("Hills of Home")
            .keep("' is saved now.");
        assert_eq!(
            lines(&message, 2, 20.0),
            ["'Hills of Home' is", "saved now."]
        );
        assert_eq!(lines(&message, 1, 21.0), ["'Hi...' is saved now."]);
    }

    #[test]
    fn the_longest_part_is_cut_first() {
        let message = Fitted::from("'")
            .may_cut("Home")
            .keep("' failed: ")
            .may_cut("the process cannot access the file")
            .keep(". Close again.");
        let shown = lines(&message, 2, 25.0).join(" ");
        assert!(shown.starts_with("'Home' failed: the process"), "{shown}");
        assert!(shown.ends_with("... Close again."), "{shown}");
    }

    #[test]
    fn text_that_may_not_be_cut_loses_its_end_and_long_words_are_split() {
        let words = Fitted::from("one two three four");
        assert_eq!(lines(&words, 2, 8.0), ["one two", "three..."]);
        let word = Fitted::from("abcdefghijkl");
        assert_eq!(lines(&word, 3, 5.0), ["abcde", "fghij", "kl"]);
        assert_eq!(lines(&word, 1, 5.0), ["ab..."]);
        assert_eq!(lines(&Fitted::default(), 1, 5.0), [""]);
    }
}
