use std::sync::LazyLock;

use mako_protocol::nbt::{Nbt, write_root};
use mako_protocol::slot::read_slot;
use mako_world::ItemStack;
use serde_json::Value;

const MAX_BYTES: usize = 16 * 1024;
const MAX_DEPTH: usize = 16;
const MAX_TAGS: usize = 1024;

static ITEM_IDS: LazyLock<Vec<(&str, u16)>> = LazyLock::new(|| {
    include_str!("item-registry-189.txt")
        .lines()
        .filter_map(|line| {
            let (name, id) = line.split_once(' ')?;
            Some((name.strip_prefix("minecraft:")?, id.parse().ok()?))
        })
        .collect()
});

pub fn registry_name(id: u16) -> Option<&'static str> {
    ITEM_IDS
        .iter()
        .find(|&&(_, known)| known == id)
        .map(|&(name, _)| name)
}

pub fn item_id(word: &str) -> Option<u16> {
    let name = word.strip_prefix("minecraft:").unwrap_or(word);
    if let Ok(i) = ITEM_IDS.binary_search_by_key(&name, |&(key, _)| key) {
        return Some(ITEM_IDS[i].1);
    }
    let id: u16 = word.parse().ok()?;
    registry_name(id).map(|_| id)
}

pub fn item_names() -> impl Iterator<Item = &'static str> {
    ITEM_IDS.iter().map(|&(name, _)| name)
}

pub fn decode(value: &Value) -> Option<ItemStack> {
    let mut text = String::new();
    append_text(value, &mut text, 0)?;
    let mut parser = Parser {
        input: &text,
        remaining: MAX_TAGS,
    };
    if !parser.eat('{') {
        return None;
    }
    let root = parser.compound(0)?;
    if !parser.input.trim().is_empty() {
        return None;
    }
    let item = match root.get("id")? {
        Nbt::String(name) => {
            let name = name.strip_prefix("minecraft:").unwrap_or(name);
            let i = ITEM_IDS.binary_search_by_key(&name, |&(key, _)| key).ok()?;
            ITEM_IDS[i].1
        }
        id => {
            let id = u16::try_from(id.as_int()?).ok()?;
            ITEM_IDS
                .iter()
                .any(|&(_, known)| known == id)
                .then_some(id)?
        }
    };
    let count = match root.get("Count") {
        Some(count) => i8::try_from(count.as_int()?).ok()?,
        None => 1,
    };
    let damage = match root.get("Damage") {
        Some(damage) => i16::try_from(damage.as_int()?).ok()?.max(0),
        None => 0,
    };
    let tag = root.get("tag");
    if count <= 0 || tag.is_some_and(|tag| !matches!(tag, Nbt::Compound(_))) {
        return None;
    }
    let mut slot = Vec::new();
    slot.extend(item.to_be_bytes());
    slot.extend(count.to_be_bytes());
    slot.extend(damage.to_be_bytes());
    write_root(&mut slot, tag);
    read_slot(&mut slot.as_slice()).ok().flatten()
}

fn append_text(value: &Value, text: &mut String, depth: usize) -> Option<()> {
    if depth > MAX_DEPTH {
        return None;
    }
    match value {
        Value::String(part) if text.len() + part.len() <= MAX_BYTES => text.push_str(part),
        Value::Object(map) => {
            append_text(map.get("text")?, text, depth + 1)?;
            if let Some(extra) = map.get("extra") {
                append_text(extra, text, depth + 1)?;
            }
        }
        Value::Array(parts) => {
            for part in parts {
                append_text(part, text, depth + 1)?;
            }
        }
        _ => return None,
    }
    Some(())
}

struct Parser<'a> {
    input: &'a str,
    remaining: usize,
}

impl<'a> Parser<'a> {
    fn eat(&mut self, token: char) -> bool {
        self.input = self.input.trim_start();
        if let Some(rest) = self.input.strip_prefix(token) {
            self.input = rest;
            true
        } else {
            false
        }
    }

    fn bare(&mut self, key: bool) -> Option<&'a str> {
        self.input = self.input.trim_start();
        let end = self
            .input
            .find(|c: char| {
                c.is_whitespace()
                    || matches!(c, ',' | '{' | '}' | '[' | ']' | '"')
                    || (key && c == ':')
            })
            .unwrap_or(self.input.len());
        let (value, rest) = self.input.split_at(end);
        self.input = rest;
        (!value.is_empty()).then_some(value)
    }

    fn quoted(&mut self) -> Option<String> {
        let mut text = String::new();
        let mut chars = self.input.char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => {
                    self.input = &self.input[i + 1..];
                    return Some(text);
                }
                '\\' => match chars.next()?.1 {
                    escaped @ ('"' | '\\') => text.push(escaped),
                    other => {
                        text.push('\\');
                        text.push(other);
                    }
                },
                _ => text.push(c),
            }
        }
        None
    }

    fn compound(&mut self, depth: usize) -> Option<Nbt> {
        let mut entries = Vec::new();
        if !self.eat('}') {
            loop {
                let key = if self.eat('"') {
                    self.quoted()?
                } else {
                    self.bare(true)?.to_owned()
                };
                if !self.eat(':') || entries.iter().any(|(existing, _)| existing == &key) {
                    return None;
                }
                entries.push((key, self.tag(depth + 1)?));
                if self.eat('}') {
                    break;
                }
                if !self.eat(',') {
                    return None;
                }
            }
        }
        Some(Nbt::Compound(entries))
    }

    fn list(&mut self, depth: usize) -> Option<Nbt> {
        let mut values = Vec::new();
        let mut indexed = false;
        if !self.eat(']') {
            loop {
                self.input = self.input.trim_start();
                let digits = self.input.bytes().take_while(u8::is_ascii_digit).count();
                let has_index = digits > 0 && self.input[digits..].starts_with(':');
                if values.is_empty() {
                    indexed = has_index;
                }
                if has_index != indexed {
                    return None;
                }
                if has_index {
                    let index = self.input[..digits].parse::<usize>().ok()?;
                    if index != values.len() {
                        return None;
                    }
                    self.input = &self.input[digits + 1..];
                }
                let value = self.tag(depth + 1)?;
                if values.first().is_some_and(|first| {
                    std::mem::discriminant(first) != std::mem::discriminant(&value)
                }) {
                    return None;
                }
                values.push(value);
                if self.eat(']') {
                    break;
                }
                if !self.eat(',') {
                    return None;
                }
            }
        }
        if !indexed && !values.is_empty() && matches!(values.first(), Some(Nbt::Int(_))) {
            let ints = values
                .into_iter()
                .filter_map(|value| value.as_int())
                .collect();
            Some(Nbt::Ints(ints))
        } else {
            Some(Nbt::List(values))
        }
    }

    fn tag(&mut self, depth: usize) -> Option<Nbt> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.remaining = self.remaining.checked_sub(1)?;
        if self.eat('{') {
            return self.compound(depth);
        }
        if self.eat('[') {
            return self.list(depth);
        }
        if self.eat('"') {
            return self.quoted().map(Nbt::String);
        }
        let token = self.bare(false)?;
        let (number, suffix) = token.split_at(token.len() - token.chars().next_back()?.len_utf8());
        let typed = match suffix.as_bytes() {
            [b'b' | b'B'] => number.parse().ok().map(Nbt::Byte),
            [b's' | b'S'] => number.parse().ok().map(Nbt::Short),
            [b'l' | b'L'] => number.parse().ok().map(Nbt::Long),
            [b'f' | b'F'] => number.parse().ok().map(Nbt::Float),
            [b'd' | b'D'] => number.parse().ok().map(Nbt::Double),
            _ => None,
        };
        typed
            .or_else(|| token.parse().ok().map(Nbt::Int))
            .or_else(|| {
                token
                    .parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .map(Nbt::Double)
            })
            .or_else(|| match token {
                "true" => Some(Nbt::Byte(1)),
                "false" => Some(Nbt::Byte(0)),
                _ => Some(Nbt::String(token.to_owned())),
            })
    }
}
