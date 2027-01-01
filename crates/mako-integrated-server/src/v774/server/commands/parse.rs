//! What a player can type after the slash in an own world. Which words there are, and what they
//! may be followed by, is the game's own command report; every answer is recorded
//! (`1.21.11-own-commands`, run 52155847355; `/fill` in `1.21.11-own-worlds`, run 52883437756).

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::clientbound::Commands;
use mako_protocol::v774::play::{
    COMMAND_NODE_ARGUMENT, COMMAND_NODE_LITERAL, COMMAND_NODE_ROOT, CommandNode, CommandProperties,
};
use mako_world_v774::BlockRegistry;

use super::block::TypedBlock;
use super::words::{Parsed, Words, full, unknown_word, wrong};
use crate::v774::commands::Sky;
use crate::v774::mobs::{Difficulty, MobKind};
use crate::v774::session::PlayerMode;

/// Whom a command is for.
#[derive(Debug, Clone, PartialEq)]
pub enum Who {
    Own,
    AllPlayers,
    Named(String),
    /// `@e`, of one kind or of all.
    Entities(Option<String>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coordinate {
    pub value: f64,
    pub relative: bool,
}

impl Coordinate {
    pub fn from(self, here: f64) -> f64 {
        if self.relative {
            here + self.value
        } else {
            self.value
        }
    }
}

pub type Place = [Coordinate; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clock {
    Day,
    Daytime,
    Gametime,
}

/// What `/setblock` does with the block that is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Instead {
    /// It is gone, with what it holds.
    Replace,
    /// It breaks: it and what it holds drop.
    Destroy,
    /// It stays; only air is replaced.
    Keep,
}

/// Which blocks of its box `/fill` sets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Full,
    /// The outer ones; inside is air afterwards.
    Hollow,
    /// The outer ones; the others stay.
    Outline,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Fill {
    pub corners: [Place; 2],
    pub block: TypedBlock,
    pub instead: Instead,
    pub shape: Shape,
    /// Only blocks like this one are replaced.
    pub only: Option<TypedBlock>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    GameMode(PlayerMode, Who),
    DefaultGameMode(PlayerMode),
    Difficulty(Option<Difficulty>),
    TimeSet(i64),
    TimeAdd(i64),
    TimeQuery(Clock),
    Weather(Sky, Option<u32>),
    Give(Who, String, i32),
    Clear(Who, Option<String>, Option<i32>),
    AddExperience {
        who: Who,
        amount: i32,
        levels: bool,
    },
    SetExperience {
        who: Who,
        amount: i32,
        levels: bool,
    },
    QueryExperience {
        who: Who,
        levels: bool,
    },
    Teleport(Who, Place, Option<[Coordinate; 2]>),
    TeleportTo(Who, Who),
    Kill(Who),
    SetBlock(Place, TypedBlock, Instead),
    Fill(Fill),
    Summon(MobKind, Option<Place>),
    Seed,
    Say(String),
    Me(String),
    /// `/msg`, `/tell` and `/w`.
    Whisper(Who, String),
    /// `/teammsg` and `/tm`.
    TellTeam,
    List,
}

/// The items and blocks there are, as a command names them.
pub struct Names<'a> {
    pub item: &'a dyn Fn(&str) -> bool,
    pub blocks: &'a BlockRegistry,
}

impl Words<'_> {
    fn mode(&mut self) -> Parsed<PlayerMode> {
        let (_, word) = self.need()?;
        PlayerMode::from_name(word).ok_or_else(|| {
            let with = vec![Nbt::String(word.into())];
            wrong("argument.gamemode.invalid", with, self.end)
        })
    }

    fn who(&mut self) -> Parsed<Who> {
        let (at, word) = self.need()?;
        let Some(selector) = word.strip_prefix('@') else {
            let name = word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            return if name && word.len() <= 16 {
                Ok(Who::Named(word.into()))
            } else {
                Err(wrong("argument.entity.invalid", Vec::new(), at))
            };
        };
        if !self.selectors {
            let key = "argument.entity.selector.not_allowed";
            return Err(wrong(key, Vec::new(), at));
        }
        match selector {
            "" => Err(wrong(
                "argument.entity.selector.missing",
                Vec::new(),
                self.end,
            )),
            // One player: the nearest and a random one are the player themself.
            "s" | "p" | "r" => Ok(Who::Own),
            "a" => Ok(Who::AllPlayers),
            "e" => Ok(Who::Entities(None)),
            _ => {
                let kind = selector
                    .strip_prefix("e[type=")
                    .and_then(|rest| rest.strip_suffix(']'));
                if let Some(kind) = kind.filter(|kind| !kind.contains([',', '=', '!'])) {
                    return Ok(Who::Entities(Some(full(kind))));
                }
                if let Some(options) = selector.find('[') {
                    let name = selector[options + 1..].split(['=', ']']).next();
                    let with = vec![Nbt::String(name.unwrap_or("").into())];
                    return Err(wrong(
                        "argument.entity.options.unknown",
                        with,
                        at + options + 2,
                    ));
                }
                let with = vec![Nbt::String(word.into())];
                Err(wrong("argument.entity.selector.unknown", with, at))
            }
        }
    }

    fn who_or_self(&mut self) -> Parsed<Who> {
        if self.peek().is_some() {
            self.who()
        } else {
            Ok(Who::Own)
        }
    }

    fn players(&mut self) -> Parsed<Who> {
        let at = self.at;
        match self.who()? {
            Who::Entities(_) => Err(wrong("argument.player.entities", Vec::new(), at)),
            who => Ok(who),
        }
    }

    fn coordinate(&mut self, block: bool) -> Parsed<Coordinate> {
        let missing = if block {
            "argument.pos.missing.int"
        } else {
            "argument.pos.missing.double"
        };
        let (at, word) = self.need()?;
        let relative = word.starts_with('~');
        let number = word.strip_prefix('~').unwrap_or(word);
        if relative && number.is_empty() {
            return Ok(Coordinate {
                value: 0.0,
                relative,
            });
        }
        if !number.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.') {
            return Err(wrong(missing, Vec::new(), at));
        }
        let kind = if block && !relative { "int" } else { "double" };
        let invalid = || {
            let with = vec![Nbt::String(number.into())];
            wrong(&format!("parsing.{kind}.invalid"), with, at)
        };
        if kind == "int" && number.contains('.') {
            return Err(invalid());
        }
        let value: f64 = number.parse().map_err(|_| invalid())?;
        if !value.is_finite() || value.abs() > 30_000_000.0 {
            return Err(wrong("argument.pos.outofbounds", Vec::new(), at));
        }
        Ok(Coordinate { value, relative })
    }

    /// Three coordinates. A whole number across means the middle of the block, unless `block`.
    fn place(&mut self, block: bool) -> Parsed<Place> {
        let mut place = [Coordinate {
            value: 0.0,
            relative: true,
        }; 3];
        for (axis, slot) in place.iter_mut().enumerate() {
            if axis > 0 && self.peek().is_none() {
                return Err(wrong("argument.pos3d.incomplete", Vec::new(), 0));
            }
            let whole = self.peek().is_some_and(|word| !word.contains('.'));
            *slot = self.coordinate(block)?;
            if !block && axis != 1 && whole && !slot.relative {
                slot.value += 0.5;
            }
        }
        Ok(place)
    }
}

/// Understands a typed command, without its slash. `full_rights` is false where the world does
/// not allow commands: then only the ones for everybody exist.
pub fn parse(typed: &str, names: &Names<'_>, full_rights: bool) -> Parsed<Command> {
    let mut words = Words::new(typed, full_rights);
    let (_, name) = words.take().unwrap_or((0, ""));
    let command = match name {
        "me" => return Ok(Command::Me(words.rest()?.into())),
        "list" => Command::List,
        "msg" | "tell" | "w" => {
            let who = words.players()?;
            return Ok(Command::Whisper(who, words.rest()?.into()));
        }
        "teammsg" | "tm" => {
            words.rest()?;
            return Ok(Command::TellTeam);
        }
        _ if !full_rights => return Err(wrong("command.unknown.command", Vec::new(), 0)),
        "say" => return Ok(Command::Say(words.rest()?.into())),
        "gamemode" => {
            let mode = words.mode()?;
            let who = if words.peek().is_some() {
                words.players()?
            } else {
                Who::Own
            };
            Command::GameMode(mode, who)
        }
        "defaultgamemode" => Command::DefaultGameMode(words.mode()?),
        "difficulty" => {
            let level = match words.take() {
                None => None,
                Some((at, word)) => match Difficulty::from_name(word) {
                    None => return unknown_word(at),
                    level => level,
                },
            };
            Command::Difficulty(level)
        }
        "time" => match words.need()? {
            (_, "set") => {
                let named = match words.peek() {
                    Some("day") => Some(1000),
                    Some("noon") => Some(6000),
                    Some("night") => Some(13_000),
                    Some("midnight") => Some(18_000),
                    _ => None,
                };
                match named {
                    Some(time) => {
                        words.take();
                        Command::TimeSet(time)
                    }
                    None => Command::TimeSet(words.ticks(0)?),
                }
            }
            (_, "add") => Command::TimeAdd(words.ticks(0)?),
            (_, "query") => match words.need()? {
                (_, "day") => Command::TimeQuery(Clock::Day),
                (_, "daytime") => Command::TimeQuery(Clock::Daytime),
                (_, "gametime") => Command::TimeQuery(Clock::Gametime),
                (at, _) => return unknown_word(at),
            },
            (at, _) => return unknown_word(at),
        },
        "weather" => {
            let sky = match words.need()? {
                (_, "clear") => Sky::Clear,
                (_, "rain") => Sky::Rain,
                (_, "thunder") => Sky::Thunder,
                (at, _) => return unknown_word(at),
            };
            let ticks = match words.peek() {
                Some(_) => Some(words.ticks(1)?.min(1_000_000) as u32),
                None => None,
            };
            Command::Weather(sky, ticks)
        }
        "give" => {
            let who = words.players()?;
            let item = item(&mut words, names)?;
            let count = match words.peek() {
                Some(_) => words.whole(1)?,
                None => 1,
            };
            Command::Give(who, item, count)
        }
        "clear" => {
            let who = match words.peek() {
                Some(_) => words.players()?,
                None => Who::Own,
            };
            let item = match words.peek() {
                Some("*") => {
                    words.take();
                    None
                }
                Some(_) => Some(item(&mut words, names)?),
                None => None,
            };
            let most = match words.peek() {
                Some(_) => Some(words.whole(0)?),
                None => None,
            };
            Command::Clear(who, item, most)
        }
        "xp" | "experience" => experience(&mut words)?,
        "tp" | "teleport" => teleport(&mut words)?,
        "kill" => Command::Kill(words.who_or_self()?),
        "setblock" => {
            let place = words.place(true)?;
            let block = words.block(names.blocks)?;
            let instead = match words.take() {
                None | Some((_, "replace" | "strict")) => Instead::Replace,
                Some((_, "destroy")) => Instead::Destroy,
                Some((_, "keep")) => Instead::Keep,
                Some((at, _)) => return unknown_word(at),
            };
            Command::SetBlock(place, block, instead)
        }
        "fill" => Command::Fill(fill(&mut words, names)?),
        "summon" => {
            let (_, word) = words.need()?;
            let name = full(word);
            let kind = MobKind::ALL.into_iter().find(|kind| kind.name() == name);
            let Some(kind) = kind else {
                let with = vec![
                    Nbt::String(name),
                    Nbt::String("minecraft:entity_type".into()),
                ];
                return Err(wrong("argument.resource.not_found", with, words.end));
            };
            let place = match words.peek() {
                Some(_) => Some(words.place(false)?),
                None => None,
            };
            Command::Summon(kind, place)
        }
        "seed" => Command::Seed,
        _ => return Err(wrong("command.unknown.command", Vec::new(), 0)),
    };
    words.finish()?;
    Ok(command)
}

fn item(words: &mut Words<'_>, names: &Names<'_>) -> Parsed<String> {
    let (at, word) = words.need()?;
    let name = full(word);
    if (names.item)(&name) {
        Ok(name)
    } else {
        let with = vec![Nbt::String(name)];
        Err(wrong("argument.item.id.invalid", with, at))
    }
}

fn fill(words: &mut Words<'_>, names: &Names<'_>) -> Parsed<Fill> {
    let mut fill = Fill {
        corners: [words.place(true)?, words.place(true)?],
        block: words.block(names.blocks)?,
        instead: Instead::Replace,
        shape: Shape::Full,
        only: None,
    };
    let mut how = words.take();
    if let Some((_, "replace")) = how {
        if words.peek().is_some() {
            fill.only = Some(words.block(names.blocks)?);
        }
        how = words.take();
    }
    match how {
        None | Some((_, "strict")) => {}
        Some((_, "destroy")) => fill.instead = Instead::Destroy,
        Some((_, "hollow")) => fill.shape = Shape::Hollow,
        Some((_, "outline")) => fill.shape = Shape::Outline,
        Some((_, "keep")) if fill.only.is_none() => fill.instead = Instead::Keep,
        Some((at, _)) => return unknown_word(at),
    }
    Ok(fill)
}

fn experience(words: &mut Words<'_>) -> Parsed<Command> {
    let unit = |words: &mut Words<'_>| match words.take() {
        None | Some((_, "points")) => Ok(false),
        Some((_, "levels")) => Ok(true),
        Some((at, _)) => unknown_word(at),
    };
    match words.need()? {
        (_, "add") => {
            let who = words.players()?;
            let amount = words.whole(i32::MIN)?;
            let levels = unit(words)?;
            Ok(Command::AddExperience {
                who,
                amount,
                levels,
            })
        }
        (_, "set") => {
            let who = words.players()?;
            let amount = words.whole(0)?;
            let levels = unit(words)?;
            Ok(Command::SetExperience {
                who,
                amount,
                levels,
            })
        }
        (_, "query") => {
            let who = words.players()?;
            let levels = match words.need()? {
                (_, "levels") => true,
                (_, "points") => false,
                (at, _) => return unknown_word(at),
            };
            Ok(Command::QueryExperience { who, levels })
        }
        (at, _) => unknown_word(at),
    }
}

fn teleport(words: &mut Words<'_>) -> Parsed<Command> {
    let place_next = |words: &Words<'_>| {
        words
            .peek()
            .is_some_and(|word| word.starts_with(|c: char| c.is_ascii_digit() || "~-.".contains(c)))
    };
    if place_next(words) {
        let place = words.place(false)?;
        return Ok(Command::Teleport(Who::Own, place, None));
    }
    let who = words.who()?;
    if words.peek().is_none() {
        return Ok(Command::TeleportTo(Who::Own, who));
    }
    if !place_next(words) {
        return Ok(Command::TeleportTo(who, words.who()?));
    }
    let place = words.place(false)?;
    let look = match words.peek() {
        Some(_) => Some([words.coordinate(false)?, words.coordinate(false)?]),
        None => None,
    };
    Ok(Command::Teleport(who, place, look))
}

/// One node of the tree the client completes against.
struct Node {
    name: &'static str,
    parser: Option<(i32, CommandProperties)>,
    runs: bool,
    children: Vec<Node>,
}

fn word(name: &'static str, runs: bool, children: Vec<Node>) -> Node {
    Node {
        name,
        parser: None,
        runs,
        children,
    }
}

fn argument(
    name: &'static str,
    parser: i32,
    properties: CommandProperties,
    runs: bool,
    children: Vec<Node>,
) -> Node {
    Node {
        name,
        parser: Some((parser, properties)),
        runs,
        children,
    }
}

/// The parser numbers of the game's registry `command_argument_type`.
mod parser {
    pub const INTEGER: i32 = 3;
    pub const ENTITY: i32 = 6;
    pub const BLOCK_POS: i32 = 8;
    pub const VEC3: i32 = 10;
    pub const BLOCK_STATE: i32 = 12;
    pub const BLOCK_PREDICATE: i32 = 13;
    pub const ITEM_STACK: i32 = 14;
    pub const ITEM_PREDICATE: i32 = 15;
    pub const MESSAGE: i32 = 20;
    pub const ROTATION: i32 = 29;
    pub const GAME_MODE: i32 = 42;
    pub const TIME: i32 = 43;
    pub const RESOURCE: i32 = 46;
}

/// Flags of the entity parser: only one, only players.
const ONE: u8 = 1;
const PLAYERS: u8 = 2;

fn words(full_rights: bool) -> Vec<Node> {
    use CommandProperties as P;
    let players = |runs, children| {
        let properties = P::Entity(PLAYERS);
        argument("targets", parser::ENTITY, properties, runs, children)
    };
    let message = |name| argument(name, parser::MESSAGE, P::None, true, Vec::new());
    let mut list = vec![
        word("list", true, Vec::new()),
        word("me", false, vec![message("action")]),
    ];
    for name in ["msg", "tell", "w"] {
        list.push(word(
            name,
            false,
            vec![players(false, vec![message("message")])],
        ));
    }
    for name in ["teammsg", "tm"] {
        list.push(word(name, false, vec![message("message")]));
    }
    if !full_rights {
        return list;
    }
    let mode = |children| argument("gamemode", parser::GAME_MODE, P::None, true, children);
    let time = |name, low| argument(name, parser::TIME, P::Time(low), true, Vec::new());
    let leaves = |names: &[&'static str]| -> Vec<Node> {
        names
            .iter()
            .map(|name| word(name, true, Vec::new()))
            .collect()
    };
    let least = |low| P::Int {
        min: Some(low),
        max: None,
    };
    let count = |name, low| argument(name, parser::INTEGER, least(low), true, Vec::new());
    let amount = |properties| {
        let units = leaves(&["levels", "points"]);
        argument("amount", parser::INTEGER, properties, true, units)
    };
    let location = |children| argument("location", parser::VEC3, P::None, true, children);
    let rotation = || argument("rotation", parser::ROTATION, P::None, true, Vec::new());
    let one = || {
        argument(
            "destination",
            parser::ENTITY,
            P::Entity(ONE),
            true,
            Vec::new(),
        )
    };
    let entities =
        |runs, children| argument("targets", parser::ENTITY, P::Entity(0), runs, children);
    let xp = || {
        let any = P::Int {
            min: None,
            max: None,
        };
        vec![
            word("add", false, vec![players(false, vec![amount(any)])]),
            word("set", false, vec![players(false, vec![amount(least(0))])]),
            word(
                "query",
                false,
                vec![argument(
                    "target",
                    parser::ENTITY,
                    P::Entity(ONE | PLAYERS),
                    false,
                    leaves(&["levels", "points"]),
                )],
            ),
        ]
    };
    let tp = || {
        let targets = vec![one(), location(vec![rotation()])];
        vec![one(), location(Vec::new()), entities(false, targets)]
    };
    let sky = |name| word(name, true, vec![time("duration", 1)]);
    let corner = |name, children| argument(name, parser::BLOCK_POS, P::None, false, vec![children]);
    let fill = || {
        let ways = ["destroy", "hollow", "outline", "strict"];
        let only = argument(
            "filter",
            parser::BLOCK_PREDICATE,
            P::None,
            true,
            leaves(&ways),
        );
        let mut modes = leaves(&["destroy", "hollow", "keep", "outline", "strict"]);
        modes.push(word("replace", true, vec![only]));
        let block = argument("block", parser::BLOCK_STATE, P::None, true, modes);
        vec![corner("from", corner("to", block))]
    };
    let mut set = leaves(&["day", "midnight", "night", "noon"]);
    set.push(time("time", 0));
    list.extend([
        word(
            "gamemode",
            false,
            vec![mode(vec![players(true, Vec::new())])],
        ),
        word("defaultgamemode", false, vec![mode(Vec::new())]),
        word(
            "difficulty",
            true,
            leaves(&["peaceful", "easy", "normal", "hard"]),
        ),
        word(
            "time",
            false,
            vec![
                word("add", false, vec![time("time", 0)]),
                word("query", false, leaves(&["day", "daytime", "gametime"])),
                word("set", false, set),
            ],
        ),
        word(
            "weather",
            false,
            vec![sky("clear"), sky("rain"), sky("thunder")],
        ),
        word(
            "give",
            false,
            vec![players(
                false,
                vec![argument(
                    "item",
                    parser::ITEM_STACK,
                    P::None,
                    true,
                    vec![count("count", 1)],
                )],
            )],
        ),
        word(
            "clear",
            true,
            vec![players(
                true,
                vec![argument(
                    "item",
                    parser::ITEM_PREDICATE,
                    P::None,
                    true,
                    vec![count("maxCount", 0)],
                )],
            )],
        ),
        word("xp", false, xp()),
        word("experience", false, xp()),
        word("tp", false, tp()),
        word("teleport", false, tp()),
        word("kill", true, vec![entities(true, Vec::new())]),
        word(
            "setblock",
            false,
            vec![argument(
                "pos",
                parser::BLOCK_POS,
                P::None,
                false,
                vec![argument(
                    "block",
                    parser::BLOCK_STATE,
                    P::None,
                    true,
                    leaves(&["destroy", "keep", "replace", "strict"]),
                )],
            )],
        ),
        word("fill", false, fill()),
        word(
            "summon",
            false,
            vec![argument(
                "entity",
                parser::RESOURCE,
                P::Registry("minecraft:entity_type".into()),
                true,
                vec![argument("pos", parser::VEC3, P::None, true, Vec::new())],
            )],
        ),
        word("seed", true, Vec::new()),
        word("say", false, vec![message("message")]),
    ]);
    list
}

/// The tree of all commands, for the client's colours, suggestions and its question which text
/// it signs.
pub fn tree(full_rights: bool) -> Commands {
    fn add(nodes: &mut Vec<CommandNode>, node: Node) -> i32 {
        let children = node
            .children
            .into_iter()
            .map(|child| add(nodes, child))
            .collect();
        let (parser, properties) = node.parser.unzip();
        nodes.push(CommandNode {
            kind: if parser.is_some() {
                COMMAND_NODE_ARGUMENT
            } else {
                COMMAND_NODE_LITERAL
            },
            executable: node.runs,
            restricted: false,
            children,
            redirect: None,
            name: Some(node.name.into()),
            parser,
            properties: properties.unwrap_or(CommandProperties::None),
            suggestion: None,
        });
        nodes.len() as i32 - 1
    }
    let mut nodes = Vec::new();
    let children = words(full_rights)
        .into_iter()
        .map(|node| add(&mut nodes, node))
        .collect();
    nodes.push(CommandNode {
        kind: COMMAND_NODE_ROOT,
        executable: false,
        restricted: false,
        children,
        redirect: None,
        name: None,
        parser: None,
        properties: CommandProperties::None,
        suggestion: None,
    });
    let root = nodes.len() as i32 - 1;
    Commands { nodes, root }
}
