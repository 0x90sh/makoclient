use std::io::Read;

use mako_world::scoreboard::{ObjectiveKind, ObjectiveMode, TeamAction, TeamInfo};

use crate::codec::{
    MAX_STRING_CHARS, read_f32, read_i8, read_i32, read_string, read_u8, read_var_int, write_i8,
    write_i32, write_string, write_var_int,
};
use crate::error::{Error, Result};
use crate::packet::Packet;

pub const MAX_OBJECTIVE_NAME: usize = 16;
pub const MAX_OBJECTIVE_DISPLAY: usize = 32;
pub const MAX_SCORE_OWNER: usize = 40;
pub const MAX_TEAM_NAME: usize = 16;
pub const MAX_TEAM_DISPLAY: usize = 32;
pub const MAX_TEAM_AFFIX: usize = 16;
pub const MAX_NAME_TAG_VISIBILITY: usize = 32;
pub const MAX_TEAM_PLAYERS: usize = 1 << 14;
pub const MAX_BOSS_METADATA_ENTRIES: usize = 32;

fn invalid(what: &'static str, value: i32) -> Error {
    Error::InvalidAction { what, value }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoreboardObjective {
    pub name: String,
    pub mode: ObjectiveMode,
}

impl Packet for ScoreboardObjective {
    const ID: i32 = 0x3b;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_string(out, &self.name, MAX_OBJECTIVE_NAME)?;
        match &self.mode {
            ObjectiveMode::Create { display_name, kind } => {
                write_i8(out, 0);
                write_string(out, display_name, MAX_OBJECTIVE_DISPLAY)?;
                write_string(out, kind.wire_name(), MAX_OBJECTIVE_NAME)?;
            }
            ObjectiveMode::Remove => write_i8(out, 1),
            ObjectiveMode::Update { display_name, kind } => {
                write_i8(out, 2);
                write_string(out, display_name, MAX_OBJECTIVE_DISPLAY)?;
                write_string(out, kind.wire_name(), MAX_OBJECTIVE_NAME)?;
            }
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        let name = read_string(r, MAX_OBJECTIVE_NAME)?;
        let mode = read_i8(r)?;
        let mode = match mode {
            0 | 2 => {
                let display_name = read_string(r, MAX_OBJECTIVE_DISPLAY)?;
                let kind = ObjectiveKind::parse(&read_string(r, MAX_OBJECTIVE_NAME)?);
                if mode == 0 {
                    ObjectiveMode::Create { display_name, kind }
                } else {
                    ObjectiveMode::Update { display_name, kind }
                }
            }
            1 => ObjectiveMode::Remove,
            other => return Err(invalid("objective mode", i32::from(other))),
        };
        Ok(Self { name, mode })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateScore {
    pub owner: String,
    pub objective: String,
    pub value: Option<i32>,
}

impl Packet for UpdateScore {
    const ID: i32 = 0x3c;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_string(out, &self.owner, MAX_SCORE_OWNER)?;
        write_i8(out, i8::from(self.value.is_none()));
        write_string(out, &self.objective, MAX_OBJECTIVE_NAME)?;
        if let Some(value) = self.value {
            write_var_int(out, value);
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        let owner = read_string(r, MAX_SCORE_OWNER)?;
        let action = read_i8(r)?;
        let objective = read_string(r, MAX_OBJECTIVE_NAME)?;
        let value = match action {
            0 => Some(read_var_int(r)?),
            1 => None,
            other => return Err(invalid("score action", i32::from(other))),
        };
        Ok(Self {
            owner,
            objective,
            value,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayScoreboard {
    pub slot: i8,
    pub objective: String,
}

impl Packet for DisplayScoreboard {
    const ID: i32 = 0x3d;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_i8(out, self.slot);
        write_string(out, &self.objective, MAX_OBJECTIVE_NAME)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            slot: read_i8(r)?,
            objective: read_string(r, MAX_OBJECTIVE_NAME)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Teams {
    pub name: String,
    pub action: TeamAction,
}

fn write_players(out: &mut Vec<u8>, players: &[String]) -> Result<()> {
    if players.len() > MAX_TEAM_PLAYERS {
        return Err(Error::TooManyEntries {
            len: players.len(),
            max: MAX_TEAM_PLAYERS,
        });
    }
    write_var_int(out, players.len() as i32);
    for player in players {
        write_string(out, player, MAX_SCORE_OWNER)?;
    }
    Ok(())
}

fn read_players<R: Read>(r: &mut R) -> Result<Vec<String>> {
    let count = read_var_int(r)?;
    let count = usize::try_from(count).map_err(|_| Error::NegativeLength(i64::from(count)))?;
    if count > MAX_TEAM_PLAYERS {
        return Err(Error::TooManyEntries {
            len: count,
            max: MAX_TEAM_PLAYERS,
        });
    }
    let mut players = Vec::with_capacity(count.min(256));
    for _ in 0..count {
        players.push(read_string(r, MAX_SCORE_OWNER)?);
    }
    Ok(players)
}

fn write_info(out: &mut Vec<u8>, info: &TeamInfo) -> Result<()> {
    write_string(out, &info.display_name, MAX_TEAM_DISPLAY)?;
    write_string(out, &info.prefix, MAX_TEAM_AFFIX)?;
    write_string(out, &info.suffix, MAX_TEAM_AFFIX)?;
    write_i8(out, info.flags as i8);
    write_string(out, &info.name_tag_visibility, MAX_NAME_TAG_VISIBILITY)?;
    write_i8(out, info.color);
    Ok(())
}

fn read_info<R: Read>(r: &mut R) -> Result<TeamInfo> {
    Ok(TeamInfo {
        display_name: read_string(r, MAX_TEAM_DISPLAY)?,
        prefix: read_string(r, MAX_TEAM_AFFIX)?,
        suffix: read_string(r, MAX_TEAM_AFFIX)?,
        flags: read_u8(r)?,
        name_tag_visibility: read_string(r, MAX_NAME_TAG_VISIBILITY)?,
        color: read_i8(r)?,
    })
}

impl Packet for Teams {
    const ID: i32 = 0x3e;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_string(out, &self.name, MAX_TEAM_NAME)?;
        match &self.action {
            TeamAction::Create { info, players } => {
                write_i8(out, 0);
                write_info(out, info)?;
                write_players(out, players)
            }
            TeamAction::Remove => {
                write_i8(out, 1);
                Ok(())
            }
            TeamAction::Update(info) => {
                write_i8(out, 2);
                write_info(out, info)
            }
            TeamAction::AddPlayers(players) => {
                write_i8(out, 3);
                write_players(out, players)
            }
            TeamAction::RemovePlayers(players) => {
                write_i8(out, 4);
                write_players(out, players)
            }
        }
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        let name = read_string(r, MAX_TEAM_NAME)?;
        let action = match read_i8(r)? {
            0 => TeamAction::Create {
                info: read_info(r)?,
                players: read_players(r)?,
            },
            1 => TeamAction::Remove,
            2 => TeamAction::Update(read_info(r)?),
            3 => TeamAction::AddPlayers(read_players(r)?),
            4 => TeamAction::RemovePlayers(read_players(r)?),
            other => return Err(invalid("team mode", i32::from(other))),
        };
        Ok(Self { name, action })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerListHeaderFooter {
    pub header: String,
    pub footer: String,
}

impl Packet for PlayerListHeaderFooter {
    const ID: i32 = 0x47;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_string(out, &self.header, MAX_STRING_CHARS)?;
        write_string(out, &self.footer, MAX_STRING_CHARS)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            header: read_string(r, MAX_STRING_CHARS)?,
            footer: read_string(r, MAX_STRING_CHARS)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TitleAction {
    Title(String),
    Subtitle(String),
    Times {
        fade_in: i32,
        stay: i32,
        fade_out: i32,
    },
    Clear,
    Reset,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Title {
    pub action: TitleAction,
}

impl Packet for Title {
    const ID: i32 = 0x45;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        match &self.action {
            TitleAction::Title(text) => {
                write_var_int(out, 0);
                write_string(out, text, MAX_STRING_CHARS)?;
            }
            TitleAction::Subtitle(text) => {
                write_var_int(out, 1);
                write_string(out, text, MAX_STRING_CHARS)?;
            }
            TitleAction::Times {
                fade_in,
                stay,
                fade_out,
            } => {
                write_var_int(out, 2);
                write_i32(out, *fade_in);
                write_i32(out, *stay);
                write_i32(out, *fade_out);
            }
            TitleAction::Clear => write_var_int(out, 3),
            TitleAction::Reset => write_var_int(out, 4),
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        let action = match read_var_int(r)? {
            0 => TitleAction::Title(read_string(r, MAX_STRING_CHARS)?),
            1 => TitleAction::Subtitle(read_string(r, MAX_STRING_CHARS)?),
            2 => TitleAction::Times {
                fade_in: read_i32(r)?,
                stay: read_i32(r)?,
                fade_out: read_i32(r)?,
            },
            3 => TitleAction::Clear,
            4 => TitleAction::Reset,
            other => return Err(invalid("title action", other)),
        };
        Ok(Self { action })
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BossMetadata {
    pub name: Option<String>,
    pub health: Option<f32>,
}

const METADATA_END: u8 = 0x7f;
const KIND_FLOAT: u8 = 3;
const KIND_STRING: u8 = 4;
const KIND_SLOT: u8 = 5;
const INDEX_NAME: u8 = 2;
const INDEX_HEALTH: u8 = 6;

pub fn boss_metadata(mut data: &[u8]) -> Result<BossMetadata> {
    let r = &mut data;
    let mut found = BossMetadata::default();
    for _ in 0..MAX_BOSS_METADATA_ENTRIES {
        let key = read_u8(r)?;
        if key == METADATA_END {
            return Ok(found);
        }
        let (kind, index) = (key >> 5, key & 0x1f);
        match kind {
            KIND_STRING => {
                let text = read_string(r, MAX_STRING_CHARS)?;
                if index == INDEX_NAME {
                    found.name = Some(text);
                }
            }
            KIND_FLOAT => {
                let value = read_f32(r)?;
                if index == INDEX_HEALTH {
                    found.health = Some(value);
                }
            }
            KIND_SLOT => return Ok(found),
            _ => {
                let skip = match kind {
                    0 => 1,
                    1 => 2,
                    2 => 4,
                    _ => 12,
                };
                if r.len() < skip {
                    return Err(Error::UnexpectedEof);
                }
                *r = &r[skip..];
            }
        }
    }
    Err(Error::TooManyEntries {
        len: MAX_BOSS_METADATA_ENTRIES + 1,
        max: MAX_BOSS_METADATA_ENTRIES,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip<P: Packet + PartialEq + std::fmt::Debug>(p: P) {
        let bytes = p.encode().unwrap();
        assert_eq!(P::decode(&bytes).unwrap(), p);
        crate::mutation::packet::<P>(&bytes);
    }

    fn info() -> TeamInfo {
        TeamInfo {
            display_name: "Red".into(),
            prefix: "§c".into(),
            suffix: "§r".into(),
            flags: 3,
            name_tag_visibility: "hideForOtherTeams".into(),
            color: 12,
        }
    }

    #[test]
    fn objective_round_trips_and_decodes_known_bytes() {
        round_trip(ScoreboardObjective {
            name: "side".into(),
            mode: ObjectiveMode::Create {
                display_name: "Title".into(),
                kind: ObjectiveKind::Integer,
            },
        });
        round_trip(ScoreboardObjective {
            name: "hp".into(),
            mode: ObjectiveMode::Update {
                display_name: "Health".into(),
                kind: ObjectiveKind::Hearts,
            },
        });
        round_trip(ScoreboardObjective {
            name: "gone".into(),
            mode: ObjectiveMode::Remove,
        });
        let mut bytes = vec![0x3b, 1, b'a', 0, 2, b'H', b'i', 6];
        bytes.extend_from_slice(b"hearts");
        let packet = ScoreboardObjective::decode(&bytes).unwrap();
        assert_eq!(
            packet.mode,
            ObjectiveMode::Create {
                display_name: "Hi".into(),
                kind: ObjectiveKind::Hearts
            }
        );
        assert!(ScoreboardObjective::decode(&[0x3b, 1, b'a', 3]).is_err());
    }

    #[test]
    fn score_round_trips_with_negative_and_huge_values() {
        for value in [0, 1, -1, i32::MAX, i32::MIN] {
            round_trip(UpdateScore {
                owner: "Steve".into(),
                objective: "side".into(),
                value: Some(value),
            });
        }
        round_trip(UpdateScore {
            owner: "Steve".into(),
            objective: String::new(),
            value: None,
        });
        assert!(matches!(
            UpdateScore::decode(&[0x3c, 0, 5, 0]),
            Err(Error::InvalidAction { .. })
        ));
    }

    #[test]
    fn display_and_header_footer_round_trip() {
        round_trip(DisplayScoreboard {
            slot: 1,
            objective: "side".into(),
        });
        round_trip(DisplayScoreboard {
            slot: 3,
            objective: String::new(),
        });
        round_trip(PlayerListHeaderFooter {
            header: "{\"text\":\"Top\"}".into(),
            footer: "{\"text\":\"Bottom\"}".into(),
        });
    }

    #[test]
    fn every_team_mode_round_trips() {
        for action in [
            TeamAction::Create {
                info: info(),
                players: vec!["A".into(), "B".into()],
            },
            TeamAction::Remove,
            TeamAction::Update(info()),
            TeamAction::AddPlayers(vec!["C".into()]),
            TeamAction::RemovePlayers(Vec::new()),
        ] {
            round_trip(Teams {
                name: "red".into(),
                action,
            });
        }
        assert!(matches!(
            Teams::decode(&[0x3e, 1, b'a', 9]),
            Err(Error::InvalidAction { .. })
        ));
    }

    #[test]
    fn titles_round_trip() {
        for action in [
            TitleAction::Title("{\"text\":\"Hi\"}".into()),
            TitleAction::Subtitle("sub".into()),
            TitleAction::Times {
                fade_in: 10,
                stay: 70,
                fade_out: -1,
            },
            TitleAction::Clear,
            TitleAction::Reset,
        ] {
            round_trip(Title { action });
        }
        assert!(Title::decode(&[0x45, 9]).is_err());
        assert_eq!(
            Title {
                action: TitleAction::Clear
            }
            .encode()
            .unwrap(),
            vec![0x45, 3]
        );
    }

    #[test]
    fn hostile_sizes_are_rejected() {
        let long = "x".repeat(17);
        let mut bytes = vec![0x3b];
        write_string(&mut bytes, &long, 64).unwrap();
        bytes.push(1);
        assert!(matches!(
            ScoreboardObjective::decode(&bytes),
            Err(Error::StringTooLong { .. })
        ));

        let mut owner = vec![0x3c];
        write_string(&mut owner, &"o".repeat(41), 64).unwrap();
        owner.extend_from_slice(&[1, 0]);
        assert!(matches!(
            UpdateScore::decode(&owner),
            Err(Error::StringTooLong { .. })
        ));

        let mut prefix = vec![0x3e, 1, b't', 2];
        write_string(&mut prefix, "d", 64).unwrap();
        write_string(&mut prefix, &"p".repeat(17), 64).unwrap();
        assert!(matches!(
            Teams::decode(&prefix),
            Err(Error::StringTooLong { .. })
        ));

        let mut many = vec![0x3e, 1, b't', 3];
        write_var_int(&mut many, i32::MAX);
        assert!(matches!(
            Teams::decode(&many),
            Err(Error::TooManyEntries { .. })
        ));
        let mut negative = vec![0x3e, 1, b't', 3];
        write_var_int(&mut negative, -5);
        assert!(matches!(
            Teams::decode(&negative),
            Err(Error::NegativeLength(-5))
        ));
        let mut short = vec![0x3e, 1, b't', 3];
        write_var_int(&mut short, 1000);
        assert!(matches!(Teams::decode(&short), Err(Error::UnexpectedEof)));

        let too_many = Teams {
            name: "t".into(),
            action: TeamAction::AddPlayers(vec![String::new(); MAX_TEAM_PLAYERS + 1]),
        };
        assert!(too_many.encode().is_err());
        round_trip(Teams {
            name: "t".into(),
            action: TeamAction::AddPlayers(vec!["p".into(); MAX_TEAM_PLAYERS]),
        });

        let mut huge = vec![0x47];
        write_var_int(&mut huge, 1 << 20);
        assert!(PlayerListHeaderFooter::decode(&huge).is_err());
        let mut trailing = Title {
            action: TitleAction::Clear,
        }
        .encode()
        .unwrap();
        trailing.push(1);
        assert!(matches!(
            Title::decode(&trailing),
            Err(Error::TrailingBytes(1))
        ));
    }

    #[test]
    fn boss_metadata_finds_name_and_health() {
        let mut data = vec![0x00, 0x20, 0x21, 0x01, 0x2c, 0x66];
        data.extend_from_slice(&150.0f32.to_be_bytes());
        data.push(0x82);
        write_var_int(&mut data, 5);
        data.extend_from_slice(b"Boss!");
        data.push(0xc3);
        data.extend_from_slice(&[0; 12]);
        data.push(0x7f);
        let meta = boss_metadata(&data).unwrap();
        assert_eq!(meta.name.as_deref(), Some("Boss!"));
        assert_eq!(meta.health, Some(150.0));
        assert_eq!(boss_metadata(&[0x7f]).unwrap(), BossMetadata::default());
    }

    #[test]
    fn boss_metadata_rejects_bad_data() {
        assert!(boss_metadata(&[]).is_err());
        assert!(boss_metadata(&[0x66, 0, 0]).is_err());
        assert!(boss_metadata(&[0x82, 0x05, b'a']).is_err());
        assert!(boss_metadata(&[0x21]).is_err());
        assert!(matches!(
            boss_metadata(&[0x01; 80]),
            Err(Error::TooManyEntries { .. })
        ));
        let mut long = vec![0x82];
        write_var_int(&mut long, 1 << 20);
        assert!(boss_metadata(&long).is_err());
        assert_eq!(boss_metadata(&[0xa0]).unwrap(), BossMetadata::default());
    }
}
