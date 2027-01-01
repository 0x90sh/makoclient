//! Structure starts and template structures for 1.21.11.
//!
//! Sources:
//! - Structure sets, structures, biome tags, template pools and templates are read at runtime from
//!   the player's own jar. Nothing from them is stored here.
//! - Placement math: cubiomes (MIT, commit e61f905) `finders.h` and `finders.c`; Minecraft Wiki
//!   "Structure set" (oldid 3850209) for the meaning of the JSON fields. See [`placement`] and
//!   [`starts`].
//! - Template NBT layout: Minecraft Wiki "Structure file". See [`template`].

pub mod data;
pub mod igloo;
pub mod piece;
pub mod placement;
pub mod portal;
pub mod portal_build;
pub mod random;
pub mod shape;
pub mod shipwreck;
pub mod site;
pub mod starts;
pub mod template;

pub use data::{Placement, Reduction, Structure, StructureData, StructureSet};
pub use piece::Piece;
pub use portal::{PortalPlace, PortalStart};
pub use site::Site;
pub use starts::{JigsawStart, Start, StartFinder, StartWorker};
pub use template::{Rotation, Template};
