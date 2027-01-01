//! Writes down what happens to the blocks of a box in the words of the recorder (`BlockLog.java`, format in
//! `tools/oracle-1211/README.md`), so that a test can hold our lines against the recorded ones.

use crate::v774::chests::BlockKey;

#[derive(Debug)]
struct Frame {
    text: String,
    /// Where it stands in the log, once something inside it was worth a line.
    line: Option<usize>,
}

#[derive(Debug, Default)]
pub(in crate::v774) struct Log {
    /// The lowest and the highest corner; nothing is written without.
    area: Option<[[i32; 3]; 2]>,
    /// Also the updates that change nothing.
    updates: bool,
    tick: u32,
    written_tick: Option<u32>,
    frames: Vec<Frame>,
    lines: Vec<String>,
}

impl Log {
    pub(in crate::v774) fn start(&mut self, area: [[i32; 3]; 2], updates: bool) {
        *self = Self {
            area: Some(area),
            updates,
            ..Self::default()
        };
    }

    pub(in crate::v774) fn take(&mut self) -> Vec<String> {
        assert!(self.frames.is_empty(), "still open: {:?}", self.frames);
        self.area = None;
        std::mem::take(&mut self.lines)
    }

    fn inside(&self, (x, y, z): BlockKey) -> bool {
        self.area.is_some_and(|[low, high]| {
            let at = [x, y, z];
            (0..3).all(|axis| (low[axis]..=high[axis]).contains(&at[axis]))
        })
    }

    pub(in crate::v774) fn tick_starts(&mut self) {
        self.tick += 1;
        self.part("tick");
    }

    /// A part of the tick, such as `entity falling_block`. Like everything that is opened it needs its `close`.
    pub(in crate::v774) fn part(&mut self, text: &str) {
        self.open(text.into(), false);
    }

    pub(in crate::v774) fn command(&mut self, command: &str) {
        self.open(format!("command {command}"), true);
    }

    /// Before the block is changed. `old` and `new` are the names of the states.
    pub(in crate::v774) fn set(&mut self, at: BlockKey, old: &str, new: &str, flags: u16) {
        let (x, y, z) = at;
        let (old, new) = (plain(old), plain(new));
        if old == new {
            self.open(format!("same {x} {y} {z} {new} {flags}"), false);
        } else {
            let inside = self.inside(at);
            self.open(format!("set {x} {y} {z} {old} {new} {flags}"), inside);
        }
    }

    /// `run`, `run_fluid`, `random` or `event`, with what comes behind the place.
    pub(in crate::v774) fn run(&mut self, kind: &str, at: BlockKey, rest: &str) {
        let (x, y, z) = at;
        let inside = self.inside(at);
        self.open(format!("{kind} {x} {y} {z} {}", plain(rest)), inside);
    }

    /// `update` with the block it comes from, or `shape` with the side.
    pub(in crate::v774) fn told(&mut self, kind: &str, at: BlockKey, rest: &str) {
        let (x, y, z) = at;
        let now = self.updates && self.inside(at);
        self.open(format!("{kind} {x} {y} {z} {}", plain(rest)), now);
    }

    /// One line: `ask`, `ask_fluid`, `ask_event`, `spawn` or `level_event`, with what comes behind the place.
    pub(in crate::v774) fn note(&mut self, kind: &str, at: BlockKey, rest: &str) {
        if self.inside(at) {
            let (x, y, z) = at;
            self.write_frames();
            self.add(
                self.frames.len(),
                &format!("{kind} {x} {y} {z} {}", plain(rest)),
            );
        }
    }

    pub(in crate::v774) fn close(&mut self) {
        self.close_with("");
    }

    /// `more` is what came of it: the state a shape update asks for, or `refused`.
    pub(in crate::v774) fn close_with(&mut self, more: &str) {
        let Some(frame) = self.frames.pop() else {
            assert!(self.area.is_none(), "closed twice");
            return;
        };
        if let (Some(line), false) = (frame.line, more.is_empty()) {
            self.lines[line] += &format!(" {}", plain(more));
        }
    }

    fn open(&mut self, text: String, now: bool) {
        if self.area.is_none() {
            return;
        }
        self.frames.push(Frame { text, line: None });
        if now {
            self.write_frames();
        }
    }

    fn write_frames(&mut self) {
        for depth in 0..self.frames.len() {
            if self.frames[depth].line.is_none() {
                let text = self.frames[depth].text.clone();
                self.add(depth, &text);
                self.frames[depth].line = Some(self.lines.len() - 1);
            }
        }
    }

    fn add(&mut self, depth: usize, text: &str) {
        if self.written_tick != Some(self.tick) {
            self.written_tick = Some(self.tick);
            self.lines.push(format!("@{}", self.tick));
        }
        self.lines.push(format!("{depth} {text}"));
    }
}

fn plain(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

#[test]
fn the_log_reads_like_the_recorded_one() {
    let mut log = Log::default();
    log.start([[0, 4, 4], [1, 5, 4]], true);
    log.command("setblock 0 4 4 minecraft:air");
    log.set((0, 4, 4), "minecraft:stone", "minecraft:air", 258);
    log.told("shape", (1, 4, 4), "west");
    log.close_with("minecraft:air");
    log.note("spawn", (1, 4, 4), "item torch 1");
    log.told("shape", (9, 4, 4), "west");
    log.close();
    log.close();
    log.close();
    log.tick_starts();
    log.close();
    log.tick_starts();
    log.part("entity falling_block");
    log.set((9, 4, 4), "minecraft:air", "minecraft:sand", 3);
    log.told("update", (1, 4, 4), "minecraft:air");
    for _ in 0..4 {
        log.close();
    }
    log.tick_starts();
    log.run("run", (0, 4, 4), "minecraft:sand");
    log.close();
    log.close();
    let lines = [
        "@0",
        "0 command setblock 0 4 4 minecraft:air",
        "1 set 0 4 4 stone air 258",
        "2 shape 1 4 4 west air",
        "2 spawn 1 4 4 item torch 1",
        "@2",
        "0 tick",
        "1 entity falling_block",
        "2 set 9 4 4 air sand 3",
        "3 update 1 4 4 air",
        "@3",
        "0 tick",
        "1 run 0 4 4 sand",
    ];
    assert_eq!(log.take(), lines);
}
