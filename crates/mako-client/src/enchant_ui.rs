use mako_render::Color;

use crate::chat::Translations;
use crate::font::Format;
use crate::tooltip::Line;
pub use mako_client_survival::JavaRandom;

const MIN_WORDS: i32 = 3;
const MAX_LINES: usize = 2;
const WHITE: Color = [1.0, 1.0, 1.0, 1.0];
const GRAY: Color = [170.0 / 255.0, 170.0 / 255.0, 170.0 / 255.0, 1.0];
const RED: Color = [1.0, 85.0 / 255.0, 85.0 / 255.0, 1.0];

const WORDS: &[&str] = &[
    "the",
    "elder",
    "scrolls",
    "klaatu",
    "berata",
    "niktu",
    "xyzzy",
    "bless",
    "curse",
    "light",
    "darkness",
    "fire",
    "air",
    "earth",
    "water",
    "hot",
    "dry",
    "cold",
    "wet",
    "ignite",
    "snuff",
    "embiggen",
    "twist",
    "shorten",
    "stretch",
    "fiddle",
    "destroy",
    "imbue",
    "galvanize",
    "enchant",
    "free",
    "limited",
    "range",
    "of",
    "towards",
    "inside",
    "sphere",
    "cube",
    "self",
    "other",
    "ball",
    "mental",
    "physical",
    "grow",
    "shrink",
    "demon",
    "elemental",
    "spirit",
    "animal",
    "creature",
    "beast",
    "humanoid",
    "undead",
    "fresh",
    "stale",
    "phnglui",
    "mglwnafh",
    "cthulhu",
    "rlyeh",
    "wgahnagl",
    "fhtagn",
];

fn wrap(text: &str, width: f32, advance: &dyn Fn(&str) -> f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split(' ') {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };
        if !current.is_empty() && advance(&candidate) > width {
            lines.push(std::mem::take(&mut current));
            current = word.to_string();
        } else {
            current = candidate;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

pub struct NameParts {
    random: JavaRandom,
}

impl NameParts {
    pub fn new(seed: i64) -> Self {
        Self {
            random: JavaRandom::new(seed),
        }
    }

    pub fn next_name(&mut self, width: f32, advance: &dyn Fn(&str) -> f32) -> Vec<String> {
        let count = self.random.next_int(2) + MIN_WORDS;
        let mut text = String::new();
        for i in 0..count {
            if i > 0 {
                text.push(' ');
            }
            let index = self.random.next_int(WORDS.len() as i32) as usize;
            text.push_str(WORDS[index]);
        }
        let mut lines = wrap(&text, width, advance);
        lines.truncate(MAX_LINES);
        lines
    }
}

fn format_count(lang: &Translations, key: &str, fallback: &str, count: i32) -> String {
    lang.get(key)
        .unwrap_or(fallback)
        .replace("%1$d", &count.to_string())
        .replace("%d", &count.to_string())
}

pub struct Hint<'a> {
    pub row: usize,
    pub cost: i32,
    pub clue: Option<String>,
    pub creative: bool,
    pub player_level: i32,
    pub lapis: i32,
    pub lang: &'a Translations,
}

pub fn hint_lines(hint: &Hint) -> Vec<Line> {
    let clue_format = hint
        .lang
        .get("container.enchant.clue")
        .unwrap_or("%s . . . ?");
    let clue = clue_format.replace("%s", hint.clue.as_deref().unwrap_or(""));
    let mut lines = vec![Line::coded(
        &format!("\u{a7}f\u{a7}o{clue}"),
        (WHITE, Format::default()),
    )];
    if hint.creative {
        return lines;
    }
    if hint.clue.is_some() {
        lines.push(Line::plain(String::new(), WHITE));
    }
    let needed = hint.row as i32 + 1;
    if hint.player_level < hint.cost {
        lines.push(Line::plain(
            format_count(
                hint.lang,
                "container.enchant.level.requirement",
                "Level Requirement: %d",
                hint.cost,
            ),
            RED,
        ));
        return lines;
    }
    let lapis = if needed == 1 {
        hint.lang
            .get("container.enchant.lapis.one")
            .unwrap_or("1 Lapis Lazuli")
            .to_string()
    } else {
        format_count(
            hint.lang,
            "container.enchant.lapis.many",
            "%d Lapis Lazuli",
            needed,
        )
    };
    lines.push(Line::plain(
        lapis,
        if hint.lapis >= needed { GRAY } else { RED },
    ));
    let levels = if needed == 1 {
        hint.lang
            .get("container.enchant.level.one")
            .unwrap_or("1 Enchantment Level")
            .to_string()
    } else {
        format_count(
            hint.lang,
            "container.enchant.level.many",
            "%d Enchantment Levels",
            needed,
        )
    };
    lines.push(Line::plain(levels, GRAY));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn width(text: &str) -> f32 {
        text.chars().count() as f32 * 6.0
    }

    #[test]
    fn java_random_matches_the_reference_sequence() {
        let mut random = JavaRandom::new(42);
        assert_eq!(random.next_int(10), 0);
        assert_eq!(random.next_int(10), 3);
        assert_eq!(random.next_int(10), 8);
        let mut random = JavaRandom::new(0);
        assert_eq!(random.next_int(1 << 4), 11);
    }

    #[test]
    fn names_are_stable_for_a_seed_and_use_three_or_four_words() {
        let mut a = NameParts::new(1234);
        let mut b = NameParts::new(1234);
        for _ in 0..3 {
            assert_eq!(a.next_name(500.0, &width), b.next_name(500.0, &width));
        }
        let mut parts = NameParts::new(99);
        for _ in 0..20 {
            let lines = parts.next_name(1000.0, &width);
            assert_eq!(lines.len(), 1);
            let words = lines[0].split(' ').count();
            assert!((3..=4).contains(&words));
        }
    }

    #[test]
    fn names_wrap_to_two_lines_at_most() {
        let mut parts = NameParts::new(7);
        for _ in 0..20 {
            let lines = parts.next_name(40.0, &width);
            assert!(lines.len() <= 2 && !lines.is_empty());
        }
    }

    fn lang() -> Translations {
        Translations::parse(
            "container.enchant.clue=%s . . . ?\ncontainer.enchant.lapis.one=1 Lapis Lazuli\ncontainer.enchant.lapis.many=%d Lapis Lazuli\ncontainer.enchant.level.one=1 Enchantment Level\ncontainer.enchant.level.many=%d Enchantment Levels\ncontainer.enchant.level.requirement=Level Requirement: %d\n",
        )
    }

    #[test]
    fn hint_in_survival_shows_lapis_and_levels() {
        let lang = lang();
        let lines = hint_lines(&Hint {
            row: 1,
            cost: 15,
            clue: Some("Sharpness II".into()),
            creative: false,
            player_level: 30,
            lapis: 1,
            lang: &lang,
        });
        let text: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(
            text,
            vec![
                "Sharpness II . . . ?",
                "",
                "2 Lapis Lazuli",
                "2 Enchantment Levels"
            ]
        );
        assert_eq!(lines[2].color, RED);
        assert_eq!(lines[3].color, GRAY);
    }

    #[test]
    fn hint_without_the_level_shows_the_requirement_only() {
        let lang = lang();
        let lines = hint_lines(&Hint {
            row: 2,
            cost: 30,
            clue: None,
            creative: false,
            player_level: 12,
            lapis: 3,
            lang: &lang,
        });
        let text: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(text, vec![" . . . ?", "Level Requirement: 30"]);
        assert_eq!(lines[1].color, RED);
    }

    #[test]
    fn hint_in_creative_is_the_clue_only() {
        let lang = lang();
        let lines = hint_lines(&Hint {
            row: 0,
            cost: 8,
            clue: Some("Power I".into()),
            creative: true,
            player_level: 0,
            lapis: 0,
            lang: &lang,
        });
        assert_eq!(lines.len(), 1);
    }

    #[test]
    fn single_lapis_uses_the_singular_text() {
        let lang = lang();
        let lines = hint_lines(&Hint {
            row: 0,
            cost: 8,
            clue: Some("Power I".into()),
            creative: false,
            player_level: 8,
            lapis: 1,
            lang: &lang,
        });
        assert_eq!(lines[2].text, "1 Lapis Lazuli");
        assert_eq!(lines[3].text, "1 Enchantment Level");
        assert_eq!(lines[2].color, GRAY);
    }
}
