//! The mouse motion waiting to turn the view.
//!
//! A mouse reports up to 8000 times a second. The real client adds the reports up and turns the
//! player once a frame (`1.21.11-mouse-look`); a turn per report rounds yaw and pitch differently
//! and costs a lookup, a clamp and a boat check each time.

#[derive(Debug, Default)]
pub struct MouseLook {
    moved: (f64, f64),
}

impl MouseLook {
    pub fn add(&mut self, dx: f64, dy: f64) {
        self.moved.0 += dx;
        self.moved.1 += dy;
    }

    /// The motion since the last call, none when it adds up to nothing.
    pub fn take(&mut self) -> Option<(f64, f64)> {
        let moved = std::mem::take(&mut self.moved);
        (moved != (0.0, 0.0)).then_some(moved)
    }

    /// Forgets the motion, so that it does not turn the view later.
    pub fn clear(&mut self) {
        self.moved = (0.0, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_options::GameOptions;
    use crate::v774_controls::Controls;
    use crate::v774_player::LocalPlayer;
    use crate::v774_settings::Setting;
    use mako_protocol::v774::hud::clientbound::PlayerRotation;

    fn turned(moves: &[(f64, f64)]) -> (u32, u32) {
        let controls = Controls::new(&GameOptions::default());
        let mut player = LocalPlayer::new();
        for &(dx, dy) in moves {
            let (yaw, pitch) = controls.look(dx, dy);
            player.turn(yaw, pitch);
        }
        (player.yaw().to_bits(), player.pitch().to_bits())
    }

    #[test]
    fn many_small_moves_turn_the_player_once_by_their_sum() {
        let mut look = MouseLook::default();
        // An 8000 Hz mouse over one frame at 60 FPS, then half counts as Wayland reports them.
        for i in 0..133 {
            look.add(f64::from(i % 4), -1.0);
        }
        for _ in 0..133 {
            look.add(0.5, 0.25);
        }
        let sum = look.take().unwrap();
        assert_eq!(sum, (198.0 + 66.5, -133.0 + 33.25));
        assert_eq!(look.take(), None);
        // The reports of a fast flick turn the player as one move of their sum does, which is not
        // the number a turn per report ends at.
        let reports = vec![(1.0, 0.0); 1000];
        for &(dx, dy) in &reports {
            look.add(dx, dy);
        }
        let once = turned(&[(1000.0, 0.0)]);
        assert_eq!(turned(&[look.take().unwrap()]), once);
        assert_ne!(turned(&reports), once);
    }

    /// Frames of the real client with up to 1000 reports each: the look after every frame, bit for
    /// bit, at six sensitivities, inverted, through a spyglass, far around and in slow frames.
    #[test]
    fn the_view_turns_like_the_real_client_bit_for_bit() {
        const SCENES: [&str; 14] = [
            "sens_0",
            "sens_10",
            "sens_25",
            "sens_50",
            "sens_73",
            "sens_100",
            "invert_x",
            "invert_y",
            "invert_both",
            "far_yaw",
            "pitch_ends",
            "slow_frames",
            "spyglass",
            "spyglass_max",
        ];
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../mako-difftest");
        let read = |path: std::path::PathBuf| -> serde_json::Value {
            let bytes = std::fs::read(&path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
            serde_json::from_slice(&bytes).unwrap()
        };
        let scenarios = folder.join("scenarios/1.21.11-mouse-look");
        let bits = |value: &serde_json::Value| {
            f32::from_bits(u32::from_str_radix(value.as_str().unwrap(), 16).unwrap())
        };
        let mut compared = 0;
        for name in SCENES {
            let trace = read(folder.join(format!("traces/1.21.11-mouse-look/{name}.json")));
            let path = std::fs::read_dir(&scenarios)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .find(|path| path.to_string_lossy().ends_with(&format!("_{name}.json")))
                .unwrap();
            let scenario = &read(path)["look"];
            let mut options = GameOptions::default();
            options.sensitivity = scenario["sensitivity"].as_f64().unwrap_or(0.5) as f32;
            options.invert_mouse = scenario["invert_y"] == true;
            if scenario["invert_x"] == true {
                options.modern.toggle(Setting::InvertMouseX);
            }
            let controls = Controls::new(&options);
            let slow = if name.starts_with("spyglass") {
                0.125
            } else {
                1.0
            };
            let ticks = trace["ticks"].as_array().unwrap();
            let frames: Vec<_> = ticks
                .iter()
                .filter_map(|tick| tick["look"].as_array())
                .flatten()
                .collect();
            for pair in frames.windows(2) {
                let Some(fed) = pair[0]["fed"].as_u64() else {
                    continue;
                };
                let mut player = LocalPlayer::new();
                player.apply_rotation(&PlayerRotation {
                    yaw: bits(&pair[0]["yaw"]),
                    relative_yaw: false,
                    pitch: bits(&pair[0]["pitch"]),
                    relative_pitch: false,
                });
                let mut look = MouseLook::default();
                for report in scenario["frames"][fed as usize]["events"]
                    .as_array()
                    .unwrap()
                {
                    look.add(report[0].as_f64().unwrap(), report[1].as_f64().unwrap());
                }
                if let Some((dx, dy)) = look.take() {
                    let (yaw, pitch) = controls.look(dx * slow, dy * slow);
                    player.turn(yaw, pitch);
                }
                let ours = [player.yaw(), player.pitch()].map(f32::to_bits);
                let real = [bits(&pair[1]["yaw"]), bits(&pair[1]["pitch"])].map(f32::to_bits);
                assert_eq!(ours, real, "{name}: frame {fed}");
                compared += 1;
            }
        }
        assert!(compared > 800, "{compared}");
    }

    #[test]
    fn a_dropped_move_never_comes_back() {
        let mut look = MouseLook::default();
        look.add(500.0, 20.0);
        look.clear();
        assert_eq!(look.take(), None);
        look.add(3.0, 0.0);
        look.add(-3.0, 0.0);
        assert_eq!(look.take(), None);
        look.add(0.0, 2.0);
        assert_eq!(look.take(), Some((0.0, 2.0)));
    }
}
