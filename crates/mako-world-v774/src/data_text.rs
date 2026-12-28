//! Data written as text, the way commands take it (Minecraft Wiki, "NBT format"). The hash of a
//! block predicate's `nbt` is made of this text, so it has to be the real client's letter for letter:
//! `h6_predicate_texts` and `h7_predicate_kinds` in `mako-difftest`.

use std::fmt::{Display, LowerExp};

use mako_protocol::v774::nbt::Nbt;

use crate::component_form::unwrapped;

const MAX_DEPTH: usize = 64;

/// `None` for what no text is known for.
pub fn data_text(value: &Nbt) -> Option<String> {
    let mut out = String::new();
    write(value, &mut out, 0)?;
    Some(out)
}

fn write(value: &Nbt, out: &mut String, depth: usize) -> Option<()> {
    if depth > MAX_DEPTH {
        return None;
    }
    match value {
        Nbt::Byte(v) => out.push_str(&format!("{v}b")),
        Nbt::Short(v) => out.push_str(&format!("{v}s")),
        Nbt::Int(v) => out.push_str(&v.to_string()),
        Nbt::Long(v) => out.push_str(&format!("{v}L")),
        Nbt::Float(v) => out.push_str(&(decimal(*v, v.is_finite())? + "f")),
        Nbt::Double(v) => out.push_str(&(decimal(*v, v.is_finite())? + "d")),
        Nbt::String(v) => quoted(v, out)?,
        Nbt::ByteArray(all) => array("B", "B", all.iter().map(|&v| v as i8), out),
        Nbt::IntArray(all) => array("I", "", all.iter(), out),
        Nbt::LongArray(all) => array("L", "L", all.iter(), out),
        Nbt::List(items) => {
            out.push('[');
            for (at, item) in items.iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                write(unwrapped(item), out, depth + 1)?;
            }
            out.push(']');
        }
        Nbt::Compound(entries) => {
            let mut entries: Vec<_> = entries.iter().collect();
            entries.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
            out.push('{');
            for (at, (key, value)) in entries.into_iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                if is_plain(key) {
                    out.push_str(key);
                } else {
                    quoted(key, out)?;
                }
                out.push(':');
                write(value, out, depth + 1)?;
            }
            out.push('}');
        }
    }
    Some(())
}

/// Whether a name stands without quotes. A point may stand at its start, unlike the Wiki says.
fn is_plain(name: &str) -> bool {
    !name.is_empty()
        && !matches!(name, "true" | "false")
        && !name.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+'))
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+'))
}

/// In the quote that does not come first in the text.
fn quoted(text: &str, out: &mut String) -> Option<()> {
    let quote = match text.find(['"', '\'']) {
        Some(at) if text[at..].starts_with('"') => '\'',
        _ => '"',
    };
    out.push(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            _ if c == quote => out.extend(['\\', c]),
            // How the game writes the letters of such a code is not recorded.
            _ if c < ' ' && u32::from(c) % 16 > 9 => return None,
            _ if c < ' ' => out.push_str(&format!("\\x{:02x}", u32::from(c))),
            _ => out.push(c),
        }
    }
    out.push(quote);
    Some(())
}

fn array(kind: &str, suffix: &str, all: impl Iterator<Item = impl Display>, out: &mut String) {
    let all: Vec<String> = all.map(|v| format!("{v}{suffix}")).collect();
    out.push_str(&format!("[{kind};{}]", all.join(",")));
}

/// The shortest digits that give the number back, with an exponent below 0.001 and from ten million
/// on, as Java's documentation of `Double.toString` describes it.
fn decimal(value: impl Display + LowerExp, finite: bool) -> Option<String> {
    let with_point = |digits: &str| {
        let point = if digits.contains('.') { "" } else { ".0" };
        format!("{digits}{point}")
    };
    let scientific = format!("{value:e}");
    let (digits, exponent) = scientific.split_once('e').filter(|_| finite)?;
    Some(match exponent.parse::<i32>().ok()? {
        -3..7 => with_point(&value.to_string()),
        exponent => format!("{}E{exponent}", with_point(digits)),
    })
}
