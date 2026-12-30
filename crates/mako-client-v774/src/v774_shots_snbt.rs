//! A small reader for the SNBT text in oracle scenario commands (`setblock ... {front_text:{...}}`).
//! It reads what the scenarios write: compounds, lists, quoted and bare strings, and numbers with
//! the `b`, `s`, `L`, `f` and `d` suffixes. Anything else is an error.

use anyhow::{Result, bail};
use mako_protocol::v774::nbt::Nbt;

const MAX_DEPTH: usize = 16;

pub fn parse(text: &str) -> Result<Nbt> {
    let mut reader = Reader {
        bytes: text.as_bytes(),
        at: 0,
    };
    let value = reader.value(0)?;
    reader.skip_space();
    if reader.at != reader.bytes.len() {
        bail!("trailing text after the value at {}", reader.at);
    }
    Ok(value)
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn skip_space(&mut self) {
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_space();
        self.bytes.get(self.at).copied()
    }

    fn expect(&mut self, byte: u8) -> Result<()> {
        if self.peek() == Some(byte) {
            self.at += 1;
            Ok(())
        } else {
            bail!("expected {:?} at {}", byte as char, self.at)
        }
    }

    fn value(&mut self, depth: usize) -> Result<Nbt> {
        if depth > MAX_DEPTH {
            bail!("nested too deep");
        }
        match self.peek() {
            Some(b'{') => {
                self.at += 1;
                let mut entries = Vec::new();
                while self.peek() != Some(b'}') {
                    let key = self.word()?;
                    self.expect(b':')?;
                    entries.push((key, self.value(depth + 1)?));
                    if self.peek() == Some(b',') {
                        self.at += 1;
                    }
                }
                self.at += 1;
                Ok(Nbt::Compound(entries))
            }
            Some(b'[') => {
                self.at += 1;
                if self.bytes[self.at..].starts_with(b"I;") {
                    self.at += 2;
                    return self.numbers();
                }
                let mut items = Vec::new();
                while self.peek() != Some(b']') {
                    items.push(self.value(depth + 1)?);
                    if self.peek() == Some(b',') {
                        self.at += 1;
                    }
                }
                self.at += 1;
                Ok(Nbt::List(items))
            }
            Some(b'"' | b'\'') => Ok(Nbt::String(self.quoted()?)),
            Some(_) => {
                let word = self.word()?;
                Ok(number(&word).unwrap_or(Nbt::String(word)))
            }
            None => bail!("unexpected end"),
        }
    }

    /// The rest of `[I;1,2]`.
    fn numbers(&mut self) -> Result<Nbt> {
        let mut numbers = Vec::new();
        while self.peek() != Some(b']') {
            numbers.push(self.word()?.parse()?);
            if self.peek() == Some(b',') {
                self.at += 1;
            }
        }
        self.at += 1;
        Ok(Nbt::IntArray(numbers))
    }

    fn quoted(&mut self) -> Result<String> {
        let quote = self.bytes[self.at];
        self.at += 1;
        let mut out = Vec::new();
        while let Some(&byte) = self.bytes.get(self.at) {
            self.at += 1;
            if byte == quote {
                return Ok(String::from_utf8(out)?);
            }
            if byte == b'\\' {
                let Some(&next) = self.bytes.get(self.at) else {
                    break;
                };
                self.at += 1;
                // `\u00e4` is a letter by its number, as the real game reads it.
                let hex = self
                    .bytes
                    .get(self.at..self.at + 4)
                    .filter(|_| next == b'u');
                let letter = hex
                    .and_then(|hex| u32::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok())
                    .and_then(char::from_u32);
                if let Some(letter) = letter {
                    self.at += 4;
                    out.extend(letter.encode_utf8(&mut [0; 4]).bytes());
                } else {
                    out.push(if next == b'n' { b'\n' } else { next });
                }
            } else {
                out.push(byte);
            }
        }
        bail!("unterminated string")
    }

    fn word(&mut self) -> Result<String> {
        if matches!(self.peek(), Some(b'"' | b'\'')) {
            return self.quoted();
        }
        let start = self.at;
        while self
            .bytes
            .get(self.at)
            .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b'+'))
        {
            self.at += 1;
        }
        if start == self.at {
            bail!("expected a word at {start}");
        }
        Ok(String::from_utf8(self.bytes[start..self.at].to_vec())?)
    }
}

fn number(word: &str) -> Option<Nbt> {
    match word {
        "true" => return Some(Nbt::Byte(1)),
        "false" => return Some(Nbt::Byte(0)),
        _ => {}
    }
    let (digits, suffix) = match word.chars().last()? {
        c @ ('b' | 'B' | 's' | 'S' | 'L' | 'l' | 'f' | 'F' | 'd' | 'D') => {
            (&word[..word.len() - 1], Some(c.to_ascii_lowercase()))
        }
        _ => (word, None),
    };
    Some(match suffix {
        Some('b') => Nbt::Byte(digits.parse().ok()?),
        Some('s') => Nbt::Short(digits.parse().ok()?),
        Some('l') => Nbt::Long(digits.parse().ok()?),
        Some('f') => Nbt::Float(digits.parse().ok()?),
        Some('d') => Nbt::Double(digits.parse().ok()?),
        _ if digits.contains('.') => Nbt::Double(digits.parse().ok()?),
        _ => Nbt::Int(digits.parse().ok()?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_sign_tag() {
        let tag = parse(
            r#"{front_text:{messages:["Shop","", 'a"b'],color:"red",has_glowing_text:1b},is_waxed:0b}"#,
        )
        .unwrap();
        let front = tag.get("front_text").unwrap();
        assert_eq!(front.get("color").and_then(Nbt::as_str), Some("red"));
        assert_eq!(front.get("has_glowing_text"), Some(&Nbt::Byte(1)));
        let Some(Nbt::List(lines)) = front.get("messages") else {
            panic!("messages is a list");
        };
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[2].as_str(), Some("a\"b"));
        assert_eq!(tag.get("is_waxed"), Some(&Nbt::Byte(0)));
    }

    #[test]
    fn letters_are_read_by_their_number() {
        assert_eq!(
            parse(r#""\u00e4\n\"\u65e5""#).unwrap().as_str(),
            Some("\u{e4}\n\"\u{65e5}")
        );
        assert_eq!(parse(r#""\u00""#).unwrap().as_str(), Some("u00"));
    }

    #[test]
    fn numbers_keep_their_suffix_types() {
        assert_eq!(parse("3").unwrap(), Nbt::Int(3));
        assert_eq!(parse("2.5").unwrap(), Nbt::Double(2.5));
        assert_eq!(parse("7L").unwrap(), Nbt::Long(7));
        assert_eq!(parse("1.5f").unwrap(), Nbt::Float(1.5));
    }

    #[test]
    fn reads_an_id() {
        let id = parse("{id:[I;0, 0,0,-5]}").unwrap();
        assert_eq!(id.get("id"), Some(&Nbt::IntArray(vec![0, 0, 0, -5])));
        assert!(parse("{id:[I;1,x]}").is_err());
    }

    #[test]
    fn rejects_runaway_nesting_and_trailing_text() {
        assert!(parse(&"[".repeat(40)).is_err());
        assert!(parse("{a:1} x").is_err());
        assert!(parse("{a:").is_err());
    }
}
