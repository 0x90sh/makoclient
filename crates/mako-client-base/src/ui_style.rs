use mako_mods::{
    ACTION_BAR, BOSS_BAR, CHAT, ModConfig, SCOREBOARD, SettingValue, TAB_LIST, TITLES,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoardStyle {
    pub hidden: bool,
    pub numbers: bool,
    pub background: f32,
    pub shadow: bool,
    pub left: bool,
    pub scale: f32,
    pub offset: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BossStyle {
    pub hidden: bool,
    pub name: bool,
    pub scale: f32,
    pub offset: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TitleStyle {
    pub titles: bool,
    pub action_bar: bool,
    pub scale: f32,
    pub opacity: f32,
    pub offset: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabStyle {
    pub heads: bool,
    pub header: bool,
    pub footer: bool,
    pub ping_numbers: bool,
    pub background: f32,
    pub scale: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChatStyle {
    pub timestamps: bool,
    pub stack: bool,
    pub smooth: bool,
    pub background: f32,
    pub keep: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiStyle {
    pub board: BoardStyle,
    pub boss: BossStyle,
    pub board_editable: bool,
    pub boss_editable: bool,
    pub titles: TitleStyle,
    pub tab: TabStyle,
    pub chat: ChatStyle,
    pub action_bar_moved: bool,
}

pub const VANILLA_CHAT_KEEP: usize = 100;

impl Default for ChatStyle {
    fn default() -> Self {
        Self {
            timestamps: false,
            stack: false,
            smooth: false,
            background: 1.0,
            keep: VANILLA_CHAT_KEEP,
        }
    }
}

impl Default for UiStyle {
    fn default() -> Self {
        Self {
            board: BoardStyle {
                hidden: false,
                numbers: true,
                background: 1.0,
                shadow: false,
                left: false,
                scale: 1.0,
                offset: 0.0,
            },
            boss: BossStyle {
                hidden: false,
                name: true,
                scale: 1.0,
                offset: 0.0,
            },
            board_editable: false,
            boss_editable: false,
            titles: TitleStyle {
                titles: true,
                action_bar: true,
                scale: 1.0,
                opacity: 1.0,
                offset: 0.0,
            },
            tab: TabStyle {
                heads: true,
                header: true,
                footer: true,
                ping_numbers: false,
                background: 1.0,
                scale: 1.0,
            },
            chat: ChatStyle::default(),
            action_bar_moved: false,
        }
    }
}

impl UiStyle {
    pub fn from_config(config: &ModConfig, active: impl Fn(&str) -> bool) -> Self {
        let number = |id: &str, key: &str, fallback: f32| match config.value(id, key) {
            Some(SettingValue::Number(value)) if value.is_finite() => value,
            _ => fallback,
        };
        let percent = |id: &str, key: &str, fallback: f32| number(id, key, fallback) / 100.0;
        let flag = |id: &str, key: &str| config.flag(id, key);
        let mut style = Self::default();
        if active(SCOREBOARD) {
            style.board_editable = true;
            style.board = BoardStyle {
                hidden: flag(SCOREBOARD, "hide"),
                numbers: !flag(SCOREBOARD, "hide_numbers"),
                background: percent(SCOREBOARD, "background", 100.0),
                shadow: flag(SCOREBOARD, "shadow"),
                left: config.choice(SCOREBOARD, "side") == 1,
                scale: percent(SCOREBOARD, "scale", 100.0),
                offset: percent(SCOREBOARD, "offset", 0.0),
            };
        }
        if active(BOSS_BAR) {
            style.boss_editable = true;
            style.boss = BossStyle {
                hidden: flag(BOSS_BAR, "hide"),
                name: flag(BOSS_BAR, "name"),
                scale: percent(BOSS_BAR, "scale", 100.0),
                offset: number(BOSS_BAR, "offset", 0.0),
            };
        }
        if active(TITLES) {
            style.titles = TitleStyle {
                titles: flag(TITLES, "titles"),
                action_bar: flag(TITLES, "action_bar"),
                scale: percent(TITLES, "scale", 100.0),
                opacity: percent(TITLES, "opacity", 100.0),
                offset: percent(TITLES, "offset", 0.0),
            };
        }
        style.action_bar_moved = active(ACTION_BAR);
        if active(TAB_LIST) {
            style.tab = TabStyle {
                heads: flag(TAB_LIST, "heads"),
                header: flag(TAB_LIST, "header"),
                footer: flag(TAB_LIST, "footer"),
                ping_numbers: flag(TAB_LIST, "ping_numbers"),
                background: percent(TAB_LIST, "background", 100.0),
                scale: percent(TAB_LIST, "scale", 100.0),
            };
        }
        if active(CHAT) {
            style.chat = ChatStyle {
                timestamps: flag(CHAT, "timestamps"),
                stack: flag(CHAT, "stack"),
                smooth: flag(CHAT, "smooth"),
                background: percent(CHAT, "background", 100.0),
                keep: number(CHAT, "history", VANILLA_CHAT_KEEP as f32) as usize,
            };
        }
        style
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mods_that_are_off_keep_the_vanilla_look() {
        let config = ModConfig::default();
        assert_eq!(UiStyle::from_config(&config, |_| false), UiStyle::default());
    }

    #[test]
    fn the_action_bar_mod_only_takes_over_the_action_bar() {
        let config = ModConfig::default();
        let style = UiStyle::from_config(&config, |id| id == ACTION_BAR);
        assert!(style.action_bar_moved);
        assert_eq!(
            UiStyle {
                action_bar_moved: false,
                ..style
            },
            UiStyle::default()
        );
    }

    #[test]
    fn mods_that_are_on_change_only_their_own_part() {
        let mut config = ModConfig::default();
        assert!(config.set_value(SCOREBOARD, "scale", SettingValue::Number(80.0)));
        let style = UiStyle::from_config(&config, |id| id == SCOREBOARD);
        let vanilla = UiStyle::default();
        assert_eq!(style.board.scale, 0.8);
        assert!(!style.board.numbers);
        assert_eq!(
            (style.boss, style.titles, style.tab, style.chat),
            (vanilla.boss, vanilla.titles, vanilla.tab, vanilla.chat)
        );
    }
}
