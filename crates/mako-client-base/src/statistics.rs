use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use mako_assets::{GUI_ACHIEVEMENT_MAP, GuiSheet};
use mako_render::{Ui, rgb};
use mako_world::ItemStack;

use crate::chat::Translations;
use crate::font::BitmapFont;
use crate::items::ItemIcons;
use crate::stats_data::{ACHIEVEMENTS, CRAFTABLE_IDS, DAMAGEABLE_IDS, GENERAL, ITEM_IDS};
use crate::widgets::{self, BUTTON_H, List, Rect};

const TOAST_TIME: Duration = Duration::from_secs(3);
const WHITE: u32 = 0xffffff;
const MAX_MOBS: usize = 128;
const LOADING: &str = "Downloading statistics...";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    General,
    Blocks,
    Items,
    Mobs,
}

impl Tab {
    const ALL: [Self; 4] = [Self::General, Self::Blocks, Self::Items, Self::Mobs];

    fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Blocks => "Blocks",
            Self::Items => "Items",
            Self::Mobs => "Mobs",
        }
    }

    fn columns(self) -> &'static [&'static str] {
        match self {
            Self::Blocks => &["Crafted", "Used", "Mined"],
            Self::Items => &["Depleted", "Crafted", "Used"],
            _ => &[],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    Done,
    Tab(Tab),
    Sort(usize),
}

#[derive(Default)]
pub struct Stats {
    general: BTreeMap<&'static str, i32>,
    items: BTreeMap<u16, [Option<i32>; 4]>,
    mobs: BTreeMap<String, [i32; 2]>,
    unlocked: u64,
    seen_packet: bool,
    pending: bool,
    requested: Option<Instant>,
    tab: Tab,
    scroll: f32,
    sort: Option<(usize, bool)>,
    toasts: VecDeque<usize>,
    active_toast: Option<(usize, Instant)>,
}

impl Stats {
    pub fn open(&mut self, request: bool, now: Instant) {
        self.pending = request;
        self.requested = request.then_some(now);
        self.select(Tab::General);
    }

    pub fn apply(&mut self, entries: Vec<(String, i32)>, now: Instant) {
        let initial = !self.seen_packet;
        self.seen_packet = true;
        self.pending = false;
        self.requested = None;
        for (key, value) in entries {
            if key.starts_with("achievement.") {
                if let Some(index) = ACHIEVEMENTS.iter().position(|a| a.key == key) {
                    let unlocked = value > 0;
                    if unlocked
                        && !self.unlocked(index)
                        && !initial
                        && self.toasts.len() < ACHIEVEMENTS.len()
                    {
                        self.toasts.push_back(index);
                    }
                    let mask = 1 << index;
                    self.unlocked = (self.unlocked & !mask) | (u64::from(unlocked) << index);
                }
            } else if let Some((column, item)) = item_stat(&key) {
                self.items.entry(item).or_default()[column] = Some(value);
            } else if let Some((column, mob)) = mob_stat(&key) {
                if self.mobs.contains_key(mob) || self.mobs.len() < MAX_MOBS {
                    self.mobs.entry(mob.to_owned()).or_default()[column] = value;
                }
            } else if let Some(&known) = GENERAL.iter().find(|&&known| known == key) {
                self.general.insert(known, value);
            }
        }
        self.advance(now);
    }

    pub fn advance(&mut self, now: Instant) {
        if self
            .requested
            .is_some_and(|start| now.saturating_duration_since(start) >= Duration::from_secs(10))
        {
            self.requested = None;
            self.pending = false;
        }
        if self
            .active_toast
            .is_some_and(|(_, start)| now.saturating_duration_since(start) >= TOAST_TIME)
        {
            self.active_toast = None;
        }
        if self.active_toast.is_none() {
            self.active_toast = self.toasts.pop_front().map(|index| (index, now));
        }
    }

    pub fn unlocked(&self, index: usize) -> bool {
        self.unlocked & (1 << index) != 0
    }

    pub fn pending(&self) -> bool {
        self.pending
    }

    pub fn select(&mut self, tab: Tab) {
        self.tab = tab;
        self.scroll = 0.0;
        self.sort = None;
    }

    pub fn sort(&mut self, column: usize) {
        self.sort = match self.sort {
            Some((previous, false)) if previous == column => Some((column, true)),
            Some((previous, true)) if previous == column => None,
            _ => Some((column, false)),
        };
        self.scroll = 0.0;
    }

    pub fn scroll(&mut self, size: (f32, f32), notches: i32) {
        self.scroll = self.list(size).wheel(self.scroll, notches);
    }

    pub fn click(&self, size: (f32, f32), cursor: (f32, f32)) -> Option<Click> {
        let (done, tabs) = buttons(size);
        if done.contains(cursor) {
            return Some(Click::Done);
        }
        if self.pending {
            return None;
        }
        tabs.into_iter()
            .zip(Tab::ALL)
            .find_map(|(rect, tab)| {
                (self.tab_available(tab) && rect.contains(cursor)).then_some(Click::Tab(tab))
            })
            .or_else(|| {
                (0..self.tab.columns().len()).find_map(|index| {
                    header(size, index)
                        .contains(cursor)
                        .then_some(Click::Sort(index))
                })
            })
    }

    fn tab_available(&self, tab: Tab) -> bool {
        match tab {
            Tab::General => true,
            Tab::Mobs => self.mobs.values().any(|v| *v != [0, 0]),
            _ => self
                .items
                .iter()
                .any(|(&id, counts)| item_visible(tab, id, counts)),
        }
    }

    fn list(&self, (w, h): (f32, f32)) -> List {
        let (rows, slot, top, lead) = match self.tab {
            Tab::General => (GENERAL.len(), 10.0, 32.0, 1.0),
            Tab::Mobs => (
                self.mobs
                    .values()
                    .filter(|counts| **counts != [0, 0])
                    .count(),
                36.0,
                32.0,
                1.0,
            ),
            tab => (
                self.items
                    .iter()
                    .filter(|(id, counts)| item_visible(tab, **id, counts))
                    .count(),
                20.0,
                32.0,
                21.0,
            ),
        };
        List {
            top,
            bottom: (h - 64.0).max(top + 40.0),
            slot,
            rows,
            bar_x: (w / 2.0).floor() + 124.0,
            lead,
        }
    }

    pub fn draw(
        &self,
        ui: &mut Ui,
        font: &BitmapFont,
        lang: &Translations,
        icons: &ItemIcons,
        cursor: (f32, f32),
    ) {
        let size = ui.size();
        let cx = (size.0 / 2.0).floor();
        let (done, tabs) = buttons(size);
        if self.pending {
            widgets::dim(ui);
            font.draw_centered(ui, cx, size.1 / 2.0 - 8.0, LOADING, rgb(WHITE));
        } else {
            let list = self.list(size);
            let scroll = list.clamp(self.scroll);
            list.draw_back(ui, scroll);
            let mut hovered_item = None;
            match self.tab {
                Tab::General => {
                    for (index, &key) in GENERAL.iter().enumerate() {
                        let y = list.row_y(index, scroll);
                        if !list.holds(y + 7.0) {
                            continue;
                        }
                        let color = rgb(if index % 2 == 0 { WHITE } else { 0x909090 });
                        let label = lang
                            .get(key)
                            .or_else(|| {
                                (key == "stat.craftingTableInteraction")
                                    .then(|| lang.get("stat.workbenchInteraction"))
                                    .flatten()
                            })
                            .unwrap_or(key);
                        let value =
                            format_general(key, self.general.get(key).copied().unwrap_or_default());
                        font.draw(ui, cx - 106.0, y, label, color);
                        font.draw(ui, cx + 107.0 - font.width(&value), y, &value, color);
                    }
                }
                Tab::Mobs => {
                    for (index, (name, counts)) in self
                        .mobs
                        .iter()
                        .filter(|(_, counts)| **counts != [0, 0])
                        .enumerate()
                    {
                        let y = list.row_y(index, scroll);
                        if y + list.slot < list.top || y > list.bottom {
                            continue;
                        }
                        let label = format!("entity.{name}.name");
                        let name = lang.get(&label).unwrap_or(name);
                        font.draw(ui, cx - 116.0, y, name, rgb(WHITE));
                        let killed = if counts[0] == 0 {
                            format!("You have never killed {name}")
                        } else {
                            format!("You killed {} {name}", grouped(counts[0]))
                        };
                        let killed_by = if counts[1] == 0 {
                            format!("You have never been killed by {name}")
                        } else {
                            format!("{name} killed you {} time(s)", grouped(counts[1]))
                        };
                        let shade = |count: i32| rgb(if count == 0 { 0x606060 } else { 0x909090 });
                        font.draw(ui, cx - 106.0, y + 9.0, &killed, shade(counts[0]));
                        font.draw(ui, cx - 106.0, y + 18.0, &killed_by, shade(counts[1]));
                    }
                }
                tab => {
                    let columns = if tab == Tab::Blocks {
                        [1, 2, 3]
                    } else {
                        [0, 1, 2]
                    };
                    let mut rows: Vec<_> = self
                        .items
                        .iter()
                        .filter(|(id, counts)| item_visible(tab, **id, counts))
                        .collect();
                    if let Some((column, ascending)) = self.sort {
                        rows.sort_by_key(|&(id, counts)| {
                            let value = counts[columns[column]].unwrap_or(
                                if stat_exists(columns[column], *id) {
                                    0
                                } else {
                                    -1
                                },
                            );
                            (
                                if ascending {
                                    i64::from(value)
                                } else {
                                    -i64::from(value)
                                },
                                id,
                            )
                        });
                    }
                    for (row, (&id, counts)) in rows.into_iter().enumerate() {
                        let y = list.row_y(row, scroll);
                        let color = rgb(if row % 2 == 0 { WHITE } else { 0x909090 });
                        if y + list.slot < list.top || y > list.bottom {
                            continue;
                        }
                        let x = cx - 67.0;
                        let stack = ItemStack::new(id, 1, 0);
                        slot(ui, x, y, 0.0);
                        icons.draw(ui, x + 1.0, y + 1.0, &stack);
                        if Rect::new(x, y, 18.0, 18.0).contains(cursor) && list.holds(cursor.1) {
                            hovered_item = Some(stack);
                        }
                        for (index, column) in columns.into_iter().enumerate() {
                            let value = counts[column].map_or_else(
                                || if stat_exists(column, id) { "0" } else { "-" }.into(),
                                grouped,
                            );
                            let x = header(size, index).x + 18.0 - font.width(&value);
                            font.draw(ui, x, y + 4.0, &value, color);
                        }
                    }
                }
            }
            list.draw_front(ui, scroll);
            font.draw_centered(ui, cx, 20.0, "Statistics", rgb(WHITE));
            let mut hover = None;
            for (index, &label) in self.tab.columns().iter().enumerate() {
                let rect = header(size, index);
                let icon_u = match label {
                    "Depleted" => 72.0,
                    "Crafted" => 18.0,
                    "Used" => 36.0,
                    _ => 54.0,
                };
                // the column header frame is the lit-from-above variant, one cell below the row frame
                slot(ui, rect.x, rect.y, 18.0);
                ui.sprite(
                    rect.x,
                    rect.y,
                    18.0,
                    18.0,
                    sheet_uv(mako_assets::GUI_STATS, icon_u, 18.0, 18.0, 18.0),
                    rgb(WHITE),
                );
                if let Some((column, ascending)) = self.sort
                    && column == index
                {
                    font.draw(
                        ui,
                        rect.x - 8.0,
                        rect.y + 5.0,
                        if ascending { "^" } else { "v" },
                        rgb(WHITE),
                    );
                }
                if rect.contains(cursor) {
                    hover = Some(label);
                }
            }
            for (rect, tab) in tabs.into_iter().zip(Tab::ALL) {
                widgets::button(ui, font, rect, tab.label(), self.tab_available(tab), cursor);
            }
            if let Some(stack) = hovered_item {
                if let Some(name) = crate::tooltip::lines_with(&stack, lang, false).first() {
                    simple_tooltip(ui, font, cursor, &name.text);
                }
            } else if let Some(label) = hover {
                simple_tooltip(ui, font, cursor, label);
            }
        }
        widgets::button(ui, font, done, "Done", true, cursor);
    }

    pub fn draw_toast(
        &self,
        ui: &mut Ui,
        font: &BitmapFont,
        lang: &Translations,
        icons: &ItemIcons,
        now: Instant,
    ) {
        let Some((index, started)) = self.active_toast else {
            return;
        };
        let elapsed = now.saturating_duration_since(started).as_secs_f32();
        let slide = (elapsed / 0.6)
            .min((TOAST_TIME.as_secs_f32() - elapsed) / 0.6)
            .clamp(0.0, 1.0);
        let x = ui.size().0 - 160.0;
        let y = -32.0 * (1.0 - slide).powi(4);
        let achievement = &ACHIEVEMENTS[index];
        ui.sprite(
            x,
            y,
            160.0,
            32.0,
            sheet_uv(GUI_ACHIEVEMENT_MAP, 96.0, 202.0, 160.0, 32.0),
            rgb(WHITE),
        );
        icons.draw(
            ui,
            x + 8.0,
            y + 8.0,
            &ItemStack::new(achievement.icon, 1, achievement.damage),
        );
        font.draw_flat(
            ui,
            x + 30.0,
            y + 7.0,
            lang.get("achievement.get").unwrap_or("Achievement get!"),
            rgb(0xffff00),
        );
        font.draw_flat(
            ui,
            x + 30.0,
            y + 18.0,
            lang.get(achievement.key).unwrap_or(achievement.key),
            rgb(WHITE),
        );
    }
}

pub fn sheet_uv(sheet: GuiSheet, u: f32, v: f32, width: f32, height: f32) -> [f32; 4] {
    [sheet.x as f32 + u, sheet.y as f32 + v, width, height]
}

fn slot(ui: &mut Ui, x: f32, y: f32, v: f32) {
    ui.sprite(
        x,
        y,
        18.0,
        18.0,
        sheet_uv(mako_assets::GUI_STATS, 0.0, v, 18.0, 18.0),
        rgb(WHITE),
    );
}

fn buttons((w, h): (f32, f32)) -> (Rect, [Rect; 4]) {
    let cx = (w / 2.0).floor();
    (
        Rect::new(cx + 4.0, h - 28.0, 150.0, BUTTON_H),
        std::array::from_fn(|index| {
            Rect::new(cx - 160.0 + index as f32 * 80.0, h - 52.0, 80.0, BUTTON_H)
        }),
    )
}

fn header((w, _): (f32, f32), index: usize) -> Rect {
    Rect::new(
        (w / 2.0).floor() - 11.0 + 50.0 * index as f32,
        37.0,
        18.0,
        18.0,
    )
}

fn item_stat(key: &str) -> Option<(usize, u16)> {
    let key = key.strip_prefix("stat.")?;
    let (kind, name) = key.split_once(".minecraft.")?;
    let column = ["breakItem", "craftItem", "useItem", "mineBlock"]
        .iter()
        .position(|&candidate| candidate == kind)?;
    let index = ITEM_IDS
        .binary_search_by_key(&name, |&(name, _)| name)
        .ok()?;
    Some((column, ITEM_IDS[index].1))
}

fn mob_stat(key: &str) -> Option<(usize, &str)> {
    let (kind, name) = key.strip_prefix("stat.")?.split_once('.')?;
    if name.len() > 48
        || name.is_empty()
        || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
    {
        return None;
    }
    match kind {
        "killEntity" => Some((0, name)),
        "entityKilledBy" => Some((1, name)),
        _ => None,
    }
}

/// Whether the real client has this statistic (`column`: Depleted, Crafted, Used, Mined) for an item:
/// it prints `0` for those and `-` for the rest. Every item can be used and every block mined.
fn stat_exists(column: usize, id: u16) -> bool {
    match column {
        0 => DAMAGEABLE_IDS.binary_search(&id).is_ok(),
        1 => CRAFTABLE_IDS.binary_search(&id).is_ok(),
        _ => true,
    }
}

fn item_visible(tab: Tab, id: u16, counts: &[Option<i32>; 4]) -> bool {
    match tab {
        Tab::Blocks => {
            id < 256
                && counts[1..]
                    .iter()
                    .any(|value| value.is_some_and(|value| value != 0))
        }
        Tab::Items => {
            id >= 256
                && counts[..3]
                    .iter()
                    .any(|value| value.is_some_and(|value| value != 0))
        }
        _ => false,
    }
}

fn grouped(value: i32) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut text = String::with_capacity(digits.len() + 4);
    if value < 0 {
        text.push('-');
    }
    for (index, digit) in digits.bytes().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(char::from(digit));
    }
    text
}

fn format_general(key: &str, value: i32) -> String {
    if matches!(key, "stat.playOneMinute" | "stat.timeSinceDeath") {
        let seconds = f64::from(value) / 20.0;
        for (divisor, unit) in [
            (31_536_000.0, "y"),
            (86_400.0, "d"),
            (3_600.0, "h"),
            (60.0, "m"),
        ] {
            if seconds / divisor > 0.5 {
                return format!("{:.2} {unit}", seconds / divisor);
            }
        }
        return format!(
            "{} s",
            if seconds.fract() == 0.0 {
                format!("{seconds:.1}")
            } else {
                seconds.to_string()
            }
        );
    }
    if key.ends_with("OneCm") {
        let cm = f64::from(value);
        if cm > 50_000.0 {
            return format!("{:.2} km", cm / 100_000.0);
        }
        if cm > 50.0 {
            return format!("{:.2} m", cm / 100.0);
        }
        return format!("{value} cm");
    }
    if matches!(key, "stat.damageDealt" | "stat.damageTaken") {
        return format!("{:.2}", f64::from(value) / 10.0);
    }
    grouped(value)
}

pub fn simple_tooltip(ui: &mut Ui, font: &BitmapFont, cursor: (f32, f32), text: &str) {
    let width = font.width(text);
    let x = (cursor.0 + 10.0).min(ui.size().0 - width - 5.0);
    let y = (cursor.1 - 12.0).max(4.0);
    ui.rect(x - 3.0, y - 3.0, width + 6.0, 14.0, rgb(0x100010), 0.0);
    font.draw(ui, x, y, text, rgb(WHITE));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statistics_updates_keep_untouched_values_and_toast_each_unlock_once() {
        let now = Instant::now();
        let mut stats = Stats::default();
        stats.apply(
            vec![
                ("achievement.openInventory".into(), 1),
                ("stat.jump".into(), 12),
            ],
            now,
        );
        assert!(stats.unlocked(0));
        assert!(stats.active_toast.is_none());
        stats.open(true, now);
        stats.apply(vec![("achievement.mineWood".into(), 1)], now);
        assert_eq!(stats.general.get("stat.jump"), Some(&12));
        assert_eq!(stats.active_toast, Some((1, now)));
        assert!(!stats.pending());
        stats.apply(vec![("achievement.mineWood".into(), 1)], now);
        assert!(stats.toasts.is_empty());
    }

    #[test]
    fn formats_protocol_47_stats_like_java() {
        for (name, expected) in [
            ("stat.playOneMinute", "10.29 m"),
            ("stat.walkOneCm", "123.45 m"),
            ("stat.damageDealt", "1234.50"),
            ("stat.jump", "12,345"),
        ] {
            assert_eq!(format_general(name, 12345), expected);
        }
        assert_eq!(item_stat("stat.mineBlock.minecraft.log"), Some((3, 17)));
        assert_eq!(mob_stat("stat.entityKilledBy.Zombie"), Some((1, "Zombie")));
    }

    #[test]
    fn missing_statistics_show_zero_only_where_the_stat_exists() {
        // Cobblestone (4) cannot be crafted, stone (1) can; a pickaxe (257) is damageable, planks (5) are not.
        assert!(!stat_exists(1, 4));
        assert!(stat_exists(1, 1));
        assert!(stat_exists(0, 257));
        assert!(!stat_exists(0, 5));
        assert!(stat_exists(2, 4) && stat_exists(3, 4));
        assert!(CRAFTABLE_IDS.windows(2).all(|w| w[0] < w[1]));
        assert!(DAMAGEABLE_IDS.windows(2).all(|w| w[0] < w[1]));
    }
}
