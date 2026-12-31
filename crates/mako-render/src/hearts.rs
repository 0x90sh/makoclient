use mako_assets::GUI_ICONS;

pub const SIZE: f32 = 9.0;
pub const ADVANCE: f32 = 8.0;
pub const ROW_HEIGHT: f32 = 10.0;
pub const PER_ROW: u32 = 10;
pub const EMPTY_ICON: u8 = 16;
const MAX_HEARTS: u32 = 40;

const ICONS: [u8; 9] = [EMPTY_ICON, 52, 61, 88, 97, 124, 133, 160, 169];

/// Where each heart picture lies in the interface part of the entity sheet: the container, then
/// full and half of the normal, poisoned, withered and absorbing hearts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeartIcons(pub [[u32; 2]; 9]);

impl Default for HeartIcons {
    /// The places in the `gui/icons.png` of 1.8.9.
    fn default() -> Self {
        Self(ICONS.map(|u| [GUI_ICONS.x + u32::from(u), GUI_ICONS.y]))
    }
}

impl HeartIcons {
    pub(crate) fn place(self, icon: u8) -> [u32; 2] {
        self.0[ICONS.iter().position(|&u| u == icon).unwrap_or(0)]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeartColor {
    #[default]
    Normal,
    Poison,
    Wither,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeartSlot {
    pub row: u32,
    pub column: u32,
    pub fill: Option<u8>,
    pub tintable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeartBar {
    health: u32,
    absorption: u32,
    normal_slots: u32,
    slots: u32,
    color: HeartColor,
}

impl HeartBar {
    pub fn new(health: f32, max: f32, absorption: f32, color: HeartColor) -> Self {
        let max = max.clamp(1.0, (MAX_HEARTS * 2) as f32);
        let health = health.ceil().clamp(0.0, max.ceil()) as u32;
        let absorption = absorption.ceil().clamp(0.0, 60.0) as u32;
        let slots = (((max + absorption as f32) / 2.0).ceil() as u32).min(MAX_HEARTS);
        let normal_slots = slots.saturating_sub(absorption.div_ceil(2));
        Self {
            health,
            absorption,
            normal_slots,
            slots,
            color,
        }
    }

    pub fn rows(self) -> u32 {
        self.slots.div_ceil(PER_ROW)
    }

    pub fn row_width(self, row: u32) -> f32 {
        let count = self.slots.saturating_sub(row * PER_ROW).min(PER_ROW);
        count as f32 * ADVANCE + SIZE - ADVANCE
    }

    pub fn icons(self) -> impl DoubleEndedIterator<Item = HeartSlot> {
        let tint = match self.color {
            HeartColor::Normal => 0,
            HeartColor::Poison => 36,
            HeartColor::Wither => 72,
        };
        (0..self.slots).map(move |slot| {
            let gold = slot >= self.normal_slots;
            let (points, icon) = if gold {
                (
                    self.absorption
                        .saturating_sub((slot - self.normal_slots) * 2),
                    160,
                )
            } else {
                (self.health.saturating_sub(slot * 2), 52)
            };
            HeartSlot {
                row: slot / PER_ROW,
                column: slot % PER_ROW,
                fill: match points {
                    0 => None,
                    1 => Some(icon + tint + 9),
                    _ => Some(icon + tint),
                },
                tintable: !gold && self.color == HeartColor::Normal,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_health_value_fills_the_expected_half_hearts() {
        for health in 0..=20 {
            let bar = HeartBar::new(health as f32, 20.0, 0.0, HeartColor::Normal);
            let icons: Vec<_> = bar.icons().map(|slot| slot.fill).collect();
            assert_eq!(icons.len(), 10);
            assert_eq!(icons.iter().filter(|&&i| i == Some(52)).count(), health / 2);
            assert_eq!(icons.iter().filter(|&&i| i == Some(61)).count(), health % 2);
            assert_eq!(
                icons[health.div_ceil(2)..],
                vec![None; 10 - health.div_ceil(2)]
            );
        }
    }

    #[test]
    fn maximum_health_sets_capacity_and_extra_rows() {
        let bar = HeartBar::new(23.0, 26.0, 0.0, HeartColor::Normal);
        assert_eq!(bar.rows(), 2);
        assert_eq!(bar.row_width(0), 81.0);
        assert_eq!(bar.row_width(1), 25.0);
        assert_eq!(
            bar.icons()
                .skip(10)
                .map(|slot| slot.fill)
                .collect::<Vec<_>>(),
            [Some(52), Some(61), None]
        );
        let bar = HeartBar::new(3.0, 5.0, 0.0, HeartColor::Normal);
        assert_eq!(bar.icons().count(), 3);
    }
}
