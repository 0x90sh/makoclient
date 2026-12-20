//! Debug builds only: fit joint pivots and angles against the real client's frames without a rebuild.
//!
//! `MAKO_POSE_OVERRIDE=<file>` names a text file read once. Each line is
//! `<mob>@<state> <part> px py pz rx ry rz` where the state is one of `sit sleep lie hang ride any`
//! and every value is `-` (keep), a number (replace) or `d<number>` (add to the value the model has).
//! `#` starts a comment. Release builds have no code for this.
//!
//! `MAKO_POSE_INLINE` holds the same rows on one line for CI runs that cannot name a file: rows are
//! separated by `,`, fields by `:`, and each row reads `<tag>:<mob>+<state>:<part>:px:py:pz:rx:ry:rz`
//! (`+` in place of `@`). A row applies when its tag is `all` or the running shot scenario's file name
//! (`MAKO_SHOT_SCENARIO`) ends with `_<tag>.json`, so one run can render several variants.

use crate::player_model::Joint;

/// Applies the override lines for `mob` in `state` to the joints; `names` gives the part names in joint order.
#[cfg(any(debug_assertions, feature = "dev"))]
pub fn apply<'a>(
    mob: &str,
    state: &str,
    joints: &mut [Joint],
    names: impl Iterator<Item = &'a str>,
) {
    use std::sync::OnceLock;
    type Value = Option<(f32, bool)>;
    type Row = (String, String, [Value; 6]);
    static INLINE: OnceLock<Vec<(String, Row)>> = OnceLock::new();
    static ROWS: OnceLock<Vec<Row>> = OnceLock::new();
    let rows = ROWS.get_or_init(|| {
        let Ok(path) = std::env::var("MAKO_POSE_OVERRIDE") else {
            return Vec::new();
        };
        let text = std::fs::read_to_string(path).unwrap_or_default();
        text.lines()
            .filter_map(|line| {
                let line = line.split('#').next()?.trim();
                let mut it = line.split_whitespace();
                let who = it.next()?.to_string();
                let part = it.next()?.to_string();
                let mut v: [Value; 6] = [None; 6];
                for slot in &mut v {
                    *slot = it.next().and_then(|t| match t.strip_prefix('d') {
                        Some(rest) => rest.parse::<f32>().ok().map(|x| (x, true)),
                        None => t.parse::<f32>().ok().map(|x| (x, false)),
                    });
                }
                Some((who, part, v))
            })
            .collect()
    });
    let inline = INLINE.get_or_init(|| {
        let Ok(text) = std::env::var("MAKO_POSE_INLINE") else {
            return Vec::new();
        };
        let scenario = std::env::var("MAKO_SHOT_SCENARIO").unwrap_or_default();
        text.split(',')
            .filter_map(|row| {
                let mut it = row.split(':');
                let tag = it.next()?;
                if tag != "all" && !scenario.ends_with(&format!("_{tag}.json")) {
                    return None;
                }
                let who = it.next()?.replace('+', "@");
                let part = it.next()?.to_string();
                let mut v: [Value; 6] = [None; 6];
                for slot in &mut v {
                    *slot = it.next().and_then(|t| match t.strip_prefix('d') {
                        Some(rest) => rest.parse::<f32>().ok().map(|x| (x, true)),
                        None => t.parse::<f32>().ok().map(|x| (x, false)),
                    });
                }
                Some((tag.to_string(), (who, part, v)))
            })
            .collect()
    });
    if rows.is_empty() && inline.is_empty() {
        return;
    }
    let names: Vec<&str> = names.collect();
    for (who, part, v) in rows.iter().chain(inline.iter().map(|(_, row)| row)) {
        let (name, st) = who.split_once('@').unwrap_or((who, "any"));
        if name != mob || (st != "any" && st != state) {
            continue;
        }
        let Some(i) = names.iter().position(|n| n == part) else {
            continue;
        };
        let Some(joint) = joints.get_mut(i) else {
            continue;
        };
        for k in 0..3 {
            if let Some((x, delta)) = v[k] {
                joint.pivot[k] = if delta { joint.pivot[k] + x } else { x };
            }
            if let Some((x, delta)) = v[3 + k] {
                joint.angles[k] = if delta { joint.angles[k] + x } else { x };
            }
        }
    }
}

#[cfg(not(any(debug_assertions, feature = "dev")))]
#[inline(always)]
pub fn apply<'a>(_: &str, _: &str, _: &mut [Joint], _: impl Iterator<Item = &'a str>) {}
