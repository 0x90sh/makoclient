//! What a right click changes in the world before the server answers, as the real client shows it in
//! the tick of the click (`1.21.11-block-use-probe`, `1.21.11-click-cases`, `1.21.11-click-cakes`).

use mako_world_v774::{AIR, BlockRegistry, BlockState};

use crate::clicks::{Click, click};
use crate::placement::wire_is_alone;

const MOST_BITES: u8 = 6;
const FULL_COMPOSTER: &str = "8";
const LONGEST_DELAY: u8 = 4;
/// Vines and kelp that shears stop from growing.
const CUT_AGE: &str = "25";
/// A click above this height puts the candle on a cake out, one below it eats the cake.
const CAKE_TOP: f64 = 0.5;
/// The horizontal directions by quarter turns of the yaw.
const FACINGS: [&str; 4] = ["south", "west", "north", "east"];

type Cell = (BlockState, [i32; 3]);

#[derive(Debug, Clone, Copy)]
pub struct BlockClick<'a> {
    /// `None` for the empty hand.
    pub item: Option<&'a str>,
    pub yaw: f32,
    /// How high in its cell the block was hit.
    pub height: f64,
    pub hungry: bool,
    /// Sneaking with something in a hand: only the item acts, not the block.
    pub item_only: bool,
}

/// What a click changes at once.
#[derive(Debug, Default)]
pub struct ClickChanges {
    /// Placed blocks are not among them.
    pub cells: Vec<Cell>,
    pub held: HeldAfter,
}

/// What the click leaves of the held stack (`1.21.11-click-spends`).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum HeldAfter {
    #[default]
    Same,
    /// One less, except in Creative Mode.
    OneLess,
    /// One bottle less in Creative Mode too; the last one is full of honey.
    HoneyBottle,
}

/// What a click on the block at `at` changes.
pub fn click_changes(
    registry: &BlockRegistry,
    mut block_at: impl FnMut([i32; 3]) -> Option<BlockState>,
    at: [i32; 3],
    how: BlockClick<'_>,
) -> ClickChanges {
    let clicked = Clicked::new(registry, &mut block_at, at, how);
    let Some(mut clicked) = clicked else {
        return ClickChanges::default();
    };
    let taken = if how.item_only {
        Answer::Left
    } else {
        clicked.by_block()
    };
    let (answer, held) = match taken {
        Answer::Taken(new) => (new, new.map_or(HeldAfter::Same, |new| clicked.fills(new))),
        Answer::Left if how.item_only || clicked.is_statue() || !clicked.reacts() => {
            match clicked.by_item() {
                None if !how.item_only && clicked.is_statue() => (clicked.posed(), HeldAfter::Same),
                new if matches!(clicked.item, "honeycomb" | "fire_charge") => {
                    (new, HeldAfter::OneLess)
                }
                new => (new, HeldAfter::Same),
            }
        }
        Answer::Left => (None, HeldAfter::Same),
    };
    let Some(new) = answer.filter(|new| *new != clicked.state) else {
        return ClickChanges::default();
    };
    let mut cells = vec![(new, at)];
    cells.extend(clicked.other_half(new));
    ClickChanges { cells, held }
}

/// What the block itself does with the click.
enum Answer {
    Taken(Option<BlockState>),
    /// Nothing: the item may do something.
    Left,
}

struct Clicked<'a, F> {
    registry: &'a BlockRegistry,
    block_at: &'a mut F,
    at: [i32; 3],
    how: BlockClick<'a>,
    state: BlockState,
    name: &'a str,
    /// The name of the item without its namespace.
    item: &'a str,
}

impl<'a, F: FnMut([i32; 3]) -> Option<BlockState>> Clicked<'a, F> {
    fn new(
        registry: &'a BlockRegistry,
        block_at: &'a mut F,
        at: [i32; 3],
        how: BlockClick<'a>,
    ) -> Option<Self> {
        let state = block_at(at)?;
        let item = how.item.unwrap_or("");
        Some(Self {
            registry,
            state,
            name: registry.short_name(state)?,
            block_at,
            at,
            how,
            item: item.strip_prefix("minecraft:").unwrap_or(item),
        })
    }

    fn is(&self, key: &str, value: &str) -> bool {
        self.registry.property(self.state, key) == Some(value)
    }

    fn number(&self, key: &str) -> Option<u8> {
        self.registry.property(self.state, key)?.parse().ok()
    }

    fn with(&self, key: &str, value: &str) -> Option<BlockState> {
        self.registry.with_property(self.state, key, value)
    }

    fn toggled(&self, key: &str) -> Option<BlockState> {
        self.with(
            key,
            if self.is(key, "true") {
                "false"
            } else {
                "true"
            },
        )
    }

    fn block(&self, short_name: &str) -> Option<BlockState> {
        self.registry
            .default_state(&format!("minecraft:{short_name}"))
    }

    /// This block turned into another one of the same shape.
    fn turned_into(&self, short_name: &str) -> Option<BlockState> {
        let state = self.registry.state_name(self.state)?;
        let properties = state.find('[').map_or("", |from| &state[from..]);
        self.registry
            .state_by_name(&format!("minecraft:{short_name}{properties}"))
    }

    fn is_statue(&self) -> bool {
        self.name.ends_with("copper_golem_statue")
    }

    /// The block answers whatever is held.
    fn reacts(&self) -> bool {
        click(self.registry, self.state, Some("stick")).is_some()
    }

    fn is_taken(&self) -> bool {
        click(self.registry, self.state, self.how.item) == Some(Click::Swing)
    }

    /// What is left of the item that the block took to become `new`.
    fn fills(&self, new: BlockState) -> HeldAfter {
        let name = |state| self.registry.short_name(state).unwrap_or("");
        match self.name {
            "flower_pot" | "respawn_anchor" => HeldAfter::OneLess,
            "beehive" | "bee_nest" => HeldAfter::HoneyBottle,
            "cake" if name(new).ends_with("candle_cake") => HeldAfter::OneLess,
            _ => HeldAfter::Same,
        }
    }

    fn by_block(&mut self) -> Answer {
        let name = self.name;
        if name == "cake" {
            return self.on_cake();
        }
        if name.ends_with("candle_cake") {
            return self.on_candle_cake();
        }
        if name == "redstone_wire" {
            return Answer::Taken(self.on_wire());
        }
        if !self.is_taken() {
            return Answer::Left;
        }
        let new = if name.ends_with("_door") || name.ends_with("_trapdoor") {
            self.toggled("open")
        } else if name.ends_with("_fence_gate") {
            self.on_gate()
        } else if name.ends_with("_button") {
            self.with("powered", "true")
        } else if name.ends_with("candle") && self.item.is_empty() {
            self.with("lit", "false")
        } else if name.starts_with("potted_") {
            self.block("flower_pot")
        } else {
            match (name, self.item) {
                ("repeater", _) => {
                    let delay = self.number("delay").unwrap_or(1) % LONGEST_DELAY + 1;
                    self.with("delay", &delay.to_string())
                }
                ("comparator", _) if self.is("mode", "compare") => self.with("mode", "subtract"),
                ("comparator", _) => self.with("mode", "compare"),
                ("composter", _) if self.is("level", FULL_COMPOSTER) => self.with("level", "0"),
                ("flower_pot", "azalea" | "flowering_azalea") => {
                    self.block(&format!("potted_{}_bush", self.item))
                }
                ("flower_pot", plant) => self.block(&format!("potted_{plant}")),
                ("respawn_anchor", "glowstone") => {
                    let charges = self.number("charges").unwrap_or(0) + 1;
                    self.with("charges", &charges.to_string())
                }
                ("beehive" | "bee_nest", "glass_bottle") => self.with("honey_level", "0"),
                _ => return Answer::Left,
            }
        };
        Answer::Taken(new)
    }

    /// A gate opens away from the player.
    fn on_gate(&self) -> Option<BlockState> {
        let looks = quarter(self.how.yaw);
        let faces = self.registry.property(self.state, "facing");
        let open = self.toggled("open")?;
        if self.is("open", "false") && faces == Some(FACINGS[(looks + 2) % 4]) {
            return self.registry.with_property(open, "facing", FACINGS[looks]);
        }
        Some(open)
    }

    fn on_cake(&self) -> Answer {
        let bites = self.number("bites").unwrap_or(0);
        if bites == 0 && (self.item == "candle" || self.item.ends_with("_candle")) {
            return Answer::Taken(self.block(&format!("{}_cake", self.item)));
        }
        if !self.how.hungry {
            return Answer::Left;
        }
        Answer::Taken(if bites == MOST_BITES {
            Some(AIR)
        } else {
            self.with("bites", &(bites + 1).to_string())
        })
    }

    fn on_candle_cake(&self) -> Answer {
        let lit = self.is("lit", "true");
        if matches!(self.item, "flint_and_steel" | "fire_charge") {
            return Answer::Left;
        }
        if lit && self.item.is_empty() && self.how.height > CAKE_TOP {
            return Answer::Taken(self.with("lit", "false"));
        }
        if !self.how.hungry {
            return Answer::Left;
        }
        let cake = self.block("cake");
        Answer::Taken(cake.and_then(|cake| self.registry.with_property(cake, "bites", "1")))
    }

    /// Wire with nothing to reach changes between a dot and a cross.
    fn on_wire(&mut self) -> Option<BlockState> {
        const SIDES: [&str; 4] = ["north", "east", "south", "west"];
        // Arms that go up count as well (`1.21.11-block-answers`).
        let arms = SIDES.iter().filter(|side| !self.is(side, "none")).count();
        if crate::rv::on(25) && SIDES.iter().any(|side| self.is(side, "up")) {
            return None;
        }
        let to = match arms {
            4 => "none",
            0 => "side",
            _ => return None,
        };
        let block_at = &mut *self.block_at;
        wire_is_alone(self.registry, |x, y, z| block_at([x, y, z]), self.at)
            .then(|| {
                self.registry
                    .with_properties(self.state, &SIDES.map(|side| (side, to)))
            })
            .flatten()
    }

    fn posed(&self) -> Option<BlockState> {
        const KEY: &str = "copper_golem_pose";
        let next = match self.registry.property(self.state, KEY)? {
            "standing" => "sitting",
            "sitting" => "running",
            "running" => "star",
            _ => "standing",
        };
        self.with(KEY, next)
    }

    fn by_item(&self) -> Option<BlockState> {
        match self.item {
            "flint_and_steel" | "fire_charge" if self.is("lit", "false") => {
                let burns = self.name.ends_with("candle")
                    || self.name.ends_with("candle_cake")
                    || self.name.ends_with("campfire");
                (burns && !self.is("waterlogged", "true"))
                    .then(|| self.with("lit", "true"))
                    .flatten()
            }
            "honeycomb" => self.turned_into(&format!("waxed_{}", self.name)),
            "shears" => matches!(
                self.name,
                "cave_vines" | "kelp" | "twisting_vines" | "weeping_vines"
            )
            .then(|| self.with("age", CUT_AGE))
            .flatten(),
            item if item.ends_with("_axe") => self.by_axe(),
            _ => None,
        }
    }

    /// Bark comes off, then wax, then one stage of rust.
    fn by_axe(&self) -> Option<BlockState> {
        if let Some(bare) = self.turned_into(&format!("stripped_{}", self.name)) {
            return Some(bare);
        }
        if let Some(plain) = self.name.strip_prefix("waxed_") {
            return self.turned_into(plain);
        }
        for (stage, before) in [
            ("oxidized_", "weathered_"),
            ("weathered_", "exposed_"),
            ("exposed_", ""),
        ] {
            if let Some(kind) = self.name.strip_prefix(stage) {
                let fresh = format!("{before}{kind}");
                return self
                    .turned_into(&fresh)
                    .or_else(|| self.turned_into(&format!("{fresh}_block")));
            }
        }
        // The golem comes to life, but not for who sneaks.
        (self.name == "copper_golem_statue" && !self.how.item_only).then(|| {
            let water = self.is("waterlogged", "true");
            water.then(|| self.block("water")).flatten().unwrap_or(AIR)
        })
    }

    /// The other half of a door or a double copper chest follows.
    fn other_half(&mut self, new: BlockState) -> Option<Cell> {
        let [x, y, z] = self.at;
        let (key, value, at) = if self.name.ends_with("_door") {
            if self.is("half", "lower") {
                ("half", "upper", [x, y + 1, z])
            } else {
                ("half", "lower", [x, y - 1, z])
            }
        } else if self.name.ends_with("copper_chest") {
            let facing = self.registry.property(self.state, "facing")?;
            let quarter = FACINGS.iter().position(|side| *side == facing)?;
            let (value, turn) = match self.registry.property(self.state, "type")? {
                "left" => ("right", 1),
                "right" => ("left", 3),
                _ => return None,
            };
            let (dx, dz) = [(0, 1), (-1, 0), (0, -1), (1, 0)][(quarter + turn) % 4];
            ("type", value, [x + dx, y, z + dz])
        } else {
            return None;
        };
        let other = (self.block_at)(at)?;
        let same = |key: &str| {
            self.registry.property(other, key) == self.registry.property(self.state, key)
        };
        let fits = self.registry.short_name(other) == Some(self.name)
            && self.registry.property(other, key) == Some(value)
            && (key == "half" || same("facing"));
        if !fits {
            return None;
        }
        let mut changed = self.registry.with_property(new, key, value)?;
        if let Some(water) = self.registry.property(other, "waterlogged") {
            changed = self.registry.with_property(changed, "waterlogged", water)?;
        }
        (changed != other).then_some((changed, at))
    }
}

/// The direction a player with this yaw looks in, as an index of [`FACINGS`].
fn quarter(yaw: f32) -> usize {
    let turns = (f64::from(yaw) / 90.0 + 0.5).floor() as i64;
    turns.rem_euclid(4) as usize
}
