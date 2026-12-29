//! Items in use in first person against the item matrix the real 1.21.11 client built for the
//! recorded frames (scenarios `1.21.11-hand-use`), in the right hand and in the off hand.

use std::error::Error;

use mako_render::first_person::{Bobbing, HandPose, HandStyle, HandUse};
use mako_render::v774::use_arms::SpearUse;

#[test]
fn an_item_in_use_sits_where_the_real_client_puts_it_1_21_11() -> Result<(), Box<dyn Error>> {
    let mut seen = std::collections::BTreeSet::new();
    for line in include_str!("../traces/1.21.11-hand-use/use.txt").lines() {
        if line.starts_with('#') {
            continue;
        }
        let mut words = line.split(' ');
        let pose = words.next().ok_or("pose")?;
        let left = words.next().ok_or("hand")? == "left";
        let numbers = words
            .map(str::parse::<f32>)
            .collect::<Result<Vec<_>, _>>()?;
        let [used, partial, matrix @ ..] = numbers.as_slice() else {
            return Err(format!("short line: {line}").into());
        };
        let ticks = used + partial;
        let using = match pose {
            "crossbow" => HandUse::Crossbow {
                drawn: ticks,
                charge: 25.0,
            },
            "loaded" => HandUse::Loaded,
            "trident" => HandUse::Trident { drawn: ticks },
            "spin" => HandUse::Spin,
            "brush" => HandUse::Brush {
                remaining: 200.0 - ticks + 1.0,
            },
            other => return Err(format!("unknown pose {other}").into()),
        };
        // The hand starts at the bottom when a charge starts and rises 0.4 a tick.
        let lowered = if matches!(pose, "crossbow" | "trident") {
            let at = |tick: f32| (0.4 * tick).min(1.0);
            1.0 - (at(used - 1.0) + (at(*used) - at(used - 1.0)) * partial)
        } else {
            0.0
        };
        let ours = HandPose {
            left,
            style: HandStyle::default(),
            lowered,
            swing: 0.0,
            bobbing: Bobbing::default(),
            using,
            sway: [0.0; 2],
            pitch: 0.0,
        }
        .item_modern()
        .transpose()
        .to_cols_array();
        for (index, (ours, real)) in ours.iter().zip(matrix).enumerate() {
            assert!(
                (ours - real).abs() < 2e-4,
                "{pose} left {left} at {ticks}, value {index}: ours {ours}, real {real}"
            );
        }
        seen.insert((pose.to_string(), left));
    }
    assert_eq!(seen.len(), 8, "{seen:?}");
    Ok(())
}

#[test]
fn a_spear_sits_and_stabs_where_the_real_client_puts_it_1_21_11() -> Result<(), Box<dyn Error>> {
    // The windows of the two spears, each with the delay on top.
    let windows = |ticks: f32, [delay, dismount, knockback, damage]: [f32; 4]| {
        HandUse::Spear(SpearUse {
            ticks,
            delay,
            dismount,
            knockback,
            damage,
        })
    };
    let mut seen = std::collections::BTreeSet::new();
    for line in include_str!("../traces/1.21.11-hand-use/spear.txt").lines() {
        if line.starts_with('#') {
            continue;
        }
        let mut words = line.split(' ');
        let pose = words.next().ok_or("pose")?;
        let left = words.next().ok_or("hand")? == "left";
        let numbers = words
            .map(str::parse::<f32>)
            .collect::<Result<Vec<_>, _>>()?;
        let [used, partial, matrix @ ..] = numbers.as_slice() else {
            return Err(format!("short line: {line}").into());
        };
        let ticks = used + partial;
        let using = match pose {
            "netherite" => windows(ticks, [8.0, 58.0, 118.0, 183.0]),
            "wooden" => windows(ticks, [15.0, 115.0, 215.0, 315.0]),
            "netherite_stab" => HandUse::Stab {
                progress: ticks / 23.0,
            },
            "wooden_stab" => HandUse::Stab {
                progress: ticks / 13.0,
            },
            other => return Err(format!("unknown pose {other}").into()),
        };
        let ours = HandPose {
            left,
            using,
            ..HandPose::default()
        }
        .item_modern()
        .transpose()
        .to_cols_array();
        // The spear turns by 90 degrees within half a tick, and the recorded partial tick is rounded.
        let near = if matches!(pose, "netherite" | "wooden") && (4.9..9.3).contains(&ticks) {
            0.02
        } else {
            0.003
        };
        for (index, (ours, real)) in ours.iter().zip(matrix).enumerate() {
            assert!(
                (ours - real).abs() < near,
                "{pose} left {left} at {ticks}, value {index}: ours {ours}, real {real}"
            );
        }
        seen.insert((pose.to_string(), left));
    }
    assert_eq!(seen.len(), 5, "{seen:?}");
    Ok(())
}
