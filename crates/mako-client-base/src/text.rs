use std::fmt::{self, Write};
use std::ops::Range;

use mako_render::{Color, LabelLine, Ui};

use crate::chat::{Span, Styled};
use crate::font::{BitmapFont, Format};

const MAX_WRAPPED_CHARS: usize = 8192;

/// Text formatted on the stack, for numbers the HUD writes every frame. A piece that does not
/// fit is left out, so size it for the longest value.
#[derive(Debug, Clone, Copy)]
pub struct StackText<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> StackText<N> {
    pub fn of(args: fmt::Arguments<'_>) -> Self {
        let mut text = Self {
            bytes: [0; N],
            len: 0,
        };
        let _ = text.write_fmt(args);
        text
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

impl<const N: usize> Write for StackText<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let end = self.len + s.len();
        let room = self.bytes.get_mut(self.len..end).ok_or(fmt::Error)?;
        room.copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}

pub fn with_alpha(color: Color, alpha: f32) -> Color {
    [color[0], color[1], color[2], color[3] * alpha]
}

pub fn spans_width(font: &BitmapFont, spans: &[Span]) -> f32 {
    spans
        .iter()
        .map(|s| font.width_styled(&s.text, s.format.bold))
        .sum()
}

pub fn draw_spans(
    font: &BitmapFont,
    ui: &mut Ui,
    (x, y): (f32, f32),
    spans: &[Span],
    alpha: f32,
    shadow: bool,
) -> f32 {
    draw_spans_scaled(font, ui, (x, y), spans, alpha, 1.0, shadow)
}

pub fn draw_spans_scaled(
    font: &BitmapFont,
    ui: &mut Ui,
    (x, y): (f32, f32),
    spans: &[Span],
    alpha: f32,
    scale: f32,
    shadow: bool,
) -> f32 {
    let mut pen = x;
    for span in spans {
        pen += font.draw_styled(
            ui,
            (pen, y),
            &span.text,
            with_alpha(span.color, alpha),
            scale,
            shadow,
            span.format,
        );
    }
    pen - x
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct LabelLayout {
    pub width: f32,
    pub glyphs: Vec<(u8, f32, Color, bool)>,
    pub lines: Vec<LabelLine>,
    pub obfuscated: bool,
}

impl LabelLayout {
    pub fn from_spans(font: &BitmapFont, spans: &[Span]) -> Self {
        let mut layout = Self::default();
        layout.fill_from_spans(font, spans);
        layout
    }

    pub fn fill_from_spans(&mut self, font: &BitmapFont, spans: &[Span]) {
        self.glyphs.clear();
        self.lines.clear();
        self.obfuscated = false;
        let mut offset = 0.0f32;
        for span in spans {
            if span.format.obfuscated {
                self.obfuscated = true;
            }
            let start = offset;
            let mut pen = 0.0f32;
            for c in span.text.chars() {
                let x = pen;
                let (code, advance, echo) = font.label_char(c, span.format);
                pen += advance;
                self.glyphs
                    .push((code, start + x, span.color, span.format.italic));
                if let Some(dx) = echo {
                    self.glyphs
                        .push((code, start + x + dx, span.color, span.format.italic));
                }
            }
            offset += pen;
            if span.format.strike {
                self.lines.push(LabelLine {
                    from: start,
                    to: offset,
                    y: 3.0,
                    color: span.color,
                });
            }
            if span.format.underline {
                self.lines.push(LabelLine {
                    from: start - 1.0,
                    to: offset,
                    y: 8.0,
                    color: span.color,
                });
            }
        }
        self.width = offset;
    }
}

pub fn colored_glyphs<'a>(
    font: &'a BitmapFont,
    spans: &'a [Span],
) -> impl Iterator<Item = (u8, f32, Color, bool)> + Clone + 'a {
    spans
        .iter()
        .scan(0.0f32, move |offset, span| {
            let start = *offset;
            *offset += font.width_styled(&span.text, span.format.bold);
            Some((start, span))
        })
        .flat_map(move |(start, span)| {
            font.glyph_positions_styled(&span.text, span.format)
                .map(move |(code, x)| (code, start + x, span.color, span.format.italic))
        })
}

pub fn span_lines<'a>(
    font: &'a BitmapFont,
    spans: &'a [Span],
) -> impl Iterator<Item = LabelLine> + Clone + 'a {
    span_lines_struck(font, spans, (0.0, 3.0))
}

/// [`span_lines`] with the place of the line through a span: how far right of its start, and the row.
pub fn span_lines_struck<'a>(
    font: &'a BitmapFont,
    spans: &'a [Span],
    (strike_x, strike_y): (f32, f32),
) -> impl Iterator<Item = LabelLine> + Clone + 'a {
    spans
        .iter()
        .scan(0.0f32, move |offset, span| {
            let start = *offset;
            *offset += font.width_styled(&span.text, span.format.bold);
            Some((start, *offset, span))
        })
        .flat_map(move |(start, end, span)| {
            let strike = span.format.strike.then_some(LabelLine {
                from: start + strike_x,
                to: end,
                y: strike_y,
                color: span.color,
            });
            let underline = span.format.underline.then_some(LabelLine {
                from: start - 1.0,
                to: end,
                y: 8.0,
                color: span.color,
            });
            strike.into_iter().chain(underline)
        })
}

fn wrap_ranges(
    font: &BitmapFont,
    chars: &[char],
    bold: &[bool],
    max: f32,
    indent: f32,
) -> Vec<Range<usize>> {
    let mut lines = Vec::new();
    let (mut start, mut i, mut width) = (0, 0, 0.0f32);
    let mut last_space = None;
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            lines.push(start..i);
            start = i + 1;
            i = start;
            width = indent;
            last_space = None;
            continue;
        }
        let advance = font.char_advance_styled(c, bold[i]);
        if width + advance > max && i > start {
            match last_space.take().filter(|_| c != ' ') {
                Some(space) => {
                    lines.push(start..space);
                    start = space + 1;
                }
                None => {
                    lines.push(start..i);
                    start = if c == ' ' { i + 1 } else { i };
                }
            }
            i = start;
            width = indent;
            continue;
        }
        if c == ' ' {
            last_space = Some(i);
        }
        width += advance;
        i += 1;
    }
    if start < chars.len() || lines.is_empty() {
        lines.push(start..chars.len());
    }
    lines
}

pub fn wrap_styled(
    font: &BitmapFont,
    pieces: &[Styled],
    max: f32,
    indent: f32,
) -> Vec<Vec<Styled>> {
    let mut chars = Vec::new();
    let mut owner = Vec::new();
    'fill: for (index, piece) in pieces.iter().enumerate() {
        for c in piece.span.text.chars() {
            if chars.len() >= MAX_WRAPPED_CHARS {
                break 'fill;
            }
            chars.push(c);
            owner.push(index);
        }
    }
    let bold: Vec<bool> = owner
        .iter()
        .map(|&index| pieces[index].span.format.bold)
        .collect();
    wrap_ranges(font, &chars, &bold, max, indent)
        .into_iter()
        .enumerate()
        .map(|(number, range)| {
            let mut line: Vec<Styled> = Vec::new();
            if number > 0 && indent > 0.0 {
                line.push(Styled {
                    span: Span {
                        text: " ".into(),
                        color: mako_render::rgb(0xffffff),
                        format: Format::default(),
                    },
                    click: None,
                    hover: None,
                });
            }
            for k in range {
                let piece = &pieces[owner[k]];
                match line.last_mut() {
                    Some(last)
                        if last.span.color == piece.span.color
                            && last.span.format == piece.span.format
                            && last.click == piece.click
                            && last.hover == piece.hover =>
                    {
                        last.span.text.push(chars[k]);
                    }
                    _ => line.push(Styled {
                        span: Span {
                            text: chars[k].to_string(),
                            color: piece.span.color,
                            format: piece.span.format,
                        },
                        click: piece.click.clone(),
                        hover: piece.hover.clone(),
                    }),
                }
            }
            line
        })
        .collect()
}

pub fn wrap_spans(font: &BitmapFont, spans: &[Span], max: f32) -> Vec<Vec<Span>> {
    let pieces: Vec<Styled> = spans
        .iter()
        .map(|span| Styled {
            span: span.clone(),
            click: None,
            hover: None,
        })
        .collect();
    wrap_styled(font, &pieces, max, 0.0)
        .into_iter()
        .map(|line| line.into_iter().map(|piece| piece.span).collect())
        .collect()
}

#[cfg(test)]
mod tests {
    use mako_render::rgb;

    use super::*;
    use crate::chat::Click;
    use std::sync::Arc;

    fn font() -> BitmapFont {
        BitmapFont::from_atlas(&[])
    }

    fn span(text: &str, hex: u32) -> Span {
        Span {
            text: text.into(),
            color: rgb(hex),
            format: Format::default(),
        }
    }

    fn texts(lines: &[Vec<Span>]) -> Vec<String> {
        lines.iter().map(|l| crate::chat::plain(l)).collect()
    }

    #[test]
    fn stack_text_formats_and_leaves_out_what_does_not_fit() {
        assert_eq!(
            StackText::<8>::of(format_args!("{:.2}", 5.6)).as_str(),
            "5.60"
        );
        // Not a literal: the compiler would join it with the text in front.
        let tail = String::from("cd");
        assert_eq!(StackText::<3>::of(format_args!("ab{tail}")).as_str(), "ab");
    }

    #[test]
    fn strike_and_underline_spans_give_label_lines() {
        let font = font();
        let mut struck = span("ab", 0xff5555);
        struck.format.strike = true;
        let mut both = span("cd", 0x55ff55);
        both.format.underline = true;
        both.format.strike = true;
        let spans = [span("x", 0xffffff), struck, both];
        let lines: Vec<LabelLine> = span_lines(&font, &spans).collect();
        let x = font.width("x");
        let ab = x + font.width("ab");
        let end = spans_width(&font, &spans);
        assert_eq!(
            lines,
            [
                LabelLine {
                    from: x,
                    to: ab,
                    y: 3.0,
                    color: rgb(0xff5555),
                },
                LabelLine {
                    from: ab,
                    to: end,
                    y: 3.0,
                    color: rgb(0x55ff55),
                },
                LabelLine {
                    from: ab - 1.0,
                    to: end,
                    y: 8.0,
                    color: rgb(0x55ff55),
                },
            ]
        );
        assert_eq!(span_lines(&font, &spans[..1]).count(), 0);
    }

    #[test]
    fn wraps_at_the_last_space_and_consumes_it() {
        let lines = wrap_spans(&font(), &[span("aa bb cc", 0xffffff)], 26.0);
        assert_eq!(texts(&lines), ["aa bb", "cc"]);
        let lines = wrap_spans(&font(), &[span("aaaa bbbb", 0xffffff)], 25.0);
        assert_eq!(texts(&lines), ["aaaa", "bbbb"]);
    }

    #[test]
    fn long_words_break_hard_and_newlines_split() {
        let lines = wrap_spans(&font(), &[span("abcdefghij", 0xffffff)], 20.0);
        assert_eq!(texts(&lines), ["abcd", "efgh", "ij"]);
        let lines = wrap_spans(&font(), &[span("a\nb\n\nc", 0xffffff)], 100.0);
        assert_eq!(texts(&lines), ["a", "b", "", "c"]);
        assert_eq!(texts(&wrap_spans(&font(), &[], 10.0)), [""]);
    }

    #[test]
    fn colors_survive_wrapping() {
        let lines = wrap_spans(
            &font(),
            &[span("red ", 0xff5555), span("green", 0x55ff55)],
            100.0,
        );
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].len(), 2);
        assert_eq!(lines[0][1].color, rgb(0x55ff55));
    }

    #[test]
    fn events_survive_wrapping_and_hostile_length_is_capped() {
        let click = Some(Arc::new(Click::RunCommand("/x".into())));
        let pieces = vec![Styled {
            span: span(&"w ".repeat(20_000), 0xffffff),
            click: click.clone(),
            hover: None,
        }];
        let lines = wrap_styled(&font(), &pieces, 320.0, 0.0);
        assert!(lines.iter().all(|l| l.iter().all(|p| p.click == click)));
        let chars: usize = lines
            .iter()
            .map(|l| l.iter().map(|p| p.span.text.chars().count()).sum::<usize>())
            .sum();
        assert!(chars <= MAX_WRAPPED_CHARS);
    }

    #[test]
    fn label_layout_matches_multi_pass_helpers() {
        let font = font();
        let mut bold_italic = span("Hi ", 0x55ff55);
        bold_italic.format.bold = true;
        bold_italic.format.italic = true;
        bold_italic.format.strike = true;
        let mut under = span("World!", 0xffaa00);
        under.format.underline = true;
        let cases: [&[Span]; 3] = [
            &[],
            &[span("Plain", 0xffffff)],
            &[bold_italic, span("mid", 0xaaaaaa), under],
        ];
        for spans in cases {
            let layout = LabelLayout::from_spans(&font, spans);
            assert_eq!(layout.width, spans_width(&font, spans));
            assert_eq!(
                layout.glyphs,
                colored_glyphs(&font, spans).collect::<Vec<_>>()
            );
            assert_eq!(layout.lines, span_lines(&font, spans).collect::<Vec<_>>());
            assert!(!layout.obfuscated);
        }
        let mut obf = span("secret", 0xffffff);
        obf.format.obfuscated = true;
        assert!(LabelLayout::from_spans(&font, &[obf]).obfuscated);
    }
}
