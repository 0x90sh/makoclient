//! Water and lava.

use super::{Cell, Fluid, Ground};

/// The tick that `fluid` asked for at `at`, whatever stands there now.
///
/// No fluid flows yet, so none asks for one.
pub(super) fn run(_ground: &mut Ground<'_>, _at: Cell, _fluid: Fluid) {}
