// SPDX-License-Identifier: MIT OR Apache-2.0

//! The binary interface of `peakstone:mods@1.0.0` (`spec/abi.md`) and the load-time checks of
//! `spec/host-rules.md`.

use wasmi::{ExternType, Module, ValType};

use crate::error::LoadError;
use crate::types::Permission;

/// The standard version in every import module name.
pub const STANDARD_VERSION: &str = "1.0.0";
/// The WIT package, without the version.
pub const PACKAGE: &str = "peakstone:mods";

use ValType::{F32, F64, I32};

/// One host function a mod may import: interface, name, core params, core results.
pub(crate) struct HostFunc {
    pub interface: &'static str,
    pub name: &'static str,
    pub params: &'static [ValType],
    pub results: &'static [ValType],
}

const fn f(
    interface: &'static str,
    name: &'static str,
    params: &'static [ValType],
    results: &'static [ValType],
) -> HostFunc {
    HostFunc {
        interface,
        name,
        params,
        results,
    }
}

/// Every import of the standard, as in the table of `spec/abi.md`.
pub(crate) const HOST_FUNCS: &[HostFunc] = &[
    f("hud", "area", &[I32], &[]),
    f("hud", "request-size", &[I32, I32], &[]),
    f("hud", "fill-rect", &[I32, I32, I32, I32, I32], &[]),
    f("hud", "draw-text", &[I32, I32, I32, I32, I32, I32], &[]),
    f("hud", "text-width", &[I32, I32], &[I32]),
    f("hud", "line-height", &[], &[I32]),
    f("hud", "draw-item", &[I32, I32, I32, I32], &[]),
    f(
        "hud",
        "draw-rgba",
        &[I32, I32, I32, I32, I32, I32, I32, I32, I32],
        &[],
    ),
    f("input", "is-down", &[I32, I32], &[I32]),
    f(
        "input",
        "register-bind",
        &[I32, I32, I32, I32, I32, I32, I32, I32],
        &[],
    ),
    f("player-state", "fps", &[], &[I32]),
    f("player-state", "cps", &[I32], &[]),
    f("player-state", "armor", &[I32], &[]),
    f("player-state", "effects", &[I32], &[]),
    f("player-state", "position", &[I32], &[]),
    f("player-state", "facing", &[I32], &[]),
    f("player-state", "health", &[I32], &[]),
    f("player-state", "food", &[I32], &[]),
    f("player-state", "experience", &[I32], &[]),
    f("player-state", "held-item", &[I32], &[]),
    f("player-state", "item-count", &[I32, I32], &[I32]),
    f("config", "get", &[I32, I32, I32], &[]),
    f("config", "set", &[I32, I32, I32, I32, I32], &[]),
    f("config", "remove", &[I32, I32], &[]),
    f("config", "keys", &[I32], &[]),
    f(
        "skin-mesh",
        "add-box",
        &[I32, I32, I32, I32, I32, I32, I32, I32, I32],
        &[],
    ),
    f("world-map", "chunk-revision", &[I32, I32], &[I32]),
    f(
        "world-map",
        "sample-columns",
        &[I32, I32, I32, I32, I32, I32, I32],
        &[I32],
    ),
    f("world-map", "world-info", &[I32], &[]),
    f("world-map", "waypoints", &[I32], &[]),
    f("world-entities", "nearby", &[F32, I32], &[]),
    f("camera", "mouse-delta", &[I32], &[]),
    f("camera", "scroll-delta", &[], &[F32]),
    f("camera", "move-input", &[I32], &[]),
    f(
        "camera",
        "set-override",
        &[F64, F64, F64, F32, F32, I32],
        &[],
    ),
    f("camera", "clear-override", &[], &[]),
];

/// The exports the host calls: name, core params, core results, required.
const GUEST_FUNCS: &[(&str, &[ValType], &[ValType], bool)] = &[
    ("init", &[], &[I32], true),
    ("tick", &[], &[], true),
    ("render", &[], &[], true),
    ("on-event", &[I32, I32, I32], &[], true),
    ("cabi_realloc", &[I32, I32, I32, I32], &[I32], true),
    ("cabi_post_init", &[I32], &[], false),
    ("build-skin-mesh", &[I32, I32, I32], &[], false),
    ("update-camera", &[F32], &[], false),
];

/// `peakstone:mods/hud@1.0.0` -> `hud`.
pub(crate) fn module_name(interface: &str) -> String {
    format!("{PACKAGE}/{interface}@{STANDARD_VERSION}")
}

fn interface_of(module: &str) -> Option<&str> {
    let rest = module.strip_prefix(PACKAGE)?.strip_prefix('/')?;
    let (interface, version) = rest.split_once('@')?;
    (version == STANDARD_VERSION).then_some(interface)
}

fn sig(params: &[ValType], results: &[ValType]) -> String {
    let list = |v: &[ValType]| {
        v.iter()
            .map(|t| match t {
                ValType::I32 => "i32",
                ValType::I64 => "i64",
                ValType::F32 => "f32",
                ValType::F64 => "f64",
                ValType::V128 => "v128",
                ValType::FuncRef => "funcref",
                ValType::ExternRef => "externref",
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!("({}) -> ({})", list(params), list(results))
}

const SDK_HINT: &str =
    "build the mod with the peakstone-mod SDK for `--target wasm32-unknown-unknown`";

/// Reads the manifest's permissions. Unknown ids are refused (host rule 6).
pub(crate) fn parse_permissions<I, S>(declared: I) -> Result<Vec<Permission>, LoadError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut out = Vec::new();
    for id in declared {
        let id = id.as_ref();
        let Some(p) = Permission::parse(id) else {
            return Err(LoadError::new(
                "permission-unknown",
                format!(
                    "manifest.json declares the permission `{id}`, which peakstone:mods@{STANDARD_VERSION} does not define. Fix: use only hud, input, player_state, config, player_skin_mesh, world_map, world_entities and camera"
                ),
            ));
        };
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out.sort();
    Ok(out)
}

/// Checks the bytes before compiling: size, a core module and not a component, no start section.
pub(crate) fn check_bytes(wasm: &[u8], max_bytes: usize) -> Result<(), LoadError> {
    if wasm.len() > max_bytes {
        return Err(LoadError::new(
            "wasm-too-large",
            format!(
                "mod.wasm has {} bytes; this host loads at most {max_bytes}. Fix: build in release mode with `opt-level = \"s\"` and remove large dependencies",
                wasm.len()
            ),
        ));
    }
    let (Some(magic), Some(version)) = (wasm.get(0..4), wasm.get(4..8)) else {
        return Err(not_wasm());
    };
    if magic != b"\0asm" {
        return Err(not_wasm());
    }
    // A component has the same magic with layer 1 in bytes 6 and 7.
    if version.get(2..4) == Some(&[1, 0][..]) {
        return Err(LoadError::new(
            "wasm-component",
            format!(
                "mod.wasm is a WebAssembly component; peakstone:mods@{STANDARD_VERSION} loads core modules only. Fix: do not run `wasm-tools component new`; pack the module that cargo builds"
            ),
        ));
    }
    if version != [1, 0, 0, 0] {
        return Err(not_wasm());
    }
    // Walk the sections: id, LEB128 size, contents. Section 8 is the start function.
    let mut rest = wasm.get(8..).unwrap_or_default();
    while let Some((&id, tail)) = rest.split_first() {
        let Some((size, tail)) = leb_u32(tail) else {
            return Err(invalid("a section size is cut off"));
        };
        let Some(tail) = usize::try_from(size).ok().and_then(|s| tail.get(s..)) else {
            return Err(invalid("a section is longer than the file"));
        };
        if id == 8 {
            return Err(LoadError::new(
                "wasm-start",
                "mod.wasm has a start function, which would run before the host's limits apply. Fix: do that work in `init` instead",
            ));
        }
        rest = tail;
    }
    Ok(())
}

fn leb_u32(bytes: &[u8]) -> Option<(u32, &[u8])> {
    let mut value: u32 = 0;
    for (i, &b) in bytes.iter().enumerate().take(5) {
        value |= u32::from(b & 0x7f).checked_shl(7 * u32::try_from(i).ok()?)?;
        if b & 0x80 == 0 {
            return Some((value, bytes.get(i + 1..)?));
        }
    }
    None
}

fn not_wasm() -> LoadError {
    LoadError::new(
        "wasm-invalid",
        format!("mod.wasm is not a WebAssembly module. Fix: {SDK_HINT}"),
    )
}

pub(crate) fn invalid(why: impl std::fmt::Display) -> LoadError {
    LoadError::new(
        "wasm-invalid",
        format!("mod.wasm is not a valid WebAssembly module: {why}. Fix: {SDK_HINT}"),
    )
}

/// Checks imports and exports against the standard and the declared permissions (host rules 4, 5 and 7).
pub(crate) fn check_module(module: &Module, declared: &[Permission]) -> Result<(), LoadError> {
    for import in module.imports() {
        let (m, name) = (import.module(), import.name());
        let Some(interface) = interface_of(m) else {
            let fix = if m.starts_with("wasi") {
                "WASI is not available to mods: build with `--target wasm32-unknown-unknown`, not a WASI target".to_owned()
            } else if m.starts_with(PACKAGE) {
                format!(
                    "this host knows {PACKAGE}@{STANDARD_VERSION} only: rebuild with the peakstone-mod SDK for {STANDARD_VERSION}"
                )
            } else {
                format!(
                    "a mod may import only {PACKAGE}@{STANDARD_VERSION} functions: remove the crate that needs `{m}` (often one written for browsers or WASI) and {SDK_HINT}"
                )
            };
            return Err(LoadError::new(
                "wasm-import",
                format!("mod.wasm imports `{m}` `{name}`, which no host provides. Fix: {fix}"),
            ));
        };
        let ExternType::Func(ty) = import.ty() else {
            return Err(LoadError::new(
                "wasm-import",
                format!(
                    "mod.wasm imports `{m}` `{name}` as a memory, table or global. Fix: a mod imports functions only; {SDK_HINT}"
                ),
            ));
        };
        let Some(func) = HOST_FUNCS
            .iter()
            .find(|h| h.interface == interface && h.name == name)
        else {
            return Err(LoadError::new(
                "wasm-import",
                format!(
                    "mod.wasm imports `{name}` from `{m}`, which the standard does not define. Fix: use a function listed in wit/{interface}.wit"
                ),
            ));
        };
        if ty.params() != func.params || ty.results() != func.results {
            return Err(LoadError::new(
                "wasm-signature",
                format!(
                    "mod.wasm imports `{m}` `{name}` as {}, but the standard defines {}. Fix: {SDK_HINT}",
                    sig(ty.params(), ty.results()),
                    sig(func.params, func.results)
                ),
            ));
        }
        let Some(p) = Permission::of_interface(interface) else {
            return Err(LoadError::new(
                "wasm-import",
                format!("mod.wasm imports `{m}` `{name}`, which needs no known permission"),
            ));
        };
        if !declared.contains(&p) {
            return Err(LoadError::new(
                "wasm-permission",
                format!(
                    "mod.wasm uses the `{p}` functions but manifest.json does not declare that permission. Fix: add \"{p}\" to `permissions`"
                ),
            ));
        }
    }

    for &(name, params, results, required) in GUEST_FUNCS {
        match module.get_export(name) {
            None if required => {
                return Err(LoadError::new(
                    "wasm-export",
                    format!(
                        "mod.wasm does not export `{name}`. Fix: implement `peakstone_mod::Mod` and call `export!(YourMod)` once in the crate root"
                    ),
                ));
            }
            None => {}
            Some(ExternType::Func(ty)) if ty.params() == params && ty.results() == results => {}
            Some(ExternType::Func(ty)) => {
                return Err(LoadError::new(
                    "wasm-signature",
                    format!(
                        "mod.wasm exports `{name}` as {}, but the standard defines {}. Fix: {SDK_HINT}",
                        sig(ty.params(), ty.results()),
                        sig(params, results)
                    ),
                ));
            }
            Some(_) => {
                return Err(LoadError::new(
                    "wasm-export",
                    format!("mod.wasm exports `{name}` but not as a function. Fix: {SDK_HINT}"),
                ));
            }
        }
    }
    if !matches!(module.get_export("memory"), Some(ExternType::Memory(_))) {
        return Err(LoadError::new(
            "wasm-export",
            format!("mod.wasm does not export its memory as `memory`. Fix: {SDK_HINT}"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interface_names() {
        assert_eq!(interface_of("peakstone:mods/hud@1.0.0"), Some("hud"));
        assert_eq!(
            interface_of("peakstone:mods/player-state@1.0.0"),
            Some("player-state")
        );
        assert_eq!(interface_of("peakstone:mods/hud@2.0.0"), None);
        assert_eq!(interface_of("wasi_snapshot_preview1"), None);
    }

    #[test]
    fn every_import_has_a_permission() {
        for h in HOST_FUNCS {
            assert!(Permission::of_interface(h.interface).is_some());
        }
    }

    #[test]
    fn new_permissions_and_interfaces_round_trip() {
        assert_eq!(Permission::ALL.len(), 8);
        for p in Permission::ALL {
            assert_eq!(Permission::parse(p.id()), Some(p));
            assert_eq!(Permission::of_interface(p.interface()), Some(p));
        }
        assert_eq!(
            interface_of("peakstone:mods/world-map@1.0.0"),
            Some("world-map")
        );
        assert_eq!(
            interface_of("peakstone:mods/world-entities@1.0.0"),
            Some("world-entities")
        );
        assert_eq!(interface_of("peakstone:mods/camera@1.0.0"), Some("camera"));
    }

    #[test]
    fn leb() {
        assert_eq!(leb_u32(&[0x05]), Some((5, &[][..])));
        assert_eq!(leb_u32(&[0xe5, 0x8e, 0x26, 9]), Some((624_485, &[9][..])));
        assert_eq!(leb_u32(&[0x80]), None);
    }

    #[test]
    fn headers() {
        assert_eq!(
            check_bytes(b"", 100).map_err(|e| e.code),
            Err("wasm-invalid")
        );
        assert_eq!(
            check_bytes(b"\0asm\x0d\0\x01\0", 100).map_err(|e| e.code),
            Err("wasm-component")
        );
        assert_eq!(check_bytes(b"\0asm\x01\0\0\0", 100), Ok(()));
        assert_eq!(
            check_bytes(b"\0asm\x01\0\0\0\x08\x01\x00", 100).map_err(|e| e.code),
            Err("wasm-start")
        );
        assert_eq!(
            check_bytes(&[0; 200], 100).map_err(|e| e.code),
            Err("wasm-too-large")
        );
    }
}
