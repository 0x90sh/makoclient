//! The Minecraft files download as the Play page shows it. The rules follow `launcher/files-ui.js`
//! (`filesView`, `rate`, `timeLeft`) and `renderGameFiles` / `launchLabel` in `launcher/app.js`. Pure data in,
//! pure data out.

use std::collections::VecDeque;
use std::fmt::Write;
use std::time::{Duration, Instant};

use mako_launcher_core::download::{DownloadPhase, Progress};

const MB: f64 = 1024.0 * 1024.0;
/// The speed is measured over the last five seconds.
const WINDOW: Duration = Duration::from_millis(5000);
const SAMPLES: usize = 20;

/// The line in the corner of the scene.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub title: String,
    pub detail: String,
    /// The time left, empty while it is not known.
    pub left: String,
    /// None for a failure: there is no bar.
    pub percent: Option<u8>,
    pub failed: bool,
}

pub fn running(progress: &Progress) -> bool {
    matches!(progress, Progress::Running { .. })
}

pub fn failed(progress: &Progress) -> bool {
    matches!(progress, Progress::Failed { .. })
}

fn step(phase: DownloadPhase) -> &'static str {
    match phase {
        DownloadPhase::Manifest => "Asking Mojang for the file list",
        DownloadPhase::VersionMeta => "Reading the version file list",
        DownloadPhase::ClientJar => "The game's textures and models",
        DownloadPhase::AssetIndex => "Reading the list of sounds and languages",
        DownloadPhase::AssetObjects => "Sounds, music and languages",
        DownloadPhase::Java => "Java from Mojang, used once",
        DownloadPhase::Reports => "Building the block list with Java, one time",
    }
}

fn time_left(seconds: f64) -> Option<String> {
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    Some(if seconds < 60.0 {
        format!("{} s left", seconds.ceil().max(1.0))
    } else {
        format!("{} min left", (seconds / 60.0).ceil())
    })
}

/// None when nothing is to be shown for this progress.
pub fn view(progress: &Progress, speed: f64) -> Option<View> {
    match progress {
        Progress::Failed { message, .. } => Some(View {
            title: "Could not download Minecraft".to_owned(),
            detail: message.clone(),
            left: String::new(),
            percent: None,
            failed: true,
        }),
        Progress::Running {
            version,
            phase,
            bytes_done,
            bytes_total,
            percent,
            ..
        } => {
            // The long step is the sounds: there the numbers say more than its name.
            let mut detail = if *phase == DownloadPhase::AssetObjects && *bytes_total > 0 {
                String::new()
            } else {
                String::from(step(*phase))
            };
            if *bytes_total > 0 {
                if !detail.is_empty() {
                    detail.push_str(", ");
                }
                let (done, total) = (*bytes_done as f64 / MB, *bytes_total as f64 / MB);
                let _ = write!(detail, "{done:.0} of {total:.0} MB");
            }
            let mut left = String::new();
            if speed > 0.0 {
                let _ = write!(detail, ", {:.1} MB/s", speed / MB);
                let bytes = bytes_total.saturating_sub(*bytes_done);
                left = time_left(bytes as f64 / speed).unwrap_or_default();
            }
            Some(View {
                title: format!("Downloading Minecraft {version}, only once"),
                detail,
                left,
                percent: Some(*percent),
                failed: false,
            })
        }
        _ => None,
    }
}

/// The Play button's label while the files download: the percentage only counts during the big step.
pub fn label(progress: &Progress) -> Option<String> {
    match progress {
        Progress::Running {
            phase: DownloadPhase::AssetObjects,
            percent,
            ..
        } => Some(format!("Downloading… {percent}%")),
        Progress::Running { .. } => Some("Downloading…".to_owned()),
        _ => None,
    }
}

/// Bytes per second over the last few seconds of the asset step. Fed once per poll; keeps at most
/// `SAMPLES` points and never allocates after the first fill.
#[derive(Debug)]
pub struct Speed {
    samples: VecDeque<(Instant, u64)>,
}

impl Default for Speed {
    fn default() -> Self {
        Self {
            samples: VecDeque::with_capacity(SAMPLES + 1),
        }
    }
}

impl Speed {
    pub fn update(&mut self, progress: &Progress, now: Instant) -> f64 {
        let Progress::Running {
            phase: DownloadPhase::AssetObjects,
            bytes_done,
            ..
        } = progress
        else {
            self.samples.clear();
            return 0.0;
        };
        if self.samples.back().map(|sample| sample.1) != Some(*bytes_done) {
            if self.samples.len() == SAMPLES {
                self.samples.pop_front();
            }
            self.samples.push_back((now, *bytes_done));
        }
        let mut recent = self
            .samples
            .iter()
            .filter(|(at, _)| now.saturating_duration_since(*at) <= WINDOW);
        let (Some(first), Some(last)) = (recent.next(), recent.next_back().or(self.samples.back()))
        else {
            return 0.0;
        };
        if last.0 <= first.0 || last.1 <= first.1 {
            return 0.0;
        }
        (last.1 - first.1) as f64 / last.0.duration_since(first.0).as_secs_f64()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running_at(phase: DownloadPhase, bytes_done: u64) -> Progress {
        Progress::Running {
            version: "1.8.9".into(),
            phase,
            done: 420,
            total: 726,
            bytes_done,
            bytes_total: 104_857_600,
            percent: 45,
        }
    }

    fn shown(progress: &Progress, speed: f64) -> View {
        view(progress, speed).unwrap_or_else(|| panic!("no view for {progress:?}"))
    }

    #[test]
    fn the_asset_step_shows_files_bytes_speed_and_time_left() {
        let view = shown(
            &running_at(DownloadPhase::AssetObjects, 44_040_192),
            2.0 * MB,
        );
        assert_eq!(view.title, "Downloading Minecraft 1.8.9, only once");
        assert_eq!(view.detail, "42 of 100 MB, 2.0 MB/s");
        assert_eq!(view.left, "29 s left");
        assert_eq!(view.percent, Some(45));
        assert!(!view.failed);
    }

    #[test]
    fn other_steps_say_what_they_do() {
        let mut progress = running_at(DownloadPhase::ClientJar, 0);
        if let Progress::Running { bytes_total, .. } = &mut progress {
            *bytes_total = 0;
        }
        let view = shown(&progress, 0.0);
        assert_eq!(view.detail, "The game's textures and models");
        assert_eq!(view.left, "");
        let view = shown(&running_at(DownloadPhase::ClientJar, 44_040_192), 0.0);
        assert_eq!(view.detail, "The game's textures and models, 42 of 100 MB");
    }

    #[test]
    fn a_failure_shows_the_message_without_a_bar() {
        let progress = Progress::Failed {
            version: "1.8.9".into(),
            message: "network error".into(),
        };
        let shown = shown(&progress, 0.0);
        assert_eq!(shown.title, "Could not download Minecraft");
        assert_eq!(shown.detail, "network error");
        assert!(shown.percent.is_none() && shown.failed);
        assert!(view(&Progress::Idle, 0.0).is_none());
        assert!(view(&Progress::Cancelled, 0.0).is_none());
    }

    #[test]
    fn time_left_counts_seconds_then_minutes() {
        assert_eq!(time_left(0.2).as_deref(), Some("1 s left"));
        assert_eq!(time_left(59.0).as_deref(), Some("59 s left"));
        assert_eq!(time_left(61.0).as_deref(), Some("2 min left"));
        assert_eq!(time_left(f64::INFINITY), None);
    }

    #[test]
    fn the_button_label_shows_a_percentage_only_for_the_asset_step() {
        assert_eq!(
            label(&running_at(DownloadPhase::AssetObjects, 1)).as_deref(),
            Some("Downloading… 45%")
        );
        assert_eq!(
            label(&running_at(DownloadPhase::ClientJar, 1)).as_deref(),
            Some("Downloading…")
        );
        assert_eq!(label(&Progress::Idle), None);
    }

    #[test]
    fn speed_is_measured_over_the_recent_samples() {
        let mut speed = Speed::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let assets = |bytes| running_at(DownloadPhase::AssetObjects, bytes);
        assert_eq!(speed.update(&assets(0), at(0)), 0.0);
        let rate = speed.update(&assets(1_048_576), at(500));
        assert!((rate - 2.0 * MB).abs() < 1.0);
        // The same byte count again adds no sample, so the rate stays.
        let again = speed.update(&assets(1_048_576), at(900));
        assert!((again - 2.0 * MB).abs() < 1.0);
        // Leaving the asset step forgets everything.
        assert_eq!(
            speed.update(&running_at(DownloadPhase::Reports, 1_048_576), at(1000)),
            0.0
        );
        assert!(speed.samples.is_empty());
    }
}
