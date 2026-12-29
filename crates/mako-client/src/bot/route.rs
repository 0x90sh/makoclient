use std::path::Path;

use anyhow::{Context, Result, bail};
use mako_physics::{Input, Player};

const MAX_TICKS: u64 = 1_000_000;
const MAX_FRAMES: usize = 200_000;
const MOUSE_DEGREES_PER_COUNT: f32 = 0.15;

/// What the pointer or a key does in an open window (1.21.11 only).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WindowAction {
    /// The inventory key: opens the player's own inventory, or closes the window that is open.
    Inventory,
    Close,
    Over(Spot),
    Down(Spot),
    Up(Spot),
    /// A key while the pointer is where the last action left it.
    Key(WindowKey),
}

/// A place in the open window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spot {
    /// The middle of a slot, by its number in the click packets.
    Slot(usize),
    /// The bare panel, in its upper left corner.
    Panel,
    /// Left of the panel.
    Beside,
    /// GUI pixels from the panel's upper left corner.
    At(f32, f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowKey {
    /// 0 to 8.
    Hotbar(u8),
    Offhand,
    Drop,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frame {
    pub input: Input,
    pub yaw: Option<f32>,
    pub pitch: Option<f32>,
    pub turn: f32,
    pub aim: bool,
    pub left_click: bool,
    pub left_held: bool,
    pub right_click: bool,
    pub right_held: bool,
    pub slot: Option<u8>,
    pub chat: Option<String>,
    /// What happens in windows before the tick, in order, with this mouse button (as in the click
    /// packets: 0 left, 1 right, 2 middle, 3 and 4 the side buttons) and Shift held or not.
    pub window: Vec<WindowAction>,
    pub button: u8,
    pub shift: bool,
    /// The debug charts on screen, which only the 1.21.11 bot has: the server's tick times and the
    /// ping.
    pub tps_chart: bool,
    pub ping_chart: bool,
    /// The view turns after the tick, as motion in the frame of the tick does (1.21.11 only).
    pub late: bool,
    /// The Sensitivity option from this tick on, 0 to 1 (1.21.11 only).
    pub sensitivity: Option<f32>,
    /// How many ticks the end poem stays open from now on (1.21.11 only).
    pub poem: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Route {
    frames: Vec<Frame>,
}

struct Block {
    repeat: u64,
    frames: Vec<Frame>,
}

impl Route {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read route {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("invalid route {}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Self> {
        let mut stack = vec![Block {
            repeat: 1,
            frames: Vec::new(),
        }];
        for (index, raw) in text.lines().enumerate() {
            let line = raw.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            parse_line(line, &mut stack).with_context(|| format!("line {}", index + 1))?;
            let total: usize = stack.iter().map(|block| block.frames.len()).sum();
            if total > MAX_FRAMES {
                bail!("route is longer than {MAX_FRAMES} ticks");
            }
        }
        if stack.len() != 1 {
            bail!("'repeat' without a matching 'end'");
        }
        let frames = stack.pop().map(|block| block.frames).unwrap_or_default();
        Ok(Self { frames })
    }

    pub fn len(&self) -> u64 {
        self.frames.len() as u64
    }

    pub fn frame(&self, tick: u64) -> Option<&Frame> {
        self.frames.get(usize::try_from(tick).ok()?)
    }

    /// Whether the route does anything in windows.
    pub fn uses_windows(&self) -> bool {
        self.frames.iter().any(|frame| !frame.window.is_empty())
    }
}

fn parse_line(line: &str, stack: &mut Vec<Block>) -> Result<()> {
    let (head, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let rest = rest.trim();
    match head {
        "chat" => {
            if rest.is_empty() {
                bail!("'chat' needs a message");
            }
            current(stack)?.frames.push(Frame {
                chat: Some(rest.to_owned()),
                ..Frame::default()
            });
        }
        "repeat" => {
            let count: u64 = rest.parse().context("'repeat' needs a count")?;
            if count == 0 || count > MAX_TICKS {
                bail!("'repeat' count must be between 1 and {MAX_TICKS}");
            }
            stack.push(Block {
                repeat: count,
                frames: Vec::new(),
            });
        }
        "end" => {
            if stack.len() < 2 {
                bail!("'end' without 'repeat'");
            }
            let Some(block) = stack.pop() else {
                bail!("'end' without 'repeat'");
            };
            let target = current(stack)?;
            for _ in 0..block.repeat {
                target.frames.extend(block.frames.iter().cloned());
                if target.frames.len() > MAX_FRAMES {
                    bail!("route is longer than {MAX_FRAMES} ticks");
                }
            }
        }
        _ => {
            let ticks: u64 = head
                .parse()
                .with_context(|| format!("unknown command '{head}'"))?;
            if ticks == 0 || ticks > MAX_TICKS {
                bail!("tick count must be between 1 and {MAX_TICKS}");
            }
            let segment = Segment::parse(rest)?;
            let target = current(stack)?;
            for tick in 0..ticks {
                target.frames.push(segment.frame(tick));
            }
        }
    }
    Ok(())
}

fn current(stack: &mut [Block]) -> Result<&mut Block> {
    stack.last_mut().context("empty block stack")
}

#[derive(Default)]
struct Segment {
    input: Input,
    yaw: Option<f32>,
    pitch: Option<f32>,
    turn: f32,
    aim: bool,
    left_click: Option<u64>,
    left_held: bool,
    right_click: Option<u64>,
    right_held: bool,
    slot: Option<u8>,
    window: Vec<WindowAction>,
    button: u8,
    shift: bool,
    tps_chart: bool,
    ping_chart: bool,
    late: bool,
    sensitivity: Option<f32>,
    poem: Option<u32>,
}

impl Segment {
    fn parse(tokens: &str) -> Result<Self> {
        let mut segment = Self::default();
        for token in tokens.split_whitespace() {
            let (key, value) = match token.split_once('=') {
                Some((key, value)) => (key, Some(value)),
                None => (token, None),
            };
            match (key, value) {
                ("forward", None) => segment.input.forward = true,
                ("back", None) => segment.input.back = true,
                ("left", None) => segment.input.left = true,
                ("right", None) => segment.input.right = true,
                ("jump", None) => segment.input.jump = true,
                ("sneak", None) => segment.input.sneak = true,
                ("sprint", None) => segment.input.sprint = true,
                ("lhold", None) => segment.left_held = true,
                ("rhold", None) => segment.right_held = true,
                ("inventory", None) => segment.window.push(WindowAction::Inventory),
                ("close", None) => segment.window.push(WindowAction::Close),
                ("over", Some(v)) => segment.window.push(WindowAction::Over(spot(v)?)),
                ("down", Some(v)) => segment.window.push(WindowAction::Down(spot(v)?)),
                ("up", Some(v)) => segment.window.push(WindowAction::Up(spot(v)?)),
                ("click", Some(v)) => {
                    let at = spot(v)?;
                    segment
                        .window
                        .extend([WindowAction::Down(at), WindowAction::Up(at)]);
                }
                ("key", Some(v)) => segment.window.push(WindowAction::Key(window_key(v)?)),
                ("button", Some(v)) => {
                    segment.button = v.parse().context("button must be 0 to 4")?;
                    if segment.button > 4 {
                        bail!("button must be 0 to 4");
                    }
                }
                ("shift", None) => segment.shift = true,
                ("tps", None) => segment.tps_chart = true,
                ("ping", None) => segment.ping_chart = true,
                ("lclick", period) => segment.left_click = Some(period_of(period)?),
                ("rclick", period) => segment.right_click = Some(period_of(period)?),
                ("yaw", Some(v)) => segment.yaw = Some(number(key, v)?),
                ("pitch", Some(v)) => segment.pitch = Some(number(key, v)?),
                ("turn", Some(v)) => segment.turn = number(key, v)?,
                ("aim", Some("player")) => segment.aim = true,
                ("late", None) => segment.late = true,
                ("sens", Some(v)) => {
                    let sensitivity = number(key, v)?;
                    if !(0.0..=1.0).contains(&sensitivity) {
                        bail!("sens must be 0 to 1");
                    }
                    segment.sensitivity = Some(sensitivity);
                }
                ("poem", Some(v)) => {
                    segment.poem = Some(v.parse().context("poem must be a number of ticks")?);
                }
                ("slot", Some(v)) => {
                    let slot: u8 = v.parse().context("slot must be 0 to 8")?;
                    if slot > 8 {
                        bail!("slot must be 0 to 8");
                    }
                    segment.slot = Some(slot);
                }
                _ => bail!("unknown token '{token}'"),
            }
        }
        Ok(segment)
    }

    fn frame(&self, tick: u64) -> Frame {
        let first = tick == 0;
        let fires = |period: Option<u64>| period.is_some_and(|p| tick.is_multiple_of(p));
        Frame {
            input: self.input,
            yaw: self.yaw.filter(|_| first),
            pitch: self.pitch.filter(|_| first),
            turn: self.turn,
            aim: self.aim,
            left_click: fires(self.left_click),
            left_held: self.left_held,
            right_click: fires(self.right_click),
            right_held: self.right_held,
            slot: self.slot.filter(|_| first),
            chat: None,
            window: if first {
                self.window.clone()
            } else {
                Vec::new()
            },
            button: self.button,
            shift: self.shift,
            tps_chart: self.tps_chart,
            ping_chart: self.ping_chart,
            late: self.late,
            sensitivity: self.sensitivity.filter(|_| first),
            poem: self.poem.filter(|_| first),
        }
    }
}

fn spot(value: &str) -> Result<Spot> {
    Ok(match value {
        "panel" => Spot::Panel,
        "beside" => Spot::Beside,
        _ => match value.split_once(',') {
            Some((x, y)) => Spot::At(number("x", x)?, number("y", y)?),
            None => Spot::Slot(
                value
                    .parse()
                    .context("a place is a slot number, panel, beside or X,Y")?,
            ),
        },
    })
}

fn window_key(value: &str) -> Result<WindowKey> {
    Ok(match value {
        "offhand" => WindowKey::Offhand,
        "drop" => WindowKey::Drop,
        _ => match value.parse() {
            Ok(number @ 1..=9) => WindowKey::Hotbar(number - 1),
            _ => bail!("key must be 1 to 9, offhand or drop"),
        },
    })
}

fn period_of(value: Option<&str>) -> Result<u64> {
    match value {
        None => Ok(MAX_TICKS),
        Some(text) => {
            let period: u64 = text.parse().context("click period must be a number")?;
            if period == 0 {
                bail!("click period must be at least 1");
            }
            Ok(period)
        }
    }
}

fn number(key: &str, value: &str) -> Result<f32> {
    let parsed: f32 = value
        .parse()
        .with_context(|| format!("'{key}' needs a number"))?;
    if !parsed.is_finite() {
        bail!("'{key}' needs a finite number");
    }
    Ok(parsed)
}

fn mouse_scale(sensitivity: f32) -> f32 {
    let base = sensitivity * 0.6 + 0.2;
    base * base * base * 8.0
}

fn wrap_degrees(mut degrees: f32) -> f32 {
    while degrees > 180.0 {
        degrees -= 360.0;
    }
    while degrees < -180.0 {
        degrees += 360.0;
    }
    degrees
}

fn mouse_counts(degrees: f32, sensitivity: f32) -> f64 {
    let step = MOUSE_DEGREES_PER_COUNT * mouse_scale(sensitivity);
    f64::from(degrees / step).round()
}

pub fn steer(player: &mut Player, frame: &Frame, target: Option<[f64; 3]>) {
    let (want_yaw, want_pitch) = match (frame.aim, target) {
        (true, Some(at)) => {
            let eye = player.eye_position();
            let dx = at[0] - eye[0];
            let dy = at[1] - eye[1];
            let dz = at[2] - eye[2];
            let yaw = dz.atan2(dx).to_degrees() as f32 - 90.0;
            let pitch = -(dy.atan2(dx.hypot(dz)).to_degrees() as f32);
            (
                Some(player.yaw + wrap_degrees(yaw - player.yaw)),
                Some(pitch),
            )
        }
        _ => (
            frame
                .yaw
                .map(|yaw| player.yaw + wrap_degrees(yaw - player.yaw)),
            frame.pitch,
        ),
    };
    let mut yaw_delta = frame.turn;
    if let Some(yaw) = want_yaw {
        yaw_delta += yaw - player.yaw;
    }
    let pitch_delta = want_pitch.map_or(0.0, |pitch| pitch - player.pitch);
    if yaw_delta == 0.0 && pitch_delta == 0.0 {
        return;
    }
    let dx = mouse_counts(yaw_delta, player.sensitivity);
    let dy = -mouse_counts(pitch_delta, player.sensitivity);
    player.turn(dx, dy);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_expands_to_one_frame_per_tick() {
        let route = Route::parse("3 forward sprint").unwrap();
        assert_eq!(route.len(), 3);
        let frame = route.frame(2).unwrap();
        assert!(frame.input.forward && frame.input.sprint && !frame.input.jump);
        assert!(route.frame(3).is_none());
    }

    #[test]
    fn repeat_blocks_expand_and_nest() {
        let route = Route::parse("repeat 2\n1 jump\nrepeat 2\n1 sneak\nend\nend\n").unwrap();
        assert_eq!(route.len(), 6);
        assert!(route.frame(0).unwrap().input.jump);
        assert!(route.frame(1).unwrap().input.sneak);
        assert!(route.frame(3).unwrap().input.jump);
    }

    #[test]
    fn clicks_fire_on_their_period_and_look_targets_on_the_first_tick() {
        let route = Route::parse("5 lclick=2 yaw=90 pitch=10 slot=3").unwrap();
        let clicks: Vec<bool> = (0..5).map(|t| route.frame(t).unwrap().left_click).collect();
        assert_eq!(clicks, vec![true, false, true, false, true]);
        assert_eq!(route.frame(0).unwrap().yaw, Some(90.0));
        assert_eq!(route.frame(1).unwrap().yaw, None);
        assert_eq!(route.frame(0).unwrap().slot, Some(3));
        assert_eq!(route.frame(1).unwrap().slot, None);
    }

    #[test]
    fn bare_click_fires_once() {
        let route = Route::parse("4 rclick").unwrap();
        let clicks: Vec<bool> = (0..4)
            .map(|t| route.frame(t).unwrap().right_click)
            .collect();
        assert_eq!(clicks, vec![true, false, false, false]);
    }

    #[test]
    fn chat_lines_take_one_tick_and_keep_the_text() {
        let route = Route::parse("chat /tp Bot 1 2 3 # comment\n2 sneak\n").unwrap();
        assert_eq!(route.len(), 3);
        assert_eq!(
            route.frame(0).unwrap().chat.as_deref(),
            Some("/tp Bot 1 2 3")
        );
        assert!(route.frame(1).unwrap().chat.is_none());
    }

    #[test]
    fn window_words_keep_their_order_and_happen_once() {
        let route =
            Route::parse("3 forward down=36 over=panel up=-4,12.5 button=1 shift\n1 click=beside")
                .unwrap();
        let first = route.frame(0).unwrap();
        assert_eq!(
            first.window,
            [
                WindowAction::Down(Spot::Slot(36)),
                WindowAction::Over(Spot::Panel),
                WindowAction::Up(Spot::At(-4.0, 12.5)),
            ]
        );
        assert!(first.shift && first.button == 1 && first.input.forward);
        assert!(route.frame(1).unwrap().window.is_empty());
        assert_eq!(
            route.frame(3).unwrap().window,
            [
                WindowAction::Down(Spot::Beside),
                WindowAction::Up(Spot::Beside)
            ]
        );
        assert!(route.uses_windows());
        let keys = Route::parse("1 inventory over=9 key=9 key=offhand key=drop close").unwrap();
        assert_eq!(
            keys.frame(0).unwrap().window[2],
            WindowAction::Key(WindowKey::Hotbar(8))
        );
        assert!(!Route::parse("3 forward slot=1").unwrap().uses_windows());
        for bad in [
            "down",
            "down=-1",
            "up=side",
            "key=0",
            "button=5",
            "over=1,nan",
        ] {
            assert!(Route::parse(&format!("1 {bad}")).is_err(), "{bad}");
        }
    }

    #[test]
    fn charts_stay_open_for_their_segment() {
        let route = Route::parse("2 forward ping tps\n2 ping\n1 forward").unwrap();
        let charts: Vec<_> = (0..5)
            .filter_map(|t| route.frame(t))
            .map(|frame| (frame.tps_chart, frame.ping_chart))
            .collect();
        let both = (true, true);
        let ping = (false, true);
        assert_eq!(charts, [both, both, ping, ping, (false, false)]);
        assert!(Route::parse("2 ping=1").is_err());
    }

    #[test]
    fn the_length_of_the_poem_is_set_once() {
        let route = Route::parse("2 forward poem=60").unwrap();
        assert_eq!(route.frame(0).unwrap().poem, Some(60));
        assert_eq!(route.frame(1).unwrap().poem, None);
    }

    #[test]
    fn bad_routes_are_rejected() {
        assert!(Route::parse("0 forward").is_err());
        assert!(Route::parse("5 fly").is_err());
        assert!(Route::parse("repeat 3\n1 jump").is_err());
        assert!(Route::parse("end").is_err());
        assert!(Route::parse("2 slot=9").is_err());
        assert!(Route::parse("2 yaw=nan").is_err());
        assert!(Route::parse("2 sens=1.5").is_err());
        assert!(Route::parse("2 poem").is_err());
        assert!(Route::parse("2 poem=-1").is_err());
        assert!(Route::parse("jump").is_err());
    }

    #[test]
    fn aiming_turns_toward_the_target_in_mouse_steps() {
        let mut player = Player::new(0.0, 64.0, 0.0, 0.0, 0.0);
        let frame = Frame {
            aim: true,
            ..Frame::default()
        };
        steer(&mut player, &frame, Some([-3.0, 64.0 + 1.62, 0.0]));
        assert!((player.yaw - 90.0).abs() < 1.0, "{}", player.yaw);
        assert!(player.pitch.abs() < 1.0, "{}", player.pitch);
        steer(&mut player, &frame, Some([3.0, 64.0 + 1.62, 0.0]));
        assert!((player.yaw + 90.0).abs() < 1.0, "{}", player.yaw);
    }

    #[test]
    fn absolute_yaw_takes_the_short_way_round() {
        let mut player = Player::new(0.0, 64.0, 0.0, 350.0, 0.0);
        let frame = Frame {
            yaw: Some(10.0),
            ..Frame::default()
        };
        steer(&mut player, &frame, None);
        assert!((player.yaw - 370.0).abs() < 1.0, "{}", player.yaw);
    }
}
