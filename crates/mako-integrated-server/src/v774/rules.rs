//! The game rules of an own world. Names, limits and values of a new world are the real server's
//! (`1.21.11-game-rules`, run 53168376797); the order is that of the real screen.

use std::collections::BTreeMap;

use serde::ser::{Error, SerializeMap};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use serde_json::value::RawValue;

const NAMESPACE: &str = "minecraft:";
/// How much a world file keeps of rules this version does not know. The file has to stay below
/// its limit of 64 KiB.
const MOST_UNKNOWN: usize = 16 * 1024;

/// What a rule can be. A truth value is kept as 0 or 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Truth(bool),
    Number { default: i32, min: i32, max: i32 },
}

/// The headings of the real screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heading {
    Chat,
    Drops,
    Misc,
    Mobs,
    Player,
    Spawning,
    Updates,
}

struct Entry {
    rule: Rule,
    full_name: &'static str,
    heading: Heading,
    language_key: &'static str,
    kind: Kind,
}

const fn truth(default: bool) -> Kind {
    Kind::Truth(default)
}

const fn number(default: i32, min: i32, max: i32) -> Kind {
    Kind::Number { default, min, max }
}

macro_rules! rules {
    ($($rule:ident, $name:literal, $heading:ident, $key:literal, $kind:expr;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Rule {
            $($rule),*
        }

        const TABLE: &[Entry] = &[$(Entry {
            rule: Rule::$rule,
            full_name: concat!("minecraft:", $name),
            heading: Heading::$heading,
            language_key: $key,
            kind: $kind,
        }),*];
    };
}

rules! {
    CommandBlockOutput, "command_block_output", Chat, "gamerule.commandBlockOutput", truth(true);
    LogAdminCommands, "log_admin_commands", Chat, "gamerule.logAdminCommands", truth(true);
    SendCommandFeedback, "send_command_feedback", Chat, "gamerule.sendCommandFeedback", truth(true);
    ShowAdvancementMessages, "show_advancement_messages", Chat, "gamerule.announceAdvancements", truth(true);
    ShowDeathMessages, "show_death_messages", Chat, "gamerule.showDeathMessages", truth(true);
    BlockDrops, "block_drops", Drops, "gamerule.doTileDrops", truth(true);
    BlockExplosionDropDecay, "block_explosion_drop_decay", Drops, "gamerule.blockExplosionDropDecay", truth(true);
    EntityDrops, "entity_drops", Drops, "gamerule.doEntityDrops", truth(true);
    MobDrops, "mob_drops", Drops, "gamerule.doMobLoot", truth(true);
    MobExplosionDropDecay, "mob_explosion_drop_decay", Drops, "gamerule.mobExplosionDropDecay", truth(true);
    ProjectilesCanBreakBlocks, "projectiles_can_break_blocks", Drops, "gamerule.projectilesCanBreakBlocks", truth(true);
    TntExplosionDropDecay, "tnt_explosion_drop_decay", Drops, "gamerule.tntExplosionDropDecay", truth(false);
    AllowEnteringNetherUsingPortals, "allow_entering_nether_using_portals", Misc, "gamerule.allowEnteringNetherUsingPortals", truth(true);
    CommandBlocksWork, "command_blocks_work", Misc, "gamerule.commandBlocksEnabled", truth(true);
    GlobalSoundEvents, "global_sound_events", Misc, "gamerule.globalSoundEvents", truth(true);
    MaxBlockModifications, "max_block_modifications", Misc, "gamerule.commandModificationBlockLimit", number(32_768, 1, i32::MAX);
    MaxCommandForks, "max_command_forks", Misc, "gamerule.maxCommandForkCount", number(65_536, 0, i32::MAX);
    MaxCommandSequenceLength, "max_command_sequence_length", Misc, "gamerule.maxCommandChainLength", number(65_536, 0, i32::MAX);
    ReducedDebugInfo, "reduced_debug_info", Misc, "gamerule.reducedDebugInfo", truth(false);
    SpawnerBlocksWork, "spawner_blocks_work", Misc, "gamerule.spawnerBlocksEnabled", truth(true);
    TntExplodes, "tnt_explodes", Misc, "gamerule.tntExplodes", truth(true);
    ForgiveDeadPlayers, "forgive_dead_players", Mobs, "gamerule.forgiveDeadPlayers", truth(true);
    MaxEntityCramming, "max_entity_cramming", Mobs, "gamerule.maxEntityCramming", number(24, 0, i32::MAX);
    MobGriefing, "mob_griefing", Mobs, "gamerule.mobGriefing", truth(true);
    Raids, "raids", Mobs, "gamerule.minecraft.raids", truth(true);
    UniversalAnger, "universal_anger", Mobs, "gamerule.universalAnger", truth(false);
    DrowningDamage, "drowning_damage", Player, "gamerule.drowningDamage", truth(true);
    ElytraMovementCheck, "elytra_movement_check", Player, "gamerule.minecraft.elytra_movement_check", truth(true);
    EnderPearlsVanishOnDeath, "ender_pearls_vanish_on_death", Player, "gamerule.enderPearlsVanishOnDeath", truth(true);
    FallDamage, "fall_damage", Player, "gamerule.fallDamage", truth(true);
    FireDamage, "fire_damage", Player, "gamerule.fireDamage", truth(true);
    FreezeDamage, "freeze_damage", Player, "gamerule.freezeDamage", truth(true);
    ImmediateRespawn, "immediate_respawn", Player, "gamerule.doImmediateRespawn", truth(false);
    KeepInventory, "keep_inventory", Player, "gamerule.keepInventory", truth(false);
    LimitedCrafting, "limited_crafting", Player, "gamerule.doLimitedCrafting", truth(false);
    LocatorBar, "locator_bar", Player, "gamerule.locatorBar", truth(true);
    NaturalHealthRegeneration, "natural_health_regeneration", Player, "gamerule.naturalRegeneration", truth(true);
    PlayerMovementCheck, "player_movement_check", Player, "gamerule.minecraft.player_movement_check", truth(true);
    PlayersNetherPortalCreativeDelay, "players_nether_portal_creative_delay", Player, "gamerule.playersNetherPortalCreativeDelay", number(0, 0, i32::MAX);
    PlayersNetherPortalDefaultDelay, "players_nether_portal_default_delay", Player, "gamerule.playersNetherPortalDefaultDelay", number(80, 0, i32::MAX);
    PlayersSleepingPercentage, "players_sleeping_percentage", Player, "gamerule.playersSleepingPercentage", number(100, 0, i32::MAX);
    Pvp, "pvp", Player, "gamerule.pvp", truth(true);
    RespawnRadius, "respawn_radius", Player, "gamerule.spawnRadius", number(10, 0, i32::MAX);
    SpectatorsGenerateChunks, "spectators_generate_chunks", Player, "gamerule.spectatorsGenerateChunks", truth(true);
    SpawnMobs, "spawn_mobs", Spawning, "gamerule.doMobSpawning", truth(true);
    SpawnMonsters, "spawn_monsters", Spawning, "gamerule.spawnMonsters", truth(true);
    SpawnPatrols, "spawn_patrols", Spawning, "gamerule.doPatrolSpawning", truth(true);
    SpawnPhantoms, "spawn_phantoms", Spawning, "gamerule.doInsomnia", truth(true);
    SpawnWanderingTraders, "spawn_wandering_traders", Spawning, "gamerule.doTraderSpawning", truth(true);
    SpawnWardens, "spawn_wardens", Spawning, "gamerule.doWardenSpawning", truth(true);
    AdvanceTime, "advance_time", Updates, "gamerule.doDaylightCycle", truth(true);
    AdvanceWeather, "advance_weather", Updates, "gamerule.doWeatherCycle", truth(true);
    FireSpreadRadiusAroundPlayer, "fire_spread_radius_around_player", Updates, "gamerule.minecraft.fire_spread_radius_around_player", number(128, -1, i32::MAX);
    LavaSourceConversion, "lava_source_conversion", Updates, "gamerule.lavaSourceConversion", truth(false);
    MaxSnowAccumulationHeight, "max_snow_accumulation_height", Updates, "gamerule.snowAccumulationHeight", number(1, 0, 8);
    RandomTickSpeed, "random_tick_speed", Updates, "gamerule.randomTickSpeed", number(3, 0, i32::MAX);
    SpreadVines, "spread_vines", Updates, "gamerule.doVinesSpread", truth(true);
    WaterSourceConversion, "water_source_conversion", Updates, "gamerule.waterSourceConversion", truth(true);
}

impl Rule {
    pub fn all() -> impl Iterator<Item = Self> {
        TABLE.iter().map(|entry| entry.rule)
    }

    /// The rule of this name, with or without `minecraft:` in front.
    pub fn named(name: &str) -> Option<Self> {
        let name = name.strip_prefix(NAMESPACE).unwrap_or(name);
        Self::all().find(|rule| rule.name() == name)
    }

    fn entry(self) -> &'static Entry {
        &TABLE[self as usize]
    }

    pub fn name(self) -> &'static str {
        &self.full_name()[NAMESPACE.len()..]
    }

    pub fn full_name(self) -> &'static str {
        self.entry().full_name
    }

    pub fn heading(self) -> Heading {
        if crate::fault() == 2 && self == Rule::MobGriefing {
            return Heading::Player;
        }
        self.entry().heading
    }

    /// Where the language file has its name for the screen; the longer text is below
    /// `.description`.
    pub fn language_key(self) -> &'static str {
        if crate::fault() == 1 && self == Rule::Pvp {
            return "gamerule.pvpp";
        }
        self.entry().language_key
    }

    pub fn kind(self) -> Kind {
        self.entry().kind
    }

    /// A value of this rule as commands and the screen write it.
    pub fn shown(self, value: i32) -> String {
        match self.kind() {
            Kind::Truth(_) => (value != 0).to_string(),
            Kind::Number { .. } => value.to_string(),
        }
    }
}

/// What every rule of a world is set to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rules([i32; TABLE.len()]);

impl Default for Rules {
    fn default() -> Self {
        Self(std::array::from_fn(|index| match TABLE[index].kind {
            Kind::Truth(default) => i32::from(default),
            Kind::Number { default, .. } => default,
        }))
    }
}

impl Rules {
    pub fn truth(&self, rule: Rule) -> bool {
        self.number(rule) != 0
    }

    pub fn number(&self, rule: Rule) -> i32 {
        self.0[rule as usize]
    }

    /// False, and nothing changes, for a value the rule cannot have.
    pub fn set(&mut self, rule: Rule, value: i32) -> bool {
        let (min, max) = match rule.kind() {
            Kind::Truth(_) => (0, 1),
            Kind::Number { min, max, .. } => (min, max),
        };
        let allowed = (min..=max).contains(&value);
        if crate::fault() == 9 {
            self.0[rule as usize] = value.clamp(min, max);
            return true;
        }
        if allowed {
            self.0[rule as usize] = value;
        }
        allowed
    }

    /// The rules that are not as in a new world.
    pub fn changed(&self) -> impl Iterator<Item = (Rule, i32)> {
        let new = Self::default();
        let all = Rule::all().map(|rule| (rule, self.number(rule)));
        all.filter(move |(rule, value)| new.number(*rule) != *value)
    }
}

/// The rules in the file of a world: only those that were changed, and as they stand there those
/// that a newer version wrote. What makes no sense counts as not written and never keeps a world
/// from opening.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SavedRules {
    pub rules: Rules,
    unknown: BTreeMap<String, String>,
}

impl SavedRules {
    pub fn is_empty(&self) -> bool {
        self.unknown.is_empty() && self.rules == Rules::default()
    }

    fn read(text: &str) -> Self {
        let mut saved = Self::default();
        let written: BTreeMap<String, Box<RawValue>> =
            serde_json::from_str(text).unwrap_or_default();
        let mut room = MOST_UNKNOWN;
        for (name, value) in written {
            let value = value.get();
            if let Some(rule) = Rule::all().find(|rule| rule.name() == name) {
                let value = match (rule.kind(), serde_json::from_str(value)) {
                    (Kind::Truth(_), Ok(Value::Bool(value))) => Some(i32::from(value)),
                    (Kind::Number { .. }, Ok(Value::Number(value))) => {
                        value.as_i64().and_then(|value| i32::try_from(value).ok())
                    }
                    _ => None,
                };
                if let Some(value) = value {
                    saved.rules.set(rule, value);
                }
                continue;
            }
            // Quotes, indentation and the like around each.
            let size = name.len() + value.len() + 16;
            let plain = |c: u8| c.is_ascii_alphanumeric() || b"_-.:/".contains(&c);
            if size <= room && name.bytes().all(plain) {
                room -= size;
                saved.unknown.insert(name, value.into());
            }
        }
        saved
    }
}

impl<'de> Deserialize<'de> for SavedRules {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Raw, because one number too large for any type would make the whole file unreadable.
        let text = Box::<RawValue>::deserialize(deserializer)?;
        Ok(Self::read(text.get()))
    }
}

impl Serialize for SavedRules {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        let all = Rule::all().map(|rule| (rule, self.rules.number(rule)));
        let changed: Vec<_> = if crate::fault() == 7 {
            all.collect()
        } else {
            self.rules.changed().collect()
        };
        for (rule, value) in changed {
            match rule.kind() {
                Kind::Truth(_) => map.serialize_entry(rule.name(), &(value != 0))?,
                Kind::Number { .. } => map.serialize_entry(rule.name(), &value)?,
            }
        }
        for (name, text) in &self.unknown {
            if crate::fault() == 8 {
                continue;
            }
            let value: &RawValue = serde_json::from_str(text).map_err(S::Error::custom)?;
            map.serialize_entry(name, value)?;
        }
        map.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_the_one_of_the_real_server() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../mako-difftest/traces/1.21.11-game-rules/commands.json"
        );
        let recorded: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let recorded = recorded["rules"].as_object().unwrap();
        assert_eq!(Rule::all().count(), recorded.len());
        for (index, rule) in Rule::all().enumerate() {
            assert_eq!(rule as usize, index);
            assert_eq!(Rule::named(rule.full_name()), Some(rule));
            let real = &recorded[rule.name()];
            let ours = match rule.kind() {
                Kind::Truth(default) => serde_json::json!({ "default": default }),
                Kind::Number { default, min, max } if max == i32::MAX => {
                    serde_json::json!({ "default": default, "min": min })
                }
                Kind::Number { default, min, max } => {
                    serde_json::json!({ "default": default, "min": min, "max": max })
                }
            };
            assert_eq!(real, &ours, "{}", rule.name());
        }
    }

    #[test]
    fn a_rule_takes_only_what_it_allows() {
        let mut rules = Rules::default();
        assert!(!rules.set(Rule::KeepInventory, 2));
        assert!(!rules.set(Rule::MaxBlockModifications, 0));
        assert!(!rules.set(Rule::MaxSnowAccumulationHeight, 9));
        assert_eq!(rules, Rules::default());
        assert!(rules.set(Rule::FireSpreadRadiusAroundPlayer, -1));
        let changed: Vec<_> = rules.changed().collect();
        assert_eq!(changed, [(Rule::FireSpreadRadiusAroundPlayer, -1)]);
    }

    #[test]
    fn nothing_under_rules_makes_the_file_unreadable() {
        let deep = "[".repeat(5_000) + &"]".repeat(5_000);
        for odd in ["5", "null", "[]", "\"x\"", r#"{"\ud800": 1}"#, &deep] {
            let read: SavedRules = serde_json::from_str(odd).unwrap();
            assert!(read.is_empty(), "{odd:.40}");
        }
        let text = format!(
            r#"{{"tomorrow": {deep}, "pvp": 1e999, "raids": {deep}, "respawn_radius": 1e999,
                "mob_griefing": false, "odd \u0001 name": 1}}"#
        );
        let read: SavedRules = serde_json::from_str(&text).unwrap();
        let changed: Vec<_> = read.rules.changed().collect();
        assert_eq!(changed, [(Rule::MobGriefing, 0)]);
        let written = serde_json::to_string(&read).unwrap();
        assert_eq!(
            written,
            format!(r#"{{"mob_griefing":false,"tomorrow":{deep}}}"#)
        );
        assert_eq!(serde_json::from_str::<SavedRules>(&written).unwrap(), read);
    }

    /// A file below the limit must not be written back above it: it would never open again.
    #[test]
    fn many_unknown_rules_do_not_make_the_file_grow() {
        let many: Vec<String> = (0..6_000).map(|n| format!("\"{n}\":1")).collect();
        let text = format!("{{{}}}", many.join(","));
        let read: SavedRules = serde_json::from_str(&text).unwrap();
        assert!(!read.is_empty());
        let written = serde_json::to_string_pretty(&read).unwrap();
        assert!(written.len() <= MOST_UNKNOWN, "{}", written.len());
    }
}
