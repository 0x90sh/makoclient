//! The words and the decisions of the import, ported from `launcher/import-ui.js`. No Slint types here.

use mako_import::{Backup, ImportPlan};

/// What one client row shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Importing,
    Done {
        message: String,
        summary: String,
        backup: Option<Backup>,
    },
    Error(String),
    Undoing,
    Restored,
}

pub fn plural(count: usize, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

/// The ids an import applies: everything selected that would change something.
pub fn changed_ids(plan: &ImportPlan) -> Vec<String> {
    plan.items()
        .filter(|item| item.selected && !item.unchanged)
        .map(|item| item.id.clone())
        .collect()
}

pub fn offer_text(label: &str) -> String {
    format!(
        "Coming from {label}? Import your settings and play like you always do, with better FPS."
    )
}

pub fn imported_message(label: &str, count: usize) -> String {
    format!("Imported {} from {label}", plural(count, "setting"))
}

/// The plain sentence for an import error, as `importErrorMessage` words it.
pub fn error_message(text: &str) -> String {
    let lower = text.to_lowercase();
    if lower.contains("another settings import") {
        return "Another import is still running. Wait for it to finish.".into();
    }
    if lower.contains("is running. close it first") {
        return "Close the game first.".into();
    }
    if lower.starts_with("sign in first") {
        return "Sign in first.".into();
    }
    if lower.contains("backup does not exist") {
        return "That backup is gone.".into();
    }
    if lower.contains("backup is damaged") {
        return "That backup is damaged and cannot be restored.".into();
    }
    let mut chars = text.chars();
    let mut sentence: String = chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default();
    if !sentence.ends_with(['.', '!', '?']) {
        sentence.push('.');
    }
    sentence
}

fn group_name(group: mako_import::Group) -> &'static str {
    use mako_import::Group;
    match group {
        Group::Video => "Video",
        Group::Controls => "Controls",
        Group::Sound => "Sound",
        Group::Packs => "Resource packs",
        Group::Servers => "Servers",
        Group::Mods => "Mods",
        Group::Hud => "HUD",
    }
}

/// "Video 3 · Controls 2": how many applied settings each group had.
pub fn group_summary(plan: &ImportPlan, applied: &[String]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for group in &plan.groups {
        let count = group
            .items
            .iter()
            .filter(|item| applied.contains(&item.id))
            .count();
        if count > 0 {
            parts.push(format!("{} {count}", group_name(group.group)));
        }
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_plural() {
        assert_eq!(plural(1, "setting"), "1 setting");
        assert_eq!(plural(3, "setting"), "3 settings");
        assert_eq!(
            imported_message("Lunar Client", 2),
            "Imported 2 settings from Lunar Client"
        );
    }

    #[test]
    fn errors_become_short_sentences() {
        assert_eq!(
            error_message("Sign in first, so the import knows which player to set up."),
            "Sign in first."
        );
        assert_eq!(
            error_message("Another settings import is still running."),
            "Another import is still running. Wait for it to finish."
        );
        assert_eq!(
            error_message("Lunar Client is running. Close it first."),
            "Close the game first."
        );
        assert_eq!(error_message("the file is gone"), "The file is gone.");
        assert_eq!(error_message("Nope!"), "Nope!");
        assert_eq!(error_message(""), ".");
    }
}
