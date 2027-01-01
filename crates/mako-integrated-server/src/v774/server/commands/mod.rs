//! Runs what a player typed. The answers are the ones of the real server
//! (`1.21.11-own-commands`).

use mako_protocol::Packet;
use mako_protocol::v774::hud::clientbound::ChangeDifficulty;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::clientbound as play_cb;
use mako_protocol::v774::play::{
    COMMAND_NODE_ARGUMENT, COMMAND_NODE_LITERAL, COMMAND_NODE_ROOT, CommandNode, CommandProperties,
};
use mako_protocol::v774::slot::Slot;
use mako_world_v774::AIR;

mod block;
mod fill;
mod info;
mod item;
mod node;
mod parse;
mod place;
mod who;
mod words;

use self::item::in_brackets;
use self::node::Node;
use self::parse::{Clock, Command, Instead, parse, words};
use self::who::{Target, find};
use self::words::{Parsed, Refusal, TICKS_PER_DAY, Words, refusal_lines};
use super::State;
use super::chat::{Said, Way};
use crate::save::GameMode;
use crate::v774::commands::{Sky, text, tr};
use crate::v774::mobs::{Difficulty, Mob};
use crate::v774::session::{Output, PlayerMode, SessionError};

/// `/give` hands over at most this many full stacks (recorded: 6400 of stone).
const MAX_GIVEN_STACKS: i32 = 100;
const CLOCK_WRAP: i64 = 1 << 31;

type Answer = Result<Vec<Nbt>, Refusal>;

const GROUPS: &[&[Entry]] = &[info::ENTRIES];

struct Entry {
    /// The command and its other names.
    names: &'static [&'static str],
    /// Whether it is there without the right to use commands.
    everybody: bool,
    tree: fn(&'static str) -> Node,
    /// Understands what stands behind the name. It changes nothing.
    read: fn(&mut Words<'_>, &State) -> Parsed<Ready>,
}

/// An understood command, which can run more than once.
type Ready = Box<dyn Fn(&mut State, &Source, &mut Output) -> Result<Answer, SessionError> + Send>;

/// Who runs a command.
struct Source {
    player: u64,
}

impl Source {
    fn here(&self, state: &State) -> [f64; 3] {
        state
            .peers
            .get(&self.player)
            .map_or([0.0; 3], |peer| peer.session.position())
    }

    /// Yaw and pitch.
    fn look(&self, state: &State) -> (f32, f32) {
        state.peers.get(&self.player).map_or((0.0, 0.0), |peer| {
            (peer.session.yaw(), peer.session.pitch())
        })
    }
}

fn done(lines: Vec<Nbt>) -> Result<Answer, SessionError> {
    Ok(Ok(lines))
}

fn one(line: Nbt) -> Result<Answer, SessionError> {
    done(vec![line])
}

fn refuse(key: &str, with: Vec<Nbt>) -> Refusal {
    Refusal {
        reason: tr(key, with),
        at: None,
    }
}

fn mode_name(mode: PlayerMode) -> Nbt {
    tr(&format!("gameMode.{}", mode.name()), Vec::new())
}

fn difficulty_name(difficulty: Difficulty) -> Nbt {
    let key = format!("options.difficulty.{}", difficulty.name());
    tr(&key, Vec::new())
}

fn said<'a>(source: &Source, text: &'a str, out: &Output) -> Said<'a> {
    Said {
        sender: source.player,
        text,
        bare: out.bare_command,
    }
}

/// The commands there are; without the right to use commands only those for everybody.
fn entries(full_rights: bool) -> impl Iterator<Item = &'static Entry> {
    let all = GROUPS.iter().copied().flatten();
    all.filter(move |entry| full_rights || entry.everybody)
}

impl State {
    /// Runs a typed command and answers the player `id` in the chat.
    pub(super) fn run_command(
        &mut self,
        id: u64,
        typed: &str,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        let answer = match self.understand(id, typed) {
            Ok(run) => run(self, &Source { player: id }, out)?,
            Err(refusal) => Err(refusal),
        };
        let lines = answer.unwrap_or_else(|refusal| refusal_lines(typed, &refusal));
        for content in lines {
            out.send(&play_cb::SystemChat {
                content,
                action_bar: false,
            })?;
        }
        Ok(())
    }

    /// Understands a typed command, without its slash.
    fn understand(&self, id: u64, typed: &str) -> Parsed<Ready> {
        let allowed = self
            .peers
            .get(&id)
            .is_some_and(|peer| peer.session.may_command());
        let mut words = Words::new(typed, allowed);
        let (_, name) = words.take().unwrap_or((0, ""));
        let Some(entry) = entries(allowed).find(|entry| entry.names.contains(&name)) else {
            let command = parse(typed, self, allowed)?;
            return Ok(Box::new(move |state, source, out| {
                state.execute(source, command.clone(), out)
            }));
        };
        let ready = (entry.read)(&mut words, self)?;
        words.finish()?;
        Ok(ready)
    }

    pub(super) fn set_difficulty(&mut self, difficulty: Difficulty) {
        self.mobs.set_difficulty(difficulty);
        for peer in self.peers.values_mut() {
            peer.session.set_difficulty(difficulty.index());
        }
        if let Ok(payload) = (ChangeDifficulty {
            difficulty: i32::from(difficulty.index()),
            locked: false,
        })
        .encode()
        {
            self.broadcast(&[payload]);
        }
    }

    fn execute(
        &mut self,
        source: &Source,
        command: Command,
        out: &mut Output,
    ) -> Result<Answer, SessionError> {
        match command {
            Command::GameMode(mode, who) => {
                let found = find!(self, source, &who);
                let changed = self.each_player(source, &found, out, |session, _, out| {
                    if session.mode() == mode {
                        return Ok(false);
                    }
                    session.change_mode(mode, out)?;
                    Ok(true)
                })?;
                let line = |target: &Target| {
                    if *target == Target::Player(source.player) {
                        tr("commands.gamemode.success.self", vec![mode_name(mode)])
                    } else {
                        let with = vec![self.name_of(*target), mode_name(mode)];
                        tr("commands.gamemode.success.other", with)
                    }
                };
                Ok(Ok(changed.iter().map(line).collect()))
            }
            Command::DefaultGameMode(mode) => {
                // An own world knows survival and creative; the player keeps their mode.
                if let Some(target) = &mut self.save {
                    target.meta.game_mode = match mode {
                        PlayerMode::Creative => GameMode::Creative,
                        _ => GameMode::Survival,
                    };
                }
                let with = vec![mode_name(mode)];
                one(tr("commands.defaultgamemode.success", with))
            }
            Command::Difficulty(None) => {
                let with = vec![difficulty_name(self.mobs.difficulty())];
                one(tr("commands.difficulty.query", with))
            }
            Command::Difficulty(Some(level)) => {
                if level == self.mobs.difficulty() {
                    let with = vec![Nbt::String(level.name().into())];
                    return Ok(Err(refuse("commands.difficulty.failure", with)));
                }
                self.set_difficulty(level);
                let with = vec![difficulty_name(level)];
                one(tr("commands.difficulty.success", with))
            }
            Command::TimeSet(time) => self.new_time(time),
            Command::TimeAdd(ticks) => {
                self.put_clock(self.time_of_day.saturating_add(ticks));
                // The answer is the time of the day here, not the whole time (recorded).
                let shown = Nbt::Int((self.time_of_day % TICKS_PER_DAY) as i32);
                one(tr("commands.time.set", vec![shown]))
            }
            Command::TimeQuery(clock) => {
                let value = match clock {
                    Clock::Day => (self.time_of_day / TICKS_PER_DAY) % CLOCK_WRAP,
                    Clock::Daytime => self.time_of_day % TICKS_PER_DAY,
                    Clock::Gametime => self.world_age % CLOCK_WRAP,
                };
                one(tr("commands.time.query", vec![Nbt::Int(value as i32)]))
            }
            Command::Weather(sky, ticks) => {
                self.weather
                    .set(sky != Sky::Clear, sky == Sky::Thunder, ticks);
                let name = match sky {
                    Sky::Clear => "clear",
                    Sky::Rain => "rain",
                    Sky::Thunder => "thunder",
                };
                one(tr(&format!("commands.weather.set.{name}"), Vec::new()))
            }
            Command::Give(who, item, count) => {
                let found = find!(self, source, &who);
                Ok(self.give(source, &found, &item, count, out)?)
            }
            Command::Clear(who, item, most) => {
                let found = find!(self, source, &who);
                let item = item
                    .and_then(|name| self.config.items.index(&name))
                    .map(i32::from);
                let mut taken = 0;
                self.each_player(source, &found, out, |session, _, out| {
                    taken += session.take_items(item, most, out)?;
                    Ok(true)
                })?;
                if taken == 0 {
                    let mut with = Vec::new();
                    let key = if let [target] = found[..] {
                        // Only the bare name here, without hover and click (recorded).
                        let name = match target {
                            Target::Player(player) => self.peers.get(&player),
                            Target::Mob(_) => None,
                        };
                        let name = name.map_or("", |peer| peer.session.name());
                        with.push(Nbt::String(name.into()));
                        "clear.failed.single"
                    } else {
                        with.push(Nbt::Int(found.len() as i32));
                        "clear.failed.multiple"
                    };
                    return Ok(Err(refuse(key, with)));
                }
                let key = if most == Some(0) {
                    "commands.clear.test"
                } else {
                    "commands.clear.success"
                };
                one(self.about(key, vec![Nbt::Int(taken)], &found))
            }
            Command::AddExperience {
                who,
                amount,
                levels,
            } => {
                let found = find!(self, source, &who);
                self.each_player(source, &found, out, |session, _, out| {
                    if levels {
                        let (level, _) = session.experience();
                        session.set_level(level.saturating_add(amount), out)?;
                    } else {
                        session.change_points(amount, out)?;
                    }
                    Ok(true)
                })?;
                let unit = if levels { "levels" } else { "points" };
                let key = format!("commands.experience.add.{unit}.success");
                one(self.about(&key, vec![Nbt::Int(amount)], &found))
            }
            Command::SetExperience {
                who,
                amount,
                levels,
            } => {
                let found = find!(self, source, &who);
                let done = self.each_player(source, &found, out, |session, _, out| {
                    if levels {
                        session.set_level(amount, out)?;
                        return Ok(true);
                    }
                    session.set_points(amount, out)
                })?;
                if done.is_empty() {
                    let key = "commands.experience.set.points.invalid";
                    return Ok(Err(refuse(key, Vec::new())));
                }
                let unit = if levels { "levels" } else { "points" };
                let key = format!("commands.experience.set.{unit}.success");
                one(self.about(&key, vec![Nbt::Int(amount)], &found))
            }
            Command::QueryExperience { who, levels } => {
                let found = find!(self, source, &who);
                let [target @ Target::Player(player)] = found[..] else {
                    return Ok(Err(refuse("argument.player.toomany", Vec::new())));
                };
                let (level, points) = self
                    .peers
                    .get(&player)
                    .map_or((0, 0), |peer| peer.session.experience());
                let (unit, value) = if levels {
                    ("levels", level)
                } else {
                    ("points", points)
                };
                let with = vec![self.name_of(target), Nbt::Int(value)];
                one(tr(&format!("commands.experience.query.{unit}"), with))
            }
            Command::Teleport(who, place, look) => {
                let found = find!(self, source, &who);
                let position = self.resolve(source, place);
                let look = look.map(|look| {
                    let (yaw, pitch) = source.look(self);
                    [
                        look[0].from(f64::from(yaw)) as f32,
                        look[1].from(f64::from(pitch)) as f32,
                    ]
                });
                let moved = self.put(source, &found, position, look, out)?;
                let shown = position.map(|v| Nbt::String(format!("{v:.6}")));
                if let [target] = moved[..] {
                    let mut with = vec![self.name_of(target)];
                    with.extend(shown);
                    let key = "commands.teleport.success.location.single";
                    return one(tr(key, with));
                }
                let mut with = vec![Nbt::Int(moved.len() as i32)];
                with.extend(shown);
                one(tr("commands.teleport.success.location.multiple", with))
            }
            Command::TeleportTo(who, to) => {
                let found = find!(self, source, &who);
                let goal = find!(self, source, &to);
                let [goal] = goal[..] else {
                    return Ok(Err(refuse("argument.entity.toomany", Vec::new())));
                };
                let (position, look) = match goal {
                    Target::Player(player) => {
                        self.peers.get(&player).map_or(([0.0; 3], None), |peer| {
                            let look = [peer.session.yaw(), peer.session.pitch()];
                            (peer.session.position(), Some(look))
                        })
                    }
                    Target::Mob(mob) => self
                        .mobs
                        .get(mob)
                        .map_or(([0.0; 3], None), |mob| (mob.position, None)),
                };
                let moved = self.put(source, &found, position, look, out)?;
                let goal = self.name_of(goal);
                if let [target] = moved[..] {
                    let with = vec![self.name_of(target), goal];
                    return one(tr("commands.teleport.success.entity.single", with));
                }
                let with = vec![Nbt::Int(moved.len() as i32), goal];
                one(tr("commands.teleport.success.entity.multiple", with))
            }
            Command::Kill(who) => {
                let found = find!(self, source, &who);
                let line = self.about("commands.kill.success", Vec::new(), &found);
                self.each_player(source, &found, out, |session, _, out| {
                    session.end(out)?;
                    Ok(true)
                })?;
                for target in found {
                    if let Target::Mob(mob) = target {
                        let ended = self.mobs.end(mob);
                        self.apply_mob_output(ended);
                    }
                }
                one(line)
            }
            Command::SetBlock(place, block, instead) => {
                let at = self.resolve(source, place).map(|v| v.floor() as i32);
                let pos = BlockPos {
                    x: at[0],
                    y: at[1],
                    z: at[2],
                };
                let Some(before) = self.world.block(pos.x, pos.y, pos.z) else {
                    return Ok(Err(refuse("argument.pos.outofworld", Vec::new())));
                };
                // `destroy` breaks even the very same block and puts it there again.
                let changes = match instead {
                    Instead::Replace => block.state != before,
                    Instead::Destroy => true,
                    Instead::Keep => block.state != before && before == AIR,
                };
                if !changes {
                    return Ok(Err(refuse("commands.setblock.failed", Vec::new())));
                }
                if instead == Instead::Destroy {
                    let held = self.empty(pos);
                    if let Some(peer) = self.peers.get_mut(&source.player) {
                        peer.session.break_open(before, held, pos, out)?;
                    }
                }
                self.set_block(pos, block.state);
                let with = at.map(Nbt::Int).to_vec();
                one(tr("commands.setblock.success", with))
            }
            Command::Fill(fill) => self.fill(source, &fill, out),
            Command::Summon(kind, place) => {
                if self.mobs.difficulty() == Difficulty::Peaceful && kind.hostile() {
                    let key = "commands.summon.failed.peaceful";
                    return Ok(Err(refuse(key, Vec::new())));
                }
                let place =
                    place.map_or_else(|| source.here(self), |place| self.resolve(source, place));
                let (mob, payloads) = self.mobs.spawn(kind, place, 0.0);
                self.broadcast(&payloads);
                let with = vec![self.name_of(Target::Mob(mob))];
                one(tr("commands.summon.success", with))
            }
            Command::Say(text) => {
                self.tell_everybody(Way::Say, &said(source, &text, out));
                Ok(Ok(Vec::new()))
            }
            Command::Me(text) => {
                self.tell_everybody(Way::Emote, &said(source, &text, out));
                Ok(Ok(Vec::new()))
            }
            Command::Whisper(who, text) => {
                let Ok(found) = self.found(source, &who) else {
                    let key = "argument.entity.notfound.player";
                    return Ok(Err(refuse(key, Vec::new())));
                };
                let said = said(source, &text, out);
                for target in found {
                    if let Target::Player(receiver) = target {
                        let name = self.name_of(target);
                        self.tell(source.player, Way::WhisperOfYours, Some(name), &said);
                        self.tell(receiver, Way::WhisperToYou, None, &said);
                    }
                }
                Ok(Ok(Vec::new()))
            }
            // Nobody is on a team here.
            Command::TellTeam => Ok(Err(refuse("commands.teammsg.failed.noteam", Vec::new()))),
        }
    }

    fn put_clock(&mut self, time: i64) {
        self.time_of_day = time;
        if let Ok(payload) = (play_cb::UpdateTime {
            world_age: self.world_age,
            time_of_day: self.time_of_day,
            tick_day_time: true,
        })
        .encode()
        {
            self.broadcast(&[payload]);
        }
    }

    fn new_time(&mut self, time: i64) -> Result<Answer, SessionError> {
        self.put_clock(time);
        let shown = Nbt::Int(time.min(i64::from(i32::MAX)) as i32);
        Ok(Ok(vec![tr("commands.time.set", vec![shown])]))
    }

    /// Moves everybody found; the mobs go there too.
    fn put(
        &mut self,
        source: &Source,
        found: &[Target],
        position: [f64; 3],
        look: Option<[f32; 2]>,
        out: &mut Output,
    ) -> Result<Vec<Target>, SessionError> {
        self.each_player(source, found, out, |session, world, out| {
            session.put_at(position, look, world, out)?;
            Ok(true)
        })?;
        for target in found {
            if let Target::Mob(mob) = target {
                self.mobs.put(*mob, position);
            }
        }
        Ok(found.to_vec())
    }

    fn give(
        &mut self,
        source: &Source,
        found: &[Target],
        name: &str,
        count: i32,
        out: &mut Output,
    ) -> Result<Answer, SessionError> {
        let items = self.config.items.clone();
        let Some((index, entry)) = items.index(name).zip(items.by_name(name)) else {
            return Ok(Err(refuse("argument.item.id.invalid", vec![text(name)])));
        };
        let shown = in_brackets(name, entry);
        let stack = entry.max_stack_size.max(1);
        let most = stack.saturating_mul(MAX_GIVEN_STACKS);
        if count > most {
            let with = vec![Nbt::Int(most), shown];
            return Ok(Err(refuse("commands.give.failed.toomanyitems", with)));
        }
        self.each_player(source, found, out, |session, _, out| {
            let mut left = count;
            while left > 0 {
                let part = Slot {
                    count: left.min(stack),
                    item_id: i32::from(index),
                    added: Vec::new(),
                    removed: Vec::new(),
                };
                left -= part.count;
                let rest = session.give(part, out)?;
                if !rest.is_empty() {
                    session.throw(rest, out);
                }
            }
            Ok(true)
        })?;
        let with = vec![Nbt::Int(count), shown];
        Ok(Ok(vec![self.about("commands.give.success", with, found)]))
    }
}

/// The tree of all commands, for the client's colours, suggestions and its question which text
/// it signs.
pub(in crate::v774) fn tree(full_rights: bool) -> play_cb::Commands {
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
    let children = entries(full_rights)
        .flat_map(|entry| entry.names.iter().map(|name| (entry.tree)(name)))
        .chain(words(full_rights))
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
    play_cb::Commands { nodes, root }
}
