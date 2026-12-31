use mako_integrated_server::{Difficulty, GameMode, GameRules};
use mako_world::ItemStack;
use serde_json::{Value, json};

use crate::chat::{self, Span, Translations};
use crate::chat_item;
use crate::containers::effect_name_key;
use crate::tooltip;

const COMMANDS: [&str; 11] = [
    "difficulty",
    "effect",
    "gamemode",
    "gamerule",
    "give",
    "kill",
    "seed",
    "time",
    "tp",
    "weather",
    "xp",
];
const OPEN_COMMANDS: [&str; 1] = ["seed"];
const RULES: [&str; 3] = ["doDaylightCycle", "doMobSpawning", "keepInventory"];
const EFFECTS: [&str; 23] = [
    "speed",
    "slowness",
    "haste",
    "mining_fatigue",
    "strength",
    "instant_health",
    "instant_damage",
    "jump_boost",
    "nausea",
    "regeneration",
    "resistance",
    "fire_resistance",
    "water_breathing",
    "invisibility",
    "blindness",
    "night_vision",
    "hunger",
    "weakness",
    "poison",
    "wither",
    "health_boost",
    "absorption",
    "saturation",
];
const INSTANT_HEALTH: u8 = 6;
const INSTANT_DAMAGE: u8 = 7;
const MAX_COORD: f64 = 30_000_000.0;
const DAY_LENGTH: u64 = 24_000;
const DAY: i32 = 1000;
const NIGHT: i32 = 13_000;
const EFFECT_TICKS: i32 = 600;
const MAX_EFFECT_SECONDS: i32 = 1_000_000;
const NAMESPACE: &str = "minecraft:";
/// The real client has this as plain English text, without a key of its own.
const NAME_A_PLAYER: &str = "You must specify which player you wish to perform this action on.";

#[derive(Clone, Copy)]
pub struct Context<'a> {
    pub player: &'a str,
    pub position: [f64; 3],
    pub rotation: [f32; 2],
    pub seed: i64,
    pub cheats: bool,
    pub ticks: u64,
    pub rules: GameRules,
    pub effects: &'a [u8],
    /// A command block runs the command, not the player.
    pub from_block: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weather {
    Clear,
    Rain,
    Thunder,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    GameMode(GameMode),
    SetTime(u64),
    AddTime(u64),
    Teleport {
        position: [f64; 3],
        rotation: [f32; 2],
    },
    Give(ItemStack),
    Weather(Weather),
    Difficulty(Difficulty),
    Kill,
    Effect {
        id: u8,
        ticks: i32,
        amplifier: i8,
    },
    RemoveEffect(u8),
    ClearEffects,
    Heal(f32),
    Harm(f32),
    Experience(i32),
    Levels(i32),
    Rules(GameRules),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Arg {
    Text(String),
    Key(&'static str),
    Item(ItemStack),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Translated {
        key: &'static str,
        args: Vec<Arg>,
        error: bool,
    },
    Plain(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub changes: Vec<Change>,
    pub reply: Reply,
}

type Step<T> = Result<T, Reply>;

fn ok(key: &'static str, args: Vec<Arg>) -> Reply {
    Reply::Translated {
        key,
        args,
        error: false,
    }
}

fn fail(key: &'static str, args: Vec<Arg>) -> Reply {
    Reply::Translated {
        key,
        args,
        error: true,
    }
}

fn text(value: impl ToString) -> Arg {
    Arg::Text(value.to_string())
}

fn usage(key: &'static str) -> Reply {
    fail("commands.generic.usage", vec![Arg::Key(key)])
}

/// A command block may do everything, but it is no player: commands that mean the one who typed them
/// need a name or a selector.
pub fn run_from_block(line: &str, ctx: &Context) -> Run {
    let block = Context {
        cheats: true,
        from_block: true,
        ..*ctx
    };
    run(line, &block)
}

fn sender<'a>(ctx: &Context<'a>) -> Step<&'a str> {
    match ctx.from_block {
        true => Err(fail(NAME_A_PLAYER, Vec::new())),
        false => Ok(ctx.player),
    }
}

pub fn run(line: &str, ctx: &Context) -> Run {
    let body = line.strip_prefix('/').unwrap_or(line);
    let mut words = body.split(' ').filter(|word| !word.is_empty());
    let name = words.next().unwrap_or_default().to_ascii_lowercase();
    let args: Vec<&str> = words.collect();
    let done = |result: Step<(Vec<Change>, Reply)>| match result {
        Ok((changes, reply)) => Run { changes, reply },
        Err(reply) => Run {
            changes: Vec::new(),
            reply,
        },
    };
    if !COMMANDS.contains(&name.as_str()) {
        return done(Err(fail("commands.generic.notFound", Vec::new())));
    }
    if !usable(&name, ctx) {
        return done(Err(fail("commands.generic.permission", Vec::new())));
    }
    done(match name.as_str() {
        "gamemode" => gamemode(&args, ctx),
        "time" => time(&args, ctx),
        "tp" => teleport(&args, ctx),
        "give" => give(&args, ctx),
        "weather" => weather(&args),
        "difficulty" => difficulty(&args),
        "kill" => kill(&args, ctx),
        "effect" => effect(&args, ctx),
        "xp" => experience(&args, ctx),
        "seed" => Ok((
            Vec::new(),
            ok("commands.seed.success", vec![text(ctx.seed)]),
        )),
        _ => gamerule(&args, ctx),
    })
}

fn usable(name: &str, ctx: &Context) -> bool {
    ctx.cheats || OPEN_COMMANDS.contains(&name)
}

fn int(word: &str, min: i32, max: i32) -> Step<i32> {
    let value: i32 = word
        .parse()
        .map_err(|_| fail("commands.generic.num.invalid", vec![text(word)]))?;
    if value < min {
        return Err(fail(
            "commands.generic.num.tooSmall",
            vec![text(value), text(min)],
        ));
    }
    if value > max {
        return Err(fail(
            "commands.generic.num.tooBig",
            vec![text(value), text(max)],
        ));
    }
    Ok(value)
}

fn boolean(word: &str) -> Step<bool> {
    match word {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(fail("commands.generic.boolean.invalid", vec![text(word)])),
    }
}

fn player<'a>(word: &str, ctx: &Context<'a>) -> Step<&'a str> {
    let selector = matches!(word, "@p" | "@a" | "@r" | "@e")
        || ["@p[", "@a[", "@r[", "@e["]
            .iter()
            .any(|prefix| word.starts_with(prefix));
    if selector || word.eq_ignore_ascii_case(ctx.player) {
        Ok(ctx.player)
    } else {
        Err(fail("commands.generic.player.notFound", Vec::new()))
    }
}

fn coordinate(base: f64, word: &str, center: bool) -> Step<f64> {
    let relative = word.starts_with('~');
    let number = if relative { &word[1..] } else { word };
    if relative && number.is_empty() {
        return Ok(base);
    }
    let mut value: f64 = number
        .parse()
        .ok()
        .filter(|value: &f64| value.is_finite())
        .ok_or_else(|| fail("commands.generic.num.invalid", vec![text(word)]))?;
    if !relative && center && !number.contains('.') {
        value += 0.5;
    }
    if relative {
        value += base;
    }
    if value < -MAX_COORD {
        return Err(fail(
            "commands.generic.num.tooSmall",
            vec![text(value as i64), text(-MAX_COORD as i64)],
        ));
    }
    if value > MAX_COORD {
        return Err(fail(
            "commands.generic.num.tooBig",
            vec![text(value as i64), text(MAX_COORD as i64)],
        ));
    }
    Ok(value)
}

fn java_double(value: f64) -> String {
    let shown = value.to_string();
    if shown.contains(['.', 'e', 'N', 'i']) {
        shown
    } else {
        format!("{shown}.0")
    }
}

fn gamemode(args: &[&str], ctx: &Context) -> Step<(Vec<Change>, Reply)> {
    let Some(word) = args.first() else {
        return Err(usage("commands.gamemode.usage"));
    };
    let mode = match *word {
        "survival" | "s" => GameMode::Survival,
        "creative" | "c" => GameMode::Creative,
        "adventure" | "a" | "spectator" | "sp" => {
            return Err(usage("commands.gamemode.usage"));
        }
        number => match int(number, 0, 3)? {
            0 => GameMode::Survival,
            1 => GameMode::Creative,
            _ => return Err(usage("commands.gamemode.usage")),
        },
    };
    let target = match args.get(1) {
        Some(target) => player(target, ctx)?,
        None => sender(ctx)?,
    };
    let name = match mode {
        GameMode::Survival => "gameMode.survival",
        GameMode::Creative => "gameMode.creative",
    };
    let reply = match ctx.from_block {
        true => ok(
            "commands.gamemode.success.other",
            vec![text(target), Arg::Key(name)],
        ),
        false => ok("commands.gamemode.success.self", vec![Arg::Key(name)]),
    };
    Ok((vec![Change::GameMode(mode)], reply))
}

fn time(args: &[&str], ctx: &Context) -> Step<(Vec<Change>, Reply)> {
    let (Some(action), Some(value)) = (args.first(), args.get(1)) else {
        return Err(usage("commands.time.usage"));
    };
    match *action {
        "set" => {
            let ticks = match *value {
                "day" => DAY,
                "night" => NIGHT,
                number => int(number, 0, i32::MAX)?,
            };
            Ok((
                vec![Change::SetTime(ticks as u64)],
                ok("commands.time.set", vec![text(ticks)]),
            ))
        }
        "add" => {
            let ticks = int(value, 0, i32::MAX)?;
            Ok((
                vec![Change::AddTime(ticks as u64)],
                ok("commands.time.added", vec![text(ticks)]),
            ))
        }
        "query" => {
            let shown = match *value {
                "daytime" => ctx.ticks % DAY_LENGTH,
                "gametime" => ctx.ticks,
                _ => return Err(usage("commands.time.usage")),
            };
            Ok((Vec::new(), ok("commands.time.query", vec![text(shown)])))
        }
        _ => Err(usage("commands.time.usage")),
    }
}

fn teleport(args: &[&str], ctx: &Context) -> Step<(Vec<Change>, Reply)> {
    let count = args.len();
    if count == 0 {
        return Err(usage("commands.tp.usage"));
    }
    let first = if matches!(count, 2 | 4 | 6) {
        player(args[0], ctx)?;
        1
    } else {
        sender(ctx)?;
        0
    };
    if count <= 2 {
        let target = player(args[first], ctx)?;
        return Ok((
            Vec::new(),
            ok("commands.tp.success", vec![text(ctx.player), text(target)]),
        ));
    }
    if count < first + 3 {
        return Err(usage("commands.tp.usage"));
    }
    let [x, y, z] = ctx.position;
    let position = [
        coordinate(x, args[first], true)?,
        coordinate(y, args[first + 1], false)?,
        coordinate(z, args[first + 2], true)?,
    ];
    let mut rotation = ctx.rotation;
    if count > first + 3 {
        let (Some(yaw), Some(pitch)) = (args.get(first + 3), args.get(first + 4)) else {
            return Err(usage("commands.tp.usage"));
        };
        let yaw = coordinate(f64::from(rotation[0]), yaw, false)? as f32;
        let pitch = coordinate(f64::from(rotation[1]), pitch, false)? as f32;
        rotation = [wrap_degrees(yaw), pitch.clamp(-90.0, 90.0)];
    }
    let reply = ok(
        "commands.tp.success.coordinates",
        vec![
            text(ctx.player),
            text(java_double(position[0])),
            text(java_double(position[1])),
            text(java_double(position[2])),
        ],
    );
    Ok((vec![Change::Teleport { position, rotation }], reply))
}

fn wrap_degrees(angle: f32) -> f32 {
    let mut angle = angle % 360.0;
    if angle >= 180.0 {
        angle -= 360.0;
    }
    if angle < -180.0 {
        angle += 360.0;
    }
    angle
}

fn give(args: &[&str], ctx: &Context) -> Step<(Vec<Change>, Reply)> {
    let (Some(target), Some(item)) = (args.first(), args.get(1)) else {
        return Err(usage("commands.give.usage"));
    };
    let target = player(target, ctx)?;
    let id = chat_item::item_id(item)
        .ok_or_else(|| fail("commands.give.item.notFound", vec![text(item)]))?;
    let count = match args.get(2) {
        Some(word) => int(word, 1, 64)?,
        None => 1,
    };
    let damage = match args.get(3) {
        Some(word) => int(word, i32::from(i16::MIN), i32::from(i16::MAX))?,
        None => 0,
    };
    if args.len() > 4 {
        return Err(fail(
            "commands.give.tagError",
            vec![text("data tags are not supported yet")],
        ));
    }
    let stack = ItemStack::new(id, count as u8, damage as i16);
    let reply = ok(
        "commands.give.success",
        vec![Arg::Item(stack.clone()), text(count), text(target)],
    );
    Ok((vec![Change::Give(stack)], reply))
}

fn weather(args: &[&str]) -> Step<(Vec<Change>, Reply)> {
    let Some(kind) = args.first() else {
        return Err(usage("commands.weather.usage"));
    };
    if let Some(seconds) = args.get(1) {
        int(seconds, 1, MAX_EFFECT_SECONDS)?;
    }
    let (weather, key) = match *kind {
        "clear" => (Weather::Clear, "commands.weather.clear"),
        "rain" => (Weather::Rain, "commands.weather.rain"),
        "thunder" => (Weather::Thunder, "commands.weather.thunder"),
        _ => return Err(usage("commands.weather.usage")),
    };
    Ok((vec![Change::Weather(weather)], ok(key, Vec::new())))
}

fn difficulty(args: &[&str]) -> Step<(Vec<Change>, Reply)> {
    let Some(word) = args.first() else {
        return Err(usage("commands.difficulty.usage"));
    };
    let difficulty = match *word {
        "peaceful" | "p" => Difficulty::Peaceful,
        "easy" | "e" => Difficulty::Easy,
        "normal" | "n" => Difficulty::Normal,
        "hard" | "h" => Difficulty::Hard,
        number => Difficulty::from_id(int(number, 0, 3)? as u8).unwrap_or_default(),
    };
    let name = match difficulty {
        Difficulty::Peaceful => "options.difficulty.peaceful",
        Difficulty::Easy => "options.difficulty.easy",
        Difficulty::Normal => "options.difficulty.normal",
        Difficulty::Hard => "options.difficulty.hard",
    };
    Ok((
        vec![Change::Difficulty(difficulty)],
        ok("commands.difficulty.success", vec![Arg::Key(name)]),
    ))
}

fn kill(args: &[&str], ctx: &Context) -> Step<(Vec<Change>, Reply)> {
    let target = match args.first() {
        Some(word) => player(word, ctx)?,
        None => sender(ctx)?,
    };
    Ok((
        vec![Change::Kill],
        ok("commands.kill.successful", vec![text(target)]),
    ))
}

pub(crate) fn effect_registry_name(id: u8) -> Option<&'static str> {
    EFFECTS.get(usize::from(id).checked_sub(1)?).copied()
}

fn effect_id(word: &str) -> Step<u8> {
    let name = word.strip_prefix(NAMESPACE).unwrap_or(word);
    if let Some(index) = EFFECTS.iter().position(|known| *known == name) {
        return Ok(index as u8 + 1);
    }
    let id = int(word, 1, i32::MAX)?;
    u8::try_from(id)
        .ok()
        .filter(|id| usize::from(*id) <= EFFECTS.len())
        .ok_or_else(|| fail("commands.effect.notFound", vec![text(id)]))
}

fn effect(args: &[&str], ctx: &Context) -> Step<(Vec<Change>, Reply)> {
    let (Some(target), Some(kind)) = (args.first(), args.get(1)) else {
        return Err(usage("commands.effect.usage"));
    };
    let target = player(target, ctx)?;
    if *kind == "clear" {
        if ctx.effects.is_empty() {
            return Err(fail(
                "commands.effect.failure.notActive.all",
                vec![text(target)],
            ));
        }
        return Ok((
            vec![Change::ClearEffects],
            ok("commands.effect.success.removed.all", vec![text(target)]),
        ));
    }
    let id = effect_id(kind)?;
    let instant = matches!(id, INSTANT_HEALTH | INSTANT_DAMAGE);
    let (seconds, ticks) = match args.get(2) {
        Some(word) => {
            let seconds = int(word, 0, MAX_EFFECT_SECONDS)?;
            (seconds, if instant { seconds } else { seconds * 20 })
        }
        None if instant => (EFFECT_TICKS / 20, 1),
        None => (EFFECT_TICKS / 20, EFFECT_TICKS),
    };
    let amplifier = match args.get(3) {
        Some(word) => int(word, 0, 255)?,
        None => 0,
    };
    if let Some(word) = args.get(4) {
        boolean(word)?;
    }
    let name = Arg::Key(effect_name_key(id));
    if ticks == 0 {
        if !ctx.effects.contains(&id) {
            return Err(fail(
                "commands.effect.failure.notActive",
                vec![name, text(target)],
            ));
        }
        return Ok((
            vec![Change::RemoveEffect(id)],
            ok("commands.effect.success.removed", vec![name, text(target)]),
        ));
    }
    let change = match id {
        INSTANT_HEALTH => Change::Heal(4i32.wrapping_shl(amplifier as u32).max(0) as f32),
        INSTANT_DAMAGE => Change::Harm(6i32.wrapping_shl(amplifier as u32) as f32),
        _ => Change::Effect {
            id,
            ticks,
            amplifier: amplifier as u8 as i8,
        },
    };
    let reply = ok(
        "commands.effect.success",
        vec![name, text(id), text(amplifier), text(target), text(seconds)],
    );
    Ok((vec![change], reply))
}

fn experience(args: &[&str], ctx: &Context) -> Step<(Vec<Change>, Reply)> {
    let Some(word) = args.first() else {
        return Err(usage("commands.xp.usage"));
    };
    let levels = word.ends_with(['l', 'L']);
    let number = if levels {
        &word[..word.len() - 1]
    } else {
        word
    };
    let amount = int(number, i32::MIN, i32::MAX)?;
    let target = match args.get(1) {
        Some(word) => player(word, ctx)?,
        None => sender(ctx)?,
    };
    if levels {
        let reply = if amount < 0 {
            ok(
                "commands.xp.success.negative.levels",
                vec![text(amount.unsigned_abs()), text(target)],
            )
        } else {
            ok(
                "commands.xp.success.levels",
                vec![text(amount), text(target)],
            )
        };
        return Ok((vec![Change::Levels(amount)], reply));
    }
    if amount < 0 {
        return Err(fail("commands.xp.failure.widthdrawXp", Vec::new()));
    }
    Ok((
        vec![Change::Experience(amount)],
        ok("commands.xp.success", vec![text(amount), text(target)]),
    ))
}

fn rule(rules: &GameRules, name: &str) -> Option<bool> {
    match name {
        "doDaylightCycle" => Some(rules.daylight_cycle),
        "doMobSpawning" => Some(rules.mob_spawning),
        "keepInventory" => Some(rules.keep_inventory),
        _ => None,
    }
}

fn nice_list(words: &[&str]) -> String {
    match words {
        [] => String::new(),
        [only] => (*only).to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

fn gamerule(args: &[&str], ctx: &Context) -> Step<(Vec<Change>, Reply)> {
    let Some(name) = args.first() else {
        return Ok((Vec::new(), Reply::Plain(nice_list(&RULES))));
    };
    let Some(current) = rule(&ctx.rules, name) else {
        return Err(fail("commands.gamerule.norule", vec![text(name)]));
    };
    let Some(word) = args.get(1) else {
        return Ok((Vec::new(), Reply::Plain(format!("{name} = {current}"))));
    };
    let value = boolean(word)?;
    let mut rules = ctx.rules;
    match *name {
        "doDaylightCycle" => rules.daylight_cycle = value,
        "doMobSpawning" => rules.mob_spawning = value,
        _ => rules.keep_inventory = value,
    }
    Ok((
        vec![Change::Rules(rules)],
        ok("commands.gamerule.success", vec![text(name), text(value)]),
    ))
}

pub fn complete(line: &str, ctx: &Context) -> Vec<String> {
    let Some(body) = line.strip_prefix('/') else {
        return Vec::new();
    };
    let words: Vec<&str> = body.split(' ').collect();
    let last = words.last().copied().unwrap_or_default();
    if words.len() == 1 {
        return COMMANDS
            .iter()
            .filter(|name| usable(name, ctx) && name.starts_with(&last.to_ascii_lowercase()))
            .map(|name| format!("/{name}"))
            .collect();
    }
    let name = words[0].to_ascii_lowercase();
    if !COMMANDS.contains(&name.as_str()) || !usable(&name, ctx) {
        return Vec::new();
    }
    let index = words.len() - 2;
    let you = [ctx.player];
    let options: Vec<String> = match (name.as_str(), index) {
        ("gamemode", 0) => owned(&["survival", "creative"]),
        ("time", 0) => owned(&["set", "add", "query"]),
        ("time", 1) if words[1] == "set" => owned(&["day", "night"]),
        ("time", 1) if words[1] == "query" => owned(&["daytime", "gametime"]),
        ("weather", 0) => owned(&["clear", "rain", "thunder"]),
        ("difficulty", 0) => owned(&["peaceful", "easy", "normal", "hard"]),
        ("give", 1) => chat_item::item_names()
            .map(|name| format!("{NAMESPACE}{name}"))
            .collect(),
        ("effect", 1) => std::iter::once("clear".to_string())
            .chain(EFFECTS.iter().map(|name| format!("{NAMESPACE}{name}")))
            .collect(),
        ("effect", 4) | ("gamerule", 1) => owned(&["true", "false"]),
        ("gamerule", 0) => owned(&RULES),
        ("gamemode", 1) | ("tp", 0 | 1) | ("give", 0) | ("kill", 0) | ("effect", 0) | ("xp", 1) => {
            owned(&you)
        }
        _ => Vec::new(),
    };
    options
        .into_iter()
        .filter(|option| {
            let lower = option.to_ascii_lowercase();
            let last = last.to_ascii_lowercase();
            lower.starts_with(&last)
                || lower
                    .strip_prefix(NAMESPACE)
                    .is_some_and(|path| path.starts_with(&last))
        })
        .collect()
}

fn owned(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_string()).collect()
}

pub fn render(reply: &Reply, lang: &Translations) -> Vec<Span> {
    chat::parse(&message(reply, lang).to_string(), lang)
}

/// What a command block keeps as its last output: the answer behind the time of day.
pub fn block_output(reply: &Reply, lang: &Translations, time: &str) -> String {
    json!({ "text": format!("[{time}] "), "extra": [message(reply, lang)] }).to_string()
}

fn message(reply: &Reply, lang: &Translations) -> Value {
    match reply {
        Reply::Plain(line) => json!({ "text": line }),
        Reply::Translated { key, args, error } => {
            let with: Vec<Value> = args
                .iter()
                .map(|arg| match arg {
                    Arg::Text(line) => json!({ "text": line }),
                    Arg::Key(key) => json!({ "translate": key }),
                    Arg::Item(stack) => json!({ "text": tooltip::display_name(stack, lang) }),
                })
                .collect();
            let mut value = json!({ "translate": key, "with": with });
            if *error {
                value["color"] = json!("red");
            }
            value
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LANG: &str = "\
commands.generic.notFound=Unknown command. Try /help for a list of commands
commands.generic.permission=You do not have permission to use this command
commands.generic.usage=Usage: %s
commands.generic.num.invalid='%s' is not a valid number
commands.generic.num.tooBig=The number you have entered (%d) is too big, it must be at most %d
commands.generic.player.notFound=That player cannot be found
commands.gamemode.usage=/gamemode <mode> [player]
commands.gamemode.success.self=Set own game mode to %s
gameMode.creative=Creative Mode
commands.time.set=Set the time to %s
commands.tp.success.coordinates=Teleported %s to %s, %s, %s
commands.give.success=Given %s * %s to %s
commands.effect.success=Given %1$s (ID %2$s) * %3$s to %4$s for %5$s seconds
potion.moveSpeed=Speed
commands.difficulty.success=Set game difficulty to %s
options.difficulty.hard=Hard
commands.seed.success=Seed: %s
tile.stone.stone.name=Stone
tile.stone.name=Stone
";

    fn ctx(cheats: bool) -> Context<'static> {
        Context {
            player: "Steve",
            position: [10.25, 64.0, -3.75],
            rotation: [90.0, 10.0],
            seed: -1234,
            cheats,
            ticks: 25_000,
            rules: GameRules::default(),
            effects: &[1],
            from_block: false,
        }
    }

    fn shown(line: &str, cheats: bool) -> (Vec<Change>, String) {
        let run = run(line, &ctx(cheats));
        let lang = Translations::parse(LANG);
        (run.changes, chat::plain(&render(&run.reply, &lang)))
    }

    #[test]
    fn commands_need_cheats_except_seed() {
        assert_eq!(
            shown("/gamemode 1", false),
            (
                Vec::new(),
                "You do not have permission to use this command".into()
            )
        );
        assert_eq!(shown("/seed", false).1, "Seed: -1234");
        assert_eq!(
            shown("/nope", true).1,
            "Unknown command. Try /help for a list of commands"
        );
    }

    #[test]
    fn gamemode_accepts_names_letters_and_numbers() {
        for line in ["/gamemode creative", "/gamemode c", "/gamemode 1 Steve"] {
            assert_eq!(
                shown(line, true),
                (
                    vec![Change::GameMode(GameMode::Creative)],
                    "Set own game mode to Creative Mode".into()
                )
            );
        }
        assert_eq!(
            shown("/gamemode", true).1,
            "Usage: /gamemode <mode> [player]"
        );
        assert_eq!(
            shown("/gamemode 0 Alex", true).1,
            "That player cannot be found"
        );
        assert_eq!(
            shown("/gamemode 9", true).1,
            "The number you have entered (9) is too big, it must be at most 3"
        );
    }

    #[test]
    fn time_set_add_and_query() {
        assert_eq!(
            shown("/time set night", true),
            (
                vec![Change::SetTime(13_000)],
                "Set the time to 13000".into()
            )
        );
        assert_eq!(shown("/time add 50", true).0, [Change::AddTime(50)]);
        let run = run("/time query daytime", &ctx(true));
        assert_eq!(
            run.reply,
            ok("commands.time.query", vec![Arg::Text("1000".into())])
        );
        assert_eq!(
            shown("/time set soon", true).1,
            "'soon' is not a valid number"
        );
    }

    #[test]
    fn teleport_centers_whole_blocks_and_adds_relative_offsets() {
        assert_eq!(
            shown("/tp 100 70 ~2", true),
            (
                vec![Change::Teleport {
                    position: [100.5, 70.0, -1.75],
                    rotation: [90.0, 10.0],
                }],
                "Teleported Steve to 100.5, 70.0, -1.75".into()
            )
        );
        assert_eq!(
            run("/tp Steve ~ ~1 5.0 ~180 -120", &ctx(true)).changes,
            [Change::Teleport {
                position: [10.25, 65.0, 5.0],
                rotation: [-90.0, -90.0],
            }]
        );
        assert_eq!(run("/tp 40000000 64 0", &ctx(true)).changes, Vec::new());
        assert!(run("/tp 1 2", &ctx(true)).changes.is_empty());
    }

    #[test]
    fn give_finds_items_by_name_and_id() {
        let (changes, reply) = shown("/give Steve minecraft:stone 5", true);
        assert_eq!(changes, [Change::Give(ItemStack::new(1, 5, 0))]);
        assert_eq!(reply, "Given Stone * 5 to Steve");
        assert_eq!(
            shown("/give @p 276", true).0,
            [Change::Give(ItemStack::new(276, 1, 0))]
        );
        assert!(shown("/give Steve stone 65", true).0.is_empty());
        let run = run("/give Steve dirtt", &ctx(true));
        assert_eq!(
            run.reply,
            fail(
                "commands.give.item.notFound",
                vec![Arg::Text("dirtt".into())]
            )
        );
    }

    #[test]
    fn weather_difficulty_kill_and_xp() {
        assert_eq!(
            shown("/weather thunder 60", true).0,
            [Change::Weather(Weather::Thunder)]
        );
        assert_eq!(
            shown("/difficulty h", true),
            (
                vec![Change::Difficulty(Difficulty::Hard)],
                "Set game difficulty to Hard".into()
            )
        );
        assert_eq!(shown("/kill", true).0, [Change::Kill]);
        assert_eq!(shown("/xp 30", true).0, [Change::Experience(30)]);
        assert_eq!(shown("/xp -5L Steve", true).0, [Change::Levels(-5)]);
        assert!(shown("/xp -5", true).0.is_empty());
    }

    #[test]
    fn effects_are_given_removed_and_cleared() {
        assert_eq!(
            shown("/effect Steve speed 10 1", true),
            (
                vec![Change::Effect {
                    id: 1,
                    ticks: 200,
                    amplifier: 1,
                }],
                "Given Speed (ID 1) * 1 to Steve for 10 seconds".into()
            )
        );
        assert_eq!(
            shown("/effect Steve minecraft:speed 0", true).0,
            [Change::RemoveEffect(1)]
        );
        assert!(shown("/effect Steve 3 0", true).0.is_empty());
        assert_eq!(shown("/effect Steve clear", true).0, [Change::ClearEffects]);
        assert_eq!(
            shown("/effect Steve instant_health", true).0,
            [Change::Heal(4.0)]
        );
        assert_eq!(shown("/effect Steve 7 1 2", true).0, [Change::Harm(24.0)]);
        let run = run("/effect Steve 24", &ctx(true));
        assert_eq!(
            run.reply,
            fail("commands.effect.notFound", vec![Arg::Text("24".into())])
        );
    }

    #[test]
    fn gamerules_list_query_and_set() {
        assert_eq!(
            run("/gamerule", &ctx(true)).reply,
            Reply::Plain("doDaylightCycle, doMobSpawning and keepInventory".into())
        );
        assert_eq!(
            run("/gamerule keepInventory", &ctx(true)).reply,
            Reply::Plain("keepInventory = false".into())
        );
        assert_eq!(
            run("/gamerule doDaylightCycle false", &ctx(true)).changes,
            [Change::Rules(GameRules {
                daylight_cycle: false,
                ..GameRules::default()
            })]
        );
        assert!(
            run("/gamerule keepinventory true", &ctx(true))
                .changes
                .is_empty()
        );
        assert!(
            run("/gamerule keepInventory yes", &ctx(true))
                .changes
                .is_empty()
        );
    }

    #[test]
    fn tab_completion_offers_commands_and_arguments() {
        let on = ctx(true);
        assert_eq!(complete("/g", &on), ["/gamemode", "/gamerule", "/give"]);
        assert_eq!(complete("/s", &ctx(false)), ["/seed"]);
        assert!(complete("/g", &ctx(false)).is_empty());
        assert_eq!(complete("/time set n", &on), ["night"]);
        assert_eq!(complete("/gamerule k", &on), ["keepInventory"]);
        assert_eq!(complete("/tp st", &on), ["Steve"]);
        assert_eq!(
            complete("/give Steve diamond_sw", &on),
            ["minecraft:diamond_sword"]
        );
        assert_eq!(
            complete("/effect Steve minecraft:night", &on),
            ["minecraft:night_vision"]
        );
        assert!(complete("hello", &on).is_empty());
    }

    #[test]
    fn a_command_block_has_to_name_the_player() {
        // The answers of the real client to `600_run` to `620_run`.
        for line in ["gamemode 1", "kill", "xp 5", "tp 0 4 0", "tp ~ ~ ~"] {
            let run = run_from_block(line, &ctx(false));
            assert_eq!(
                run.reply,
                fail(NAME_A_PLAYER, Vec::new()),
                "{line} in a block"
            );
            assert!(run.changes.is_empty());
        }
        for line in [
            "gamemode 1 @p",
            "kill @p",
            "xp 5 @p",
            "tp @p ~ ~ ~",
            "/time set 6000",
        ] {
            let run = run_from_block(line, &ctx(false));
            assert_eq!(run.changes.len(), 1, "{line}");
        }
        let run = run_from_block("gamemode 1 @p", &ctx(false));
        let args = vec![text("Steve"), Arg::Key("gameMode.creative")];
        assert_eq!(run.reply, ok("commands.gamemode.success.other", args));
    }

    #[test]
    fn a_command_block_keeps_the_answer_behind_the_time_of_day() {
        let lang = Translations::parse(LANG);
        let shown = |line: &str| {
            let reply = run_from_block(line, &ctx(false)).reply;
            chat::parse(&block_output(&reply, &lang, "12:03:12"), &lang)
        };
        let error = shown("nothing here");
        assert_eq!(
            chat::plain(&error),
            "[12:03:12] Unknown command. Try /help for a list of commands"
        );
        assert_ne!(error[0].color, error[1].color, "only the answer is red");
        assert_eq!(
            chat::plain(&shown("gamemode 1")),
            format!("[12:03:12] {NAME_A_PLAYER}")
        );
    }

    #[test]
    fn whole_numbers_print_like_java_doubles() {
        assert_eq!(java_double(64.0), "64.0");
        assert_eq!(java_double(-0.5), "-0.5");
        assert_eq!(java_double(100.5), "100.5");
    }
}
