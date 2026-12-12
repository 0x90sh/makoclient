// SPDX-License-Identifier: MIT OR Apache-2.0

//! How much memory, time and stack a mod may use. Publish the values your launcher uses.

/// The limits a [`Runtime`](crate::Runtime) enforces on every mod. Start from [`Limits::default`].
///
/// Time is counted in fuel: about one unit per WebAssembly instruction, so the same mod stops at the same place on
/// every machine. On a 2026 cloud CPU, wasmi runs about 800 000 fuel per millisecond, so the defaults stay under
/// the times `spec/lifecycle.md` recommends (init 50 ms, tick and render 2 ms, on-event 1 ms). Measure on your
/// slowest supported machine and publish what you choose.
///
/// ```
/// let limits = peakstone_host::Limits {
///     memory_bytes: 16 << 20,
///     ..peakstone_host::Limits::default()
/// };
/// assert_eq!(limits.tick_fuel, 1_500_000);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// Largest `mod.wasm` the runtime compiles, in bytes. Default 16 MiB.
    pub module_bytes: usize,
    /// Linear memory cap, in bytes. Growing past it stops the mod; a module that starts larger is refused.
    /// Default 32 MiB.
    pub memory_bytes: usize,
    /// Largest table, in elements. Default 100 000.
    pub table_elements: usize,
    /// Fuel for `init`, including instantiation. Default 30 000 000.
    pub init_fuel: u64,
    /// Fuel for each `tick`. Default 1 500 000.
    pub tick_fuel: u64,
    /// Fuel for each `render`. Default 1 500 000.
    pub render_fuel: u64,
    /// Fuel for each `on-event`. Default 750 000.
    pub event_fuel: u64,
    /// Deepest call nesting inside the mod. Default 1000.
    pub max_call_depth: usize,
    /// Largest value stack of the interpreter, in bytes. Default 1 MiB.
    pub stack_bytes: usize,
    /// Draw calls in one `render`; more are dropped. Default 1000.
    pub draws_per_render: u32,
    /// Fuel for each `build-skin-mesh`. It runs once per skin, not per frame. Default 30 000 000.
    pub skin_mesh_fuel: u64,
    /// Boxes one `build-skin-mesh` may add; more are dropped. Default 4096.
    pub skin_boxes: u32,
    /// RGBA canvas draws in one `render`; more are dropped. Default 4.
    pub rgba_draws_per_render: u32,
    /// Largest width or height of one `hud.draw-rgba` texture, in pixels. Default 256.
    pub max_rgba_side: u32,
    /// Fuel for each `update-camera`. Default 500 000.
    pub camera_fuel: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            module_bytes: 16 << 20,
            memory_bytes: 32 << 20,
            table_elements: 100_000,
            init_fuel: 30_000_000,
            tick_fuel: 1_500_000,
            render_fuel: 1_500_000,
            event_fuel: 750_000,
            max_call_depth: 1000,
            stack_bytes: 1 << 20,
            draws_per_render: 1000,
            skin_mesh_fuel: 30_000_000,
            skin_boxes: 4096,
            rgba_draws_per_render: 4,
            max_rgba_side: 256,
            camera_fuel: 500_000,
        }
    }
}
