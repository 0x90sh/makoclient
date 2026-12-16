use std::sync::Arc;

use mako_render::{badge::BADGE_ADVANCE, rgb};

use crate::chat::{Hover, Span, Styled};

const HEADER_LIMIT: usize = 96;

pub fn is_badge(piece: &Styled) -> bool {
    matches!(piece.hover.as_deref(), Some(Hover::Badge))
}

fn spacer(space: f32) -> Styled {
    let count = if space > 0.0 {
        (BADGE_ADVANCE / space).ceil() as usize
    } else {
        3
    };
    Styled {
        span: Span {
            text: " ".repeat(count.clamp(1, 8)),
            color: rgb(0xffffff),
            format: Default::default(),
        },
        click: None,
        hover: Some(Arc::new(Hover::Badge)),
    }
}

fn plain_prefix(token: &str) -> bool {
    let framed = (token.starts_with('[') && token.ends_with(']'))
        || (token.starts_with('(') && token.ends_with(')'));
    let symbols = !token.is_empty() && token.chars().all(|c| !c.is_alphanumeric());
    framed || symbols
}

fn sender_start<'a>(text: &str, mut names: impl Iterator<Item = &'a str>) -> Option<usize> {
    let end = text
        .char_indices()
        .take(HEADER_LIMIT)
        .find(|&(_, c)| c == '>' || c == ':')?
        .0;
    let angled = text.as_bytes()[end] == b'>';
    let inner_start = if angled {
        if !text.starts_with('<') {
            return None;
        }
        1
    } else {
        if text.starts_with('<') {
            return None;
        }
        0
    };
    let inner = &text[inner_start..end];
    let mut tokens = inner.split(' ');
    let last = tokens.next_back()?;
    if last.is_empty() || !tokens.all(plain_prefix) {
        return None;
    }
    names.any(|name| name == last).then(|| end - last.len())
}

pub fn insert<'a>(
    pieces: &mut Vec<Styled>,
    names: impl Iterator<Item = &'a str>,
    space: f32,
) -> bool {
    let text: String = pieces.iter().map(|p| p.span.text.as_str()).collect();
    let Some(offset) = sender_start(&text, names) else {
        return false;
    };
    let mut seen = 0;
    for index in 0..pieces.len() {
        let length = pieces[index].span.text.len();
        if offset == seen {
            pieces.insert(index, spacer(space));
            return true;
        }
        if offset < seen + length {
            let mut tail = pieces[index].clone();
            tail.span.text = pieces[index].span.text.split_off(offset - seen);
            pieces.insert(index + 1, tail);
            pieces.insert(index + 1, spacer(space));
            return true;
        }
        seen += length;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(text: &str) -> Styled {
        Styled {
            span: Span {
                text: text.into(),
                color: rgb(0xaaaaaa),
                format: Default::default(),
            },
            click: None,
            hover: None,
        }
    }

    fn shown(pieces: &[Styled]) -> Vec<String> {
        pieces
            .iter()
            .map(|p| {
                if is_badge(p) {
                    "#".to_string()
                } else {
                    p.span.text.clone()
                }
            })
            .collect()
    }

    fn run(message: &[&str], names: &[&str]) -> Option<Vec<String>> {
        let mut pieces: Vec<Styled> = message.iter().map(|text| piece(text)).collect();
        insert(&mut pieces, names.iter().copied(), 4.0).then(|| shown(&pieces))
    }

    #[test]
    fn vanilla_chat_gets_the_badge_before_the_name() {
        assert_eq!(
            run(&["<Harbor> hello"], &["Harbor"]),
            Some(vec!["<".into(), "#".into(), "Harbor> hello".into()])
        );
    }

    #[test]
    fn rank_tags_stay_before_the_badge() {
        assert_eq!(
            run(&["[MVP+] Harbor: hi"], &["Harbor"]),
            Some(vec!["[MVP+] ".into(), "#".into(), "Harbor: hi".into()])
        );
        assert_eq!(
            run(&["<[Team] (Lead) Harbor> hi"], &["Harbor"]).map(|v| v.len()),
            Some(3)
        );
    }

    #[test]
    fn a_symbol_rank_tag_before_the_own_name_matches() {
        assert_eq!(
            run(&["[*] vypnito: a"], &["vypnito"]),
            Some(vec!["[*] ".into(), "#".into(), "vypnito: a".into()])
        );
        assert_eq!(
            run(&["[", "*", "] vypnito: a"], &["vypnito"]).map(|v| v.len()),
            Some(5)
        );
    }

    #[test]
    fn the_badge_goes_between_pieces_without_splitting() {
        assert_eq!(
            run(&["[VIP] ", "Harbor", ": hi"], &["Harbor"]),
            Some(vec![
                "[VIP] ".into(),
                "#".into(),
                "Harbor".into(),
                ": hi".into()
            ])
        );
    }

    #[test]
    fn only_known_mako_names_match() {
        assert_eq!(run(&["<Steve> hello"], &["Harbor"]), None);
        assert_eq!(run(&["<Steve> hello"], &[]), None);
        assert_eq!(run(&["<harbor> hello"], &["Harbor"]), None);
        assert_eq!(run(&["<HarborX> hello"], &["Harbor"]), None);
    }

    #[test]
    fn names_in_the_message_body_never_match() {
        assert_eq!(run(&["<Steve> Harbor: look"], &["Harbor"]), None);
        assert_eq!(run(&["<Steve> hi <Harbor> hi"], &["Harbor"]), None);
        assert_eq!(run(&["Harbor joined the game"], &["Harbor"]), None);
        assert_eq!(run(&["Steve told Harbor: hi"], &["Harbor"]), None);
        assert_eq!(run(&["Steve whispers to Harbor: hi"], &["Harbor"]), None);
        assert_eq!(run(&["hello <Harbor> there"], &["Harbor"]), None);
    }

    #[test]
    fn odd_headers_are_rejected() {
        assert_eq!(run(&["<Harbor hello"], &["Harbor"]), None);
        assert_eq!(run(&["<a:Harbor> hello"], &["Harbor"]), None);
        assert_eq!(run(&["<> hello"], &["Harbor"]), None);
        assert_eq!(run(&["<Harbor > hello"], &["Harbor"]), None);
        assert_eq!(run(&[""], &["Harbor"]), None);
        assert_eq!(run(&["Harbor"], &["Harbor"]), None);
    }

    #[test]
    fn the_badge_gap_is_at_least_as_wide_as_the_badge() {
        let gap = spacer(4.0);
        assert!(gap.span.text.len() as f32 * 4.0 >= BADGE_ADVANCE);
        let wide = spacer(0.0);
        assert!(!wide.span.text.is_empty());
    }
}
