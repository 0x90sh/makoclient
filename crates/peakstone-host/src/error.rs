// SPDX-License-Identifier: MIT OR Apache-2.0

//! Why a mod was refused at load, or why it stopped.

use std::fmt;

/// Why [`Runtime::load`](crate::Runtime::load) refused a mod. No code of the mod ran.
///
/// `code` is stable and matches `mako-pack validate` where both check the same rule. Example:
/// `wasm-permission: mod.wasm uses the player_state functions but manifest.json does not declare that permission`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadError {
    /// A stable code, for example `wasm-permission`. See [`LoadError::CODES`].
    pub code: &'static str,
    /// What is wrong, and how the mod author fixes it.
    pub message: String,
}

impl LoadError {
    /// Every code `load` can return.
    pub const CODES: &'static [&'static str] = &[
        "wasm-too-large",
        "wasm-component",
        "wasm-invalid",
        "permission-unknown",
        "wasm-import",
        "wasm-signature",
        "wasm-permission",
        "wasm-export",
        "wasm-start",
        "wasm-limit",
        "wasm-instantiate",
    ];

    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> Self {
        LoadError {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for LoadError {}

/// The export the library was running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Phase {
    Init,
    Tick,
    Render,
    Event,
    /// `build-skin-mesh`, for the `player_skin_mesh` permission.
    SkinMesh,
    /// `update-camera`, for the `camera` permission.
    Camera,
}

impl Phase {
    /// The export name. Example: `Phase::Event.name()` is `"on-event"`.
    pub fn name(self) -> &'static str {
        match self {
            Phase::Init => "init",
            Phase::Tick => "tick",
            Phase::Render => "render",
            Phase::Event => "on-event",
            Phase::SkinMesh => "build-skin-mesh",
            Phase::Camera => "update-camera",
        }
    }
}

/// Why a mod stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopReason {
    /// `init` returned `err(message)`. Show the message to the player.
    InitFailed(String),
    /// The call used all its fuel: an endless loop, or too much work for one call.
    OutOfFuel,
    /// The mod tried to grow its memory or a table past the cap.
    MemoryLimit,
    /// The mod nested calls too deep.
    StackOverflow,
    /// The mod broke the binary interface, for example a pointer outside its memory or text that is not UTF-8.
    Abi(String),
    /// The mod trapped: a Rust panic, an out-of-bounds access, `unreachable`, a division by zero.
    Trap(String),
}

impl StopReason {
    /// A short stable code. Example: `StopReason::OutOfFuel.code()` is `"out-of-fuel"`.
    pub fn code(&self) -> &'static str {
        match self {
            StopReason::InitFailed(_) => "init-failed",
            StopReason::OutOfFuel => "out-of-fuel",
            StopReason::MemoryLimit => "memory-limit",
            StopReason::StackOverflow => "stack-overflow",
            StopReason::Abi(_) => "abi",
            StopReason::Trap(_) => "trap",
        }
    }
}

/// A mod stopped and is unloaded for the rest of the session. The launcher keeps running; show this to the player.
///
/// Example: `on-event stopped the mod: out-of-fuel: it used all the time one call may take`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stopped {
    /// The export that was running.
    pub phase: Phase,
    /// What happened.
    pub reason: StopReason,
}

impl fmt::Display for Stopped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let phase = self.phase.name();
        match &self.reason {
            StopReason::InitFailed(m) => write!(f, "init returned an error: {m}"),
            StopReason::OutOfFuel => write!(
                f,
                "{phase} stopped the mod: out-of-fuel: it used all the time one call may take"
            ),
            StopReason::MemoryLimit => write!(
                f,
                "{phase} stopped the mod: memory-limit: it tried to use more memory than allowed"
            ),
            StopReason::StackOverflow => write!(
                f,
                "{phase} stopped the mod: stack-overflow: it nested calls too deep"
            ),
            StopReason::Abi(m) => write!(f, "{phase} stopped the mod: abi: {m}"),
            StopReason::Trap(m) => write!(f, "{phase} stopped the mod: trap: {m}"),
        }
    }
}

impl std::error::Error for Stopped {}

/// Why a call to a loaded mod did not run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallError {
    /// The mod stopped, in this call or an earlier one. It stays stopped; drop it.
    Stopped(Stopped),
    /// `init` has not run yet. Call [`Mod::init`](crate::Mod::init) first.
    NotInitialized,
    /// `init` already ran. It runs once.
    AlreadyInitialized,
}

impl CallError {
    /// The stop, if the mod stopped.
    pub fn stopped(&self) -> Option<&Stopped> {
        match self {
            CallError::Stopped(s) => Some(s),
            _ => None,
        }
    }
}

impl fmt::Display for CallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CallError::Stopped(s) => s.fmt(f),
            CallError::NotInitialized => f.write_str("call init first"),
            CallError::AlreadyInitialized => f.write_str("init already ran; it runs once"),
        }
    }
}

impl std::error::Error for CallError {}

impl From<Stopped> for CallError {
    fn from(s: Stopped) -> Self {
        CallError::Stopped(s)
    }
}
