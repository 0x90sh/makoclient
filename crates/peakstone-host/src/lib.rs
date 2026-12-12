// SPDX-License-Identifier: MIT OR Apache-2.0

//! Run Peakstone Rust Minecraft mods in any Rust launcher, exactly as the standard `peakstone:mods@1.0.0` says.
//!
//! ```no_run
//! # fn run<H: peakstone_host::Host + 'static>(wasm: &[u8], host: H) -> Result<(), Box<dyn std::error::Error>> {
//! use peakstone_host::{Event, Runtime};
//!
//! let runtime = Runtime::default();
//! let mut m = runtime.load(wasm, ["hud"], host)?; // mod.wasm and the manifest's permissions
//! m.init()?;
//! m.on_event(Event::WorldJoined)?;
//! m.tick()?;
//! m.render()?; // the mod draws through your Host
//! # Ok(()) }
//! ```
//!
//! You implement [`Host`]: drawing, input state, player state and settings storage. The library does the rest:
//! it refuses mods that break the rules before any of their code runs, links only the functions of the declared
//! permissions, runs `init`, `tick`, `render` and `on-event`, applies the limits of [`Limits`], and turns every
//! trap or limit into a [`Stopped`] error instead of a crash.

mod abi;
mod error;
mod host;
mod limits;
mod link;
mod runtime;
mod types;

pub use abi::{PACKAGE, STANDARD_VERSION};
pub use error::{CallError, LoadError, Phase, StopReason, Stopped};
pub use host::Host;
pub use limits::Limits;
pub use runtime::{Mod, Runtime};
pub use types::{
    ArmorPiece, ArmorSlot, Bind, BindError, BodyPart, Button, CameraMoveInput, CameraOverride,
    Clicks, Color, ColumnSample, ConfigError, Durability, Effect, Event, ExperienceBar, FoodBar,
    HealthBar, HudImage, ItemStack, Permission, RadarEntity, RadarEntityKind, Rotation, Size, Skin,
    SkinBox, Vec3, WaypointInfo, WorldInfo,
};
