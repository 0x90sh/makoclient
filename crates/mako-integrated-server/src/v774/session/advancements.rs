//! What a player of an own world reaches, and who hears of it.

use mako_protocol::v774::play::clientbound::SystemChat;
use mako_protocol::v774::screens::clientbound::SelectAdvancementsTab;
use mako_protocol::v774::screens::serverbound::AdvancementTab;
use mako_protocol::v774::slot::Slot;

use super::super::advancements::{Progress, SavedAdvancements};
use super::{Output, Session, SessionError};
use crate::save::now_ms;

#[derive(Debug, Default)]
pub(super) struct Reached {
    progress: Option<Progress>,
    /// The player's menu as it was counted last. It starts empty, so that whatever a player brings
    /// along counts.
    counted: Vec<Slot>,
    tab: Option<String>,
}

impl Session {
    pub(super) fn restore_advancements(&mut self, saved: Option<SavedAdvancements>) {
        let all = self.config.advancements.clone();
        self.reached.progress = Some(Progress::new(all, saved.unwrap_or_default()));
    }

    pub fn saved_advancements(&self) -> Option<SavedAdvancements> {
        self.reached.progress.as_ref().map(Progress::saved)
    }

    /// Counts the slots that changed since the last tick and tells the client what is new.
    pub(super) fn tick_advancements(&mut self, out: &mut Output) -> Result<(), SessionError> {
        if self.config.advancements.is_empty() {
            return Ok(());
        }
        let all = self.config.advancements.clone();
        let Reached {
            progress, counted, ..
        } = &mut self.reached;
        let progress =
            progress.get_or_insert_with(|| Progress::new(all.clone(), Default::default()));
        let menu = &self.inventory.player_slots;
        counted.resize_with(menu.len(), Slot::empty);
        let mut earned = Vec::new();
        for (at, (slot, counted)) in menu.iter().zip(counted).enumerate() {
            if slot == counted || (slot.is_empty() && counted.is_empty()) {
                continue;
            }
            counted.clone_from(slot);
            earned.extend(progress.inventory_changed(menu, at, now_ms()));
        }
        let mut points = 0i32;
        for reached in earned {
            if let Some(content) = all.announcement(&reached.id, self.chat_name()) {
                let line = SystemChat {
                    content,
                    action_bar: false,
                };
                // Not `send_all`, which comes after the player's own packets: the line goes first.
                out.send(&line)?;
                out.send_others(&line)?;
            }
            points = points.saturating_add(reached.experience.max(0));
        }
        // The real server tells the score, then the update, then the experience bar (run 53168052459).
        let mut gained = Output::default();
        if points > 0 {
            self.add_experience(points, &mut gained)?;
        }
        out.own.extend(gained.broadcast.iter().cloned());
        out.others.extend(gained.broadcast);
        if let Some(update) = self.reached.progress.as_mut().and_then(Progress::update) {
            out.send(&update)?;
        }
        out.own.extend(gained.own);
        Ok(())
    }

    /// The player looks at a tab. The server answers when another one is chosen by that.
    pub(super) fn open_tab(
        &mut self,
        seen: AdvancementTab,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        let AdvancementTab::Open(id) = seen else {
            return Ok(());
        };
        let all = &self.config.advancements;
        if !all.contains(&id) {
            return Ok(());
        }
        let tab = all.is_tab(&id).then_some(id);
        if tab == self.reached.tab {
            return Ok(());
        }
        self.reached.tab.clone_from(&tab);
        out.send(&SelectAdvancementsTab { id: tab })
    }
}
