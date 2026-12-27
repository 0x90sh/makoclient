//! Which way a placed block turns and what it hangs on, as the real client predicts it from the
//! click and the view (`placed_states_1211.rs`, read off its own answers for every block item).

use mako_physics_v774::math::view_vector;
use mako_physics_v774::{Direction, Spot, is_wet};
use mako_world_v774::{BlockRegistry, BlockState, RegistryLookups};

use super::placement::{PlacementClick, PlacementWorld, player_direction};

fn name_of(direction: Direction) -> &'static str {
    match direction {
        Direction::Down => "down",
        Direction::Up => "up",
        Direction::North => "north",
        Direction::South => "south",
        Direction::West => "west",
        Direction::East => "east",
    }
}

fn is_vertical(direction: Direction) -> bool {
    matches!(direction, Direction::Down | Direction::Up)
}

fn clockwise(direction: Direction) -> Direction {
    match direction {
        Direction::North => Direction::East,
        Direction::East => Direction::South,
        Direction::South => Direction::West,
        Direction::West => Direction::North,
        vertical => vertical,
    }
}

/// The six directions, the one the player looks along most first and its opposite last.
fn looking(yaw: f32, pitch: f32) -> [Direction; 6] {
    let [sin_yaw, _, cos_yaw] = view_vector(yaw, 0.0);
    let [_, rise, level] = view_vector(0.0, pitch);
    let x = if sin_yaw > 0.0 {
        Direction::East
    } else {
        Direction::West
    };
    let y = if rise > 0.0 {
        Direction::Up
    } else {
        Direction::Down
    };
    let z = if cos_yaw > 0.0 {
        Direction::South
    } else {
        Direction::North
    };
    let (east, south) = (sin_yaw.abs(), cos_yaw.abs());
    let (near, far, along, across) = if east > south {
        (x, z, east, south)
    } else {
        (z, x, south, east)
    };
    let rise = rise.abs();
    let [first, second, third] = if rise > along * level {
        [y, near, far]
    } else if across * level > rise {
        [near, far, y]
    } else {
        [near, y, far]
    };
    [
        first,
        second,
        third,
        third.opposite(),
        second.opposite(),
        first.opposite(),
    ]
}

/// Sixteenths of a turn.
fn rotation(yaw: f32) -> u32 {
    let steps = (f64::from(yaw) * 16.0 / 360.0 + 0.5).floor();
    steps.rem_euclid(16.0) as u32
}

struct Turn<'a> {
    registry: &'a BlockRegistry,
    tags: Option<&'a RegistryLookups>,
    world: &'a mut dyn PlacementWorld,
    base: BlockState,
    click: PlacementClick,
    face: Direction,
}

impl Turn<'_> {
    fn player(&self) -> Direction {
        player_direction(self.click.yaw)
    }

    /// Where the block looks for something to hang on. After a click on a block that is not
    /// replaced, that block goes first.
    fn order(&self) -> [Direction; 6] {
        let mut order = looking(self.click.yaw, self.click.pitch);
        if self.click.clicked != self.click.target {
            let clicked = self.face.opposite();
            let at = order.iter().position(|&d| d == clicked).unwrap_or(0);
            order[..=at].rotate_right(1);
        }
        order
    }

    /// Whether the neighbour in that direction holds `state`.
    fn held(&mut self, state: BlockState, side: Direction) -> bool {
        let target = self.click.target;
        let world = &mut *self.world;
        Spot {
            registry: self.registry,
            tags: self.tags,
            block_at: |x, y, z| world.block(x, y, z),
            at: [target.x, target.y, target.z],
            light: 0..=15,
            face: self.face,
        }
        .held_from(state, side)
    }

    fn with(&self, state: BlockState, changes: &[(&str, &str)]) -> Option<BlockState> {
        self.registry.with_properties(state, changes)
    }

    fn facing(&self, direction: Direction) -> Option<BlockState> {
        self.with(self.base, &[("facing", name_of(direction))])
    }

    fn wall_form(&self, name: &str) -> Option<BlockState> {
        let wall = match name {
            "torch" => "wall_torch".to_string(),
            "skeleton_skull" => "skeleton_wall_skull".to_string(),
            "wither_skeleton_skull" => "wither_skeleton_wall_skull".to_string(),
            _ => {
                let end = [
                    "_hanging_sign",
                    "_torch",
                    "_fan",
                    "_sign",
                    "_banner",
                    "_head",
                ]
                .iter()
                .find(|end| name.ends_with(*end))?;
                format!("{}_wall{end}", name.strip_suffix(end)?)
            }
        };
        let state = self.registry.default_state(&format!("minecraft:{wall}"))?;
        match self.registry.property(self.base, "waterlogged") {
            Some(wet) => self.registry.with_property(state, "waterlogged", wet),
            None => Some(state),
        }
    }

    /// On the ground, or on the first wall that holds it, whichever the player looks at first.
    fn standing_or_on_wall(&mut self, name: &str, standing: BlockState) -> Option<BlockState> {
        let wall = self.wall_form(name);
        for side in self.order() {
            let found = match side {
                Direction::Up => None,
                Direction::Down => self.held(standing, side).then_some(standing),
                _ => wall.and_then(|wall| self.on_wall(wall, true)),
            };
            if found.is_some() {
                return found;
            }
        }
        None
    }

    /// On the first wall that holds it.
    fn on_wall(&mut self, state: BlockState, looks_out: bool) -> Option<BlockState> {
        for side in self.order() {
            if !is_vertical(side) && self.held(state, side) {
                let facing = if looks_out { side.opposite() } else { side };
                return self.with(state, &[("facing", name_of(facing))]);
            }
        }
        None
    }

    /// Buttons, levers and grindstones.
    fn on_any_side(&mut self) -> Option<BlockState> {
        for side in self.order() {
            if self.held(self.base, side) {
                let (face, facing) = match side {
                    Direction::Down => ("floor", self.player()),
                    Direction::Up => ("ceiling", self.player()),
                    wall => ("wall", wall.opposite()),
                };
                return self.with(self.base, &[("face", face), ("facing", name_of(facing))]);
            }
        }
        None
    }

    /// The first side that holds it gets a face (vines, glow lichen).
    fn first_face(&mut self) -> Option<BlockState> {
        for side in self.order() {
            if self.held(self.base, side) {
                return self.with(self.base, &[(name_of(side), "true")]);
            }
        }
        None
    }

    fn lantern(&mut self) -> Option<BlockState> {
        for side in self.order() {
            if is_vertical(side) && self.held(self.base, side) {
                let hanging = if side == Direction::Up {
                    "true"
                } else {
                    "false"
                };
                return self.with(self.base, &[("hanging", hanging)]);
            }
        }
        None
    }

    /// Dripstone only asks whether the player looks up or down, not what was clicked.
    fn dripstone(&mut self) -> Option<BlockState> {
        let looks = looking(self.click.yaw, self.click.pitch)
            .into_iter()
            .filter(|side| is_vertical(*side));
        for side in looks {
            if self.held(self.base, side) {
                let tip = name_of(side.opposite());
                return self.with(self.base, &[("vertical_direction", tip)]);
            }
        }
        None
    }

    fn near(&mut self, side: Direction) -> Option<BlockState> {
        let at = self.click.target;
        let (dx, dy, dz) = side.offset();
        self.world.block(at.x + dx, at.y + dy, at.z + dz)
    }

    fn property_of<'a>(&'a self, state: BlockState, name: &str, key: &str) -> Option<&'a str> {
        (self.registry.short_name(state) == Some(name))
            .then(|| self.registry.property(state, key))
            .flatten()
    }

    /// How far it is from ground, and whether nothing is below.
    fn scaffolding(&mut self) -> Option<BlockState> {
        let distance = |turn: &Self, state: BlockState| -> Option<u8> {
            turn.property_of(state, "scaffolding", "distance")?
                .parse()
                .ok()
        };
        let below = self.near(Direction::Down)?;
        let (away, bottom) = if let Some(below) = distance(self, below) {
            (below, false)
        } else if mako_physics_v774::is_sturdy(self.registry, below, Direction::Up) {
            (0, false)
        } else {
            let beside = [
                Direction::North,
                Direction::East,
                Direction::South,
                Direction::West,
            ]
            .into_iter()
            .filter_map(|side| {
                let state = self.near(side)?;
                distance(self, state)
            })
            .min();
            (beside.map_or(7, |away| (away + 1).min(7)), true)
        };
        self.with(
            self.base,
            &[
                ("distance", &away.to_string()),
                ("bottom", if bottom { "true" } else { "false" }),
            ],
        )
    }

    /// Farmland and paths under a solid block are dirt.
    fn covered_soil(&mut self) -> Option<BlockState> {
        let above = self.near(Direction::Up)?;
        let gate = self
            .registry
            .short_name(above)
            .is_some_and(|name| name.ends_with("_fence_gate"));
        if mako_physics_v774::is_solid(self.registry, above) && !gate {
            return self.registry.default_state("minecraft:dirt");
        }
        Some(self.base)
    }

    /// Powder in water, or with water at a side or above, sets.
    fn concrete(&mut self, name: &str) -> Option<BlockState> {
        let set = self.registry.default_state(&format!(
            "minecraft:{}",
            name.strip_suffix("_powder").unwrap_or(name)
        ))?;
        let target = self.click.target;
        let inside = self.world.block(target.x, target.y, target.z)?;
        let wet = is_wet(self.registry, inside)
            || [
                Direction::Up,
                Direction::North,
                Direction::East,
                Direction::South,
                Direction::West,
            ]
            .into_iter()
            .any(|side| {
                self.near(side).is_some_and(|state| {
                    is_wet(self.registry, state)
                        && !mako_physics_v774::is_sturdy(self.registry, state, side.opposite())
                })
            });
        Some(if wet { set } else { self.base })
    }

    fn bell(&mut self) -> Option<BlockState> {
        if is_vertical(self.face) {
            let attachment = if self.face == Direction::Up {
                "floor"
            } else {
                "ceiling"
            };
            let facing = name_of(self.player());
            return self.with(self.base, &[("attachment", attachment), ("facing", facing)]);
        }
        let (behind, before) = (self.face.opposite(), self.face);
        let facing = name_of(behind);
        let attachment = if self.held(self.base, behind) {
            if self.held(self.base, before) {
                "double_wall"
            } else {
                "single_wall"
            }
        } else if self.held(self.base, Direction::Down) {
            "floor"
        } else {
            "ceiling"
        };
        self.with(self.base, &[("attachment", attachment), ("facing", facing)])
    }

    fn hanging_sign(&mut self, name: &str) -> Option<BlockState> {
        let wall = self.wall_form(name)?;
        for side in self.order() {
            if side == Direction::Up {
                if self.held(self.base, side) {
                    return self.under_ceiling();
                }
                continue;
            }
            if side == Direction::Down {
                continue;
            }
            for side in self.order() {
                let along =
                    is_vertical(self.face) || (side != self.face && side != self.face.opposite());
                // It hangs across the wall that holds it, so it looks along the click's wall.
                if is_vertical(side) || !along {
                    continue;
                }
                let across = clockwise(side);
                if self.held(wall, across) || self.held(wall, across.opposite()) {
                    return self.with(wall, &[("facing", name_of(side.opposite()))]);
                }
            }
        }
        None
    }

    /// Below a full face, or a sign along the same line, it hangs on two chains in line with the
    /// player, otherwise on one point and turned freely.
    fn under_ceiling(&mut self) -> Option<BlockState> {
        let at = self.click.target;
        let above = self.world.block(at.x, at.y + 1, at.z)?;
        let player = self.player();
        let line = matches!(player, Direction::North | Direction::South);
        let property = |key: &str| self.registry.property(above, key);
        let above_name = self.registry.short_name(above).unwrap_or("");
        let in_line = if above_name.ends_with("_wall_hanging_sign") {
            property("facing").is_some_and(|f| matches!(f, "north" | "south") == line)
        } else if above_name.ends_with("_hanging_sign") {
            property("rotation").is_some_and(|turn| match turn {
                "0" | "8" => line,
                "4" | "12" => !line,
                _ => false,
            })
        } else {
            mako_physics_v774::is_covered(self.registry, above, Direction::Down)
        };
        let attached = self.click.sneaking || !in_line;
        let turn = if attached {
            rotation(self.click.yaw + 180.0)
        } else {
            match player {
                Direction::North => 0,
                Direction::East => 4,
                Direction::South => 8,
                _ => 12,
            }
        };
        self.with(
            self.base,
            &[
                ("attached", if attached { "true" } else { "false" }),
                ("rotation", &turn.to_string()),
            ],
        )
    }

    fn orientation(&self, front: Direction, side: Direction) -> Option<BlockState> {
        let top = if is_vertical(front) {
            side
        } else {
            Direction::Up
        };
        let value = format!("{}_{}", name_of(front), name_of(top));
        self.with(self.base, &[("orientation", &value)])
    }

    fn state(&mut self, name: &str) -> Option<BlockState> {
        let nearest = looking(self.click.yaw, self.click.pitch)[0];
        let player = self.player();
        match name {
            "ladder" | "tripwire_hook" => self.on_wall(self.base, true),
            "cocoa" => self.on_wall(self.base, false),
            "vine" | "glow_lichen" | "resin_clump" | "sculk_vein" => self.first_face(),
            "lever" | "grindstone" => self.on_any_side(),
            "bell" => self.bell(),
            "pointed_dripstone" => self.dripstone(),
            "scaffolding" => self.scaffolding(),
            "farmland" | "dirt_path" => self.covered_soil(),
            "mangrove_propagule" => self.with(self.base, &[("age", "4")]),
            "observer" => self.facing(nearest),
            "piston"
            | "sticky_piston"
            | "dispenser"
            | "dropper"
            | "barrel"
            | "command_block"
            | "repeating_command_block"
            | "chain_command_block" => self.facing(nearest.opposite()),
            "hopper" => self.facing(if is_vertical(self.face) {
                Direction::Down
            } else {
                self.face.opposite()
            }),
            "crafter" => {
                let front = nearest.opposite();
                let side = if front == Direction::Up {
                    player
                } else {
                    player.opposite()
                };
                self.orientation(front, side)
            }
            "jigsaw" => self.orientation(self.face, player.opposite()),
            "end_rod"
            | "small_amethyst_bud"
            | "medium_amethyst_bud"
            | "large_amethyst_bud"
            | "amethyst_cluster" => self.facing(self.face),
            "anvil" | "chipped_anvil" | "damaged_anvil" => self.facing(clockwise(player)),
            "decorated_pot" | "calibrated_sculk_sensor" => self.facing(player),
            "campfire" | "soul_campfire" => {
                let wet = self.registry.property(self.base, "waterlogged") == Some("true");
                let lit = if wet { "false" } else { "true" };
                self.with(self.base, &[("facing", name_of(player)), ("lit", lit)])
            }
            _ if name.ends_with("_concrete_powder") => self.concrete(name),
            _ if name.ends_with("_hanging_sign") => self.hanging_sign(name),
            _ if name.ends_with("_button") => self.on_any_side(),
            _ if name.ends_with("lantern") && self.has("hanging") => self.lantern(),
            _ if name.ends_with("shulker_box") || name.ends_with("lightning_rod") => {
                self.facing(self.face)
            }
            _ if name.ends_with("_fence_gate") => self.facing(player),
            _ if name.ends_with("_leaves") => self.with(self.base, &[("persistent", "true")]),
            _ if name == "torch" || name.ends_with("_torch") || name.ends_with("_coral_fan") => {
                self.standing_or_on_wall(name, self.base)
            }
            _ if self.has("rotation") => {
                let head = !(name.ends_with("_sign") || name.ends_with("_banner"));
                let turn = rotation(self.click.yaw + if head { 0.0 } else { 180.0 });
                let standing = self.with(self.base, &[("rotation", &turn.to_string())])?;
                self.standing_or_on_wall(name, standing)
            }
            _ if self.has("axis") => {
                let axis = match self.face {
                    Direction::Down | Direction::Up => "y",
                    Direction::North | Direction::South => "z",
                    Direction::West | Direction::East => "x",
                };
                self.with(self.base, &[("axis", axis)])
            }
            _ if self.has("facing") => self.facing(player.opposite()),
            _ => Some(self.base),
        }
    }

    fn has(&self, key: &str) -> bool {
        self.registry.property(self.base, key).is_some()
    }
}

/// Vines, glow lichen and the like get one more face in the first free direction that holds it, as
/// long as all the old ones hold.
pub(super) fn another_face(
    registry: &BlockRegistry,
    tags: Option<&RegistryLookups>,
    world: &mut dyn PlacementWorld,
    current: BlockState,
    click: PlacementClick,
) -> Option<BlockState> {
    let name = registry.short_name(current)?;
    if !matches!(name, "vine" | "glow_lichen" | "resin_clump" | "sculk_vein") {
        return None;
    }
    let mut turn = Turn {
        registry,
        tags,
        world,
        base: current,
        click,
        face: Direction::from_id(click.face)?,
    };
    let mut free = None;
    for side in turn.order() {
        match registry.property(current, name_of(side)) {
            Some("true") if !turn.held(current, side) => return None,
            Some("false") if free.is_none() && turn.held(current, side) => free = Some(side),
            _ => {}
        }
    }
    registry.with_property(current, name_of(free?), "true")
}

/// The state `base` gets from the click; `None` when nothing holds it.
pub(super) fn turned(
    registry: &BlockRegistry,
    tags: Option<&RegistryLookups>,
    world: &mut dyn PlacementWorld,
    base: BlockState,
    click: PlacementClick,
) -> Option<BlockState> {
    let face = Direction::from_id(click.face)?;
    let name = registry.short_name(base)?;
    Turn {
        registry,
        tags,
        world,
        base,
        click,
        face,
    }
    .state(name)
}
