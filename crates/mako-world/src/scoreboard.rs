use rustc_hash::{FxHashMap, FxHashSet};

pub const MAX_OBJECTIVES: usize = 1 << 10;
pub const MAX_SCORES: usize = 1 << 16;
pub const MAX_TEAMS: usize = 1 << 12;
pub const MAX_TEAM_MEMBERS: usize = 1 << 16;
pub const SIDEBAR_LINES: usize = 15;

pub const SLOT_LIST: i8 = 0;
pub const SLOT_SIDEBAR: i8 = 1;
pub const SLOT_BELOW_NAME: i8 = 2;
pub const SLOT_TEAM_FIRST: i8 = 3;
pub const SLOT_COUNT: usize = 19;

pub const TEAM_FRIENDLY_FIRE: u8 = 0x01;
pub const TEAM_SEE_FRIENDLY_INVISIBLES: u8 = 0x02;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ObjectiveKind {
    #[default]
    Integer,
    Hearts,
}

impl ObjectiveKind {
    pub fn parse(name: &str) -> Self {
        if name == "hearts" {
            Self::Hearts
        } else {
            Self::Integer
        }
    }

    pub fn wire_name(self) -> &'static str {
        match self {
            Self::Integer => "integer",
            Self::Hearts => "hearts",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Objective {
    pub display_name: String,
    pub kind: ObjectiveKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectiveMode {
    Create {
        display_name: String,
        kind: ObjectiveKind,
    },
    Remove,
    Update {
        display_name: String,
        kind: ObjectiveKind,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NameTagVisibility {
    #[default]
    Always,
    Never,
    HideForOtherTeams,
    HideForOwnTeam,
}

impl NameTagVisibility {
    pub fn parse(name: &str) -> Self {
        match name {
            "never" => Self::Never,
            "hideForOtherTeams" => Self::HideForOtherTeams,
            "hideForOwnTeam" => Self::HideForOwnTeam,
            _ => Self::Always,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TeamInfo {
    pub display_name: String,
    pub prefix: String,
    pub suffix: String,
    pub flags: u8,
    pub name_tag_visibility: String,
    pub color: i8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamAction {
    Create {
        info: TeamInfo,
        players: Vec<String>,
    },
    Remove,
    Update(TeamInfo),
    AddPlayers(Vec<String>),
    RemovePlayers(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Team {
    pub display_name: String,
    pub prefix: String,
    pub suffix: String,
    pub flags: u8,
    pub visibility: NameTagVisibility,
    pub color: i8,
    members: FxHashSet<String>,
}

impl Team {
    pub fn friendly_fire(&self) -> bool {
        self.flags & TEAM_FRIENDLY_FIRE != 0
    }

    pub fn sees_friendly_invisibles(&self) -> bool {
        self.flags & TEAM_SEE_FRIENDLY_INVISIBLES != 0
    }

    pub fn members(&self) -> impl Iterator<Item = &str> {
        self.members.iter().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.members.len()
    }

    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    fn set_info(&mut self, info: TeamInfo) {
        self.display_name = info.display_name;
        self.prefix = info.prefix;
        self.suffix = info.suffix;
        self.flags = info.flags;
        self.visibility = NameTagVisibility::parse(&info.name_tag_visibility);
        self.color = info.color;
    }

    pub fn format_into(&self, name: &str, out: &mut String) {
        out.push_str(&self.prefix);
        out.push_str(name);
        out.push_str(&self.suffix);
    }
}

#[derive(Debug, Default)]
pub struct Scoreboard {
    objectives: FxHashMap<String, Objective>,
    scores: FxHashMap<String, FxHashMap<String, i32>>,
    score_count: usize,
    display: [Option<String>; SLOT_COUNT],
    teams: FxHashMap<String, Team>,
    player_team: FxHashMap<String, String>,
    generation: u64,
}

impl Scoreboard {
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn clear(&mut self) {
        let generation = self.generation + 1;
        *self = Self::default();
        self.generation = generation;
    }

    pub fn is_empty(&self) -> bool {
        self.objectives.is_empty() && self.teams.is_empty()
    }

    pub fn objective(&self, name: &str) -> Option<&Objective> {
        self.objectives.get(name)
    }

    pub fn objective_in_slot(&self, slot: i8) -> Option<(&str, &Objective)> {
        let name = self.display.get(usize::try_from(slot).ok()?)?.as_deref()?;
        self.objectives.get(name).map(|o| (name, o))
    }

    pub fn score(&self, owner: &str, objective: &str) -> Option<i32> {
        self.scores.get(objective)?.get(owner).copied()
    }

    pub fn score_count(&self) -> usize {
        self.score_count
    }

    pub fn team(&self, name: &str) -> Option<&Team> {
        self.teams.get(name)
    }

    pub fn team_count(&self) -> usize {
        self.teams.len()
    }

    pub fn team_of(&self, player: &str) -> Option<(&str, &Team)> {
        let name = self.player_team.get(player)?;
        self.teams.get(name).map(|t| (name.as_str(), t))
    }

    pub fn apply_objective(&mut self, name: &str, mode: ObjectiveMode) {
        match mode {
            ObjectiveMode::Create { display_name, kind } => {
                if self.objectives.contains_key(name) || self.objectives.len() >= MAX_OBJECTIVES {
                    return;
                }
                self.objectives
                    .insert(name.to_owned(), Objective { display_name, kind });
            }
            ObjectiveMode::Update { display_name, kind } => {
                if let Some(objective) = self.objectives.get_mut(name) {
                    objective.display_name = display_name;
                    objective.kind = kind;
                }
            }
            ObjectiveMode::Remove => {
                if self.objectives.remove(name).is_none() {
                    return;
                }
                if let Some(removed) = self.scores.remove(name) {
                    self.score_count -= removed.len();
                }
                for slot in &mut self.display {
                    if slot.as_deref() == Some(name) {
                        *slot = None;
                    }
                }
            }
        }
        self.generation += 1;
    }

    pub fn set_score(&mut self, owner: &str, objective: &str, value: i32) {
        if !self.objectives.contains_key(objective) {
            return;
        }
        let scores = self.scores.entry(objective.to_owned()).or_default();
        if let Some(existing) = scores.get_mut(owner) {
            *existing = value;
        } else if self.score_count < MAX_SCORES {
            scores.insert(owner.to_owned(), value);
            self.score_count += 1;
        } else {
            return;
        }
        self.generation += 1;
    }

    pub fn remove_score(&mut self, owner: &str, objective: &str) {
        if objective.is_empty() {
            for scores in self.scores.values_mut() {
                if scores.remove(owner).is_some() {
                    self.score_count -= 1;
                }
            }
        } else if let Some(scores) = self.scores.get_mut(objective)
            && scores.remove(owner).is_some()
        {
            self.score_count -= 1;
        }
        self.generation += 1;
    }

    pub fn set_display(&mut self, slot: i8, objective: &str) {
        let Some(index) = usize::try_from(slot).ok().filter(|&i| i < SLOT_COUNT) else {
            return;
        };
        self.display[index] =
            (self.objectives.contains_key(objective)).then(|| objective.to_owned());
        self.generation += 1;
    }

    pub fn apply_team(&mut self, name: &str, action: TeamAction) {
        match action {
            TeamAction::Create { info, players } => {
                // A second create for a live team resets it instead of being dropped, so stale
                // prefixes and members never outlive the server's new state.
                if let Some(old) = self.teams.remove(name) {
                    for member in old.members {
                        self.player_team.remove(&member);
                    }
                }
                if self.teams.len() >= MAX_TEAMS {
                    self.generation += 1;
                    return;
                }
                let mut team = Team::default();
                team.set_info(info);
                self.teams.insert(name.to_owned(), team);
                self.add_members(name, players);
            }
            TeamAction::Remove => {
                if let Some(team) = self.teams.remove(name) {
                    for member in team.members {
                        self.player_team.remove(&member);
                    }
                }
            }
            TeamAction::Update(info) => {
                if let Some(team) = self.teams.get_mut(name) {
                    team.set_info(info);
                }
            }
            TeamAction::AddPlayers(players) => self.add_members(name, players),
            TeamAction::RemovePlayers(players) => {
                for player in players {
                    if self.player_team.get(&player).map(String::as_str) == Some(name) {
                        self.player_team.remove(&player);
                        if let Some(team) = self.teams.get_mut(name) {
                            team.members.remove(&player);
                        }
                    }
                }
            }
        }
        self.generation += 1;
    }

    fn add_members(&mut self, team: &str, players: Vec<String>) {
        if !self.teams.contains_key(team) {
            return;
        }
        for player in players {
            if self.player_team.len() >= MAX_TEAM_MEMBERS && !self.player_team.contains_key(&player)
            {
                continue;
            }
            if let Some(previous) = self.player_team.insert(player.clone(), team.to_owned())
                && previous != team
                && let Some(old) = self.teams.get_mut(&previous)
            {
                old.members.remove(&player);
            }
            if let Some(team) = self.teams.get_mut(team) {
                team.members.insert(player);
            }
        }
    }

    pub fn format_name(&self, owner: &str, out: &mut String) {
        match self.team_of(owner) {
            Some((_, team)) => team.format_into(owner, out),
            None => out.push_str(owner),
        }
    }

    pub fn sorted_scores<'a>(&'a self, objective: &str, out: &mut Vec<(&'a str, i32)>) {
        out.clear();
        let Some(scores) = self.scores.get(objective) else {
            return;
        };
        out.extend(scores.iter().map(|(owner, &value)| (owner.as_str(), value)));
        out.sort_unstable_by(|a, b| {
            a.1.cmp(&b.1)
                .then_with(|| cmp_ignore_case(b.0, a.0).then_with(|| b.0.cmp(a.0)))
        });
    }

    pub fn sidebar_scores<'a>(&'a self, objective: &str, out: &mut Vec<(&'a str, i32)>) {
        self.sorted_scores(objective, out);
        let total = out.len();
        out.retain(|(owner, _)| !owner.starts_with('#'));
        if out.len() > SIDEBAR_LINES {
            let skip = (total - SIDEBAR_LINES).min(out.len());
            out.drain(..skip);
        }
    }
}

fn cmp_ignore_case(a: &str, b: &str) -> std::cmp::Ordering {
    let fold = |s: &str| {
        s.encode_utf16()
            .map(|u| {
                char::from_u32(u32::from(u)).map_or(u32::from(u), |c| {
                    let upper = c.to_uppercase().next().unwrap_or(c);
                    let lower = upper.to_lowercase().next().unwrap_or(upper);
                    u32::from(lower)
                })
            })
            .collect::<Vec<_>>()
    };
    fold(a).cmp(&fold(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn objective(board: &mut Scoreboard, name: &str) {
        board.apply_objective(
            name,
            ObjectiveMode::Create {
                display_name: name.to_uppercase(),
                kind: ObjectiveKind::Integer,
            },
        );
    }

    fn lines(board: &Scoreboard, objective: &str) -> Vec<(String, i32)> {
        let mut out = Vec::new();
        board.sidebar_scores(objective, &mut out);
        out.iter().map(|&(o, v)| (o.to_owned(), v)).collect()
    }

    #[test]
    fn scores_sort_ascending_with_names_descending_so_the_sidebar_reads_top_down() {
        let mut board = Scoreboard::default();
        objective(&mut board, "side");
        for (owner, value) in [("b", 5), ("a", 5), ("c", 9), ("D", 1), ("e", 5)] {
            board.set_score(owner, "side", value);
        }
        let order: Vec<_> = lines(&board, "side").into_iter().map(|l| l.0).collect();
        assert_eq!(order, ["D", "e", "b", "a", "c"]);
    }

    #[test]
    fn sidebar_skips_by_the_unfiltered_count_so_hash_names_cost_a_line() {
        let mut board = Scoreboard::default();
        objective(&mut board, "side");
        for i in 0..40 {
            board.set_score(&format!("p{i:02}"), "side", i);
        }
        board.set_score("#hidden", "side", 1000);
        let kept = lines(&board, "side");
        assert_eq!(kept.len(), SIDEBAR_LINES - 1);
        assert_eq!(kept[0].1, 26);
        assert_eq!(kept[13].1, 39);
        assert!(kept.iter().all(|l| l.0 != "#hidden"));
    }

    #[test]
    fn objectives_and_display_slots() {
        let mut board = Scoreboard::default();
        objective(&mut board, "a");
        board.set_display(SLOT_SIDEBAR, "a");
        board.set_display(SLOT_LIST, "missing");
        assert_eq!(board.objective_in_slot(SLOT_SIDEBAR).unwrap().0, "a");
        assert!(board.objective_in_slot(SLOT_LIST).is_none());
        board.set_display(99, "a");
        board.set_display(-1, "a");
        board.set_score("x", "a", 4);
        board.apply_objective(
            "a",
            ObjectiveMode::Update {
                display_name: "New".into(),
                kind: ObjectiveKind::Hearts,
            },
        );
        assert_eq!(board.objective("a").unwrap().kind, ObjectiveKind::Hearts);
        board.apply_objective("a", ObjectiveMode::Remove);
        assert!(board.objective_in_slot(SLOT_SIDEBAR).is_none());
        assert_eq!(board.score_count(), 0);
        board.set_score("x", "a", 1);
        assert_eq!(board.score("x", "a"), None);
    }

    #[test]
    fn removing_a_score_without_an_objective_removes_it_everywhere() {
        let mut board = Scoreboard::default();
        objective(&mut board, "a");
        objective(&mut board, "b");
        board.set_score("x", "a", 1);
        board.set_score("x", "b", 2);
        board.set_score("y", "b", 3);
        board.remove_score("x", "a");
        assert_eq!(board.score("x", "b"), Some(2));
        board.remove_score("x", "");
        assert_eq!(board.score("x", "b"), None);
        assert_eq!(board.score_count(), 1);
    }

    #[test]
    fn teams_format_names_and_move_players() {
        let mut board = Scoreboard::default();
        let info = TeamInfo {
            prefix: "§c[R] ".into(),
            suffix: "§r!".into(),
            flags: 3,
            name_tag_visibility: "hideForOtherTeams".into(),
            color: 12,
            ..TeamInfo::default()
        };
        board.apply_team(
            "red",
            TeamAction::Create {
                info: info.clone(),
                players: vec!["Ann".into(), "Bob".into()],
            },
        );
        board.apply_team(
            "blue",
            TeamAction::Create {
                info: TeamInfo::default(),
                players: vec!["Bob".into()],
            },
        );
        let mut name = String::new();
        board.format_name("Ann", &mut name);
        assert_eq!(name, "§c[R] Ann§r!");
        let red = board.team("red").unwrap();
        assert!(red.friendly_fire() && red.sees_friendly_invisibles());
        assert_eq!(red.visibility, NameTagVisibility::HideForOtherTeams);
        assert_eq!(board.team_of("Bob").unwrap().0, "blue");
        assert_eq!(red.len(), 1);
        board.apply_team("red", TeamAction::RemovePlayers(vec!["Bob".into()]));
        assert_eq!(board.team_of("Bob").unwrap().0, "blue");
        board.apply_team("blue", TeamAction::RemovePlayers(vec!["Bob".into()]));
        assert!(board.team_of("Bob").is_none());
        board.apply_team("red", TeamAction::Update(TeamInfo::default()));
        assert_eq!(board.team("red").unwrap().prefix, "");
        board.apply_team("red", TeamAction::Remove);
        assert!(board.team_of("Ann").is_none());
        board.apply_team("ghost", TeamAction::AddPlayers(vec!["Zed".into()]));
        assert!(board.team_of("Zed").is_none());
    }

    #[test]
    fn visibility_names_parse() {
        assert_eq!(NameTagVisibility::parse("never"), NameTagVisibility::Never);
        assert_eq!(
            NameTagVisibility::parse("hideForOwnTeam"),
            NameTagVisibility::HideForOwnTeam
        );
        assert_eq!(NameTagVisibility::parse("?"), NameTagVisibility::Always);
    }

    #[test]
    fn limits_hold_under_hostile_load() {
        let mut board = Scoreboard::default();
        objective(&mut board, "a");
        for i in 0..MAX_SCORES + 50 {
            board.set_score(&i.to_string(), "a", 1);
        }
        assert_eq!(board.score_count(), MAX_SCORES);
        board.set_score("0", "a", 7);
        assert_eq!(board.score("0", "a"), Some(7));
        for i in 0..MAX_TEAMS + 10 {
            board.apply_team(
                &i.to_string(),
                TeamAction::Create {
                    info: TeamInfo::default(),
                    players: Vec::new(),
                },
            );
        }
        assert_eq!(board.team_count(), MAX_TEAMS);
        for i in 0..MAX_OBJECTIVES + 10 {
            objective(&mut board, &format!("o{i}"));
        }
        assert!(board.objective("o5").is_some());
        let before = board.generation();
        board.clear();
        assert!(board.is_empty() && board.generation() > before);
    }

    #[test]
    fn creating_a_team_again_resets_it() {
        let mut board = Scoreboard::default();
        let team = |prefix: &str, players: &[&str]| TeamAction::Create {
            info: TeamInfo {
                prefix: prefix.into(),
                ..TeamInfo::default()
            },
            players: players.iter().map(|p| (*p).to_owned()).collect(),
        };
        board.apply_team("a", team("§7", &["Me", "Old"]));
        board.apply_team("a", team("§c[X] ", &["Me"]));
        let mut text = String::new();
        board.format_name("Me", &mut text);
        assert_eq!(text, "§c[X] Me");
        assert!(board.team_of("Old").is_none());
    }
}
