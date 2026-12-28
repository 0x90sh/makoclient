//! What machine the game runs on, and the settings a first start gets there. A player's own
//! settings are never changed: only keys that the options file does not have yet are filled in,
//! and only while the client has never saved that file.

use std::path::Path;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::game_options::GameOptions;

const GIB: u64 = 1 << 30;
const MAX_FILE_BYTES: u64 = 1 << 20;
const FULL_HD_PIXELS: u64 = 1920 * 1200;
const HIGH_DPI_PIXELS: u64 = 4_500_000;
const BATTERY_POLL: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuKind {
    Discrete,
    Integrated,
    Virtual,
    Software,
    Unknown,
}

impl From<wgpu::DeviceType> for GpuKind {
    fn from(kind: wgpu::DeviceType) -> Self {
        match kind {
            wgpu::DeviceType::DiscreteGpu => Self::Discrete,
            wgpu::DeviceType::IntegratedGpu => Self::Integrated,
            wgpu::DeviceType::VirtualGpu => Self::Virtual,
            wgpu::DeviceType::Cpu => Self::Software,
            wgpu::DeviceType::Other => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    pub gpu: GpuKind,
    pub gpu_name: String,
    pub ram: Option<u64>,
    pub cores: usize,
    /// As of the last look, see [`on_battery`].
    pub on_battery: bool,
    /// Physical pixels of the monitor the game opens on.
    pub screen: Option<(u32, u32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    Minimal,
    Low,
    Standard,
}

impl Machine {
    /// Reads a few small system files, once at start.
    pub fn detect(adapter: &wgpu::AdapterInfo, screen: Option<(u32, u32)>) -> Self {
        Self {
            gpu: adapter.device_type.into(),
            gpu_name: adapter.name.clone(),
            ram: mako_sysmem::total_memory(),
            cores: std::thread::available_parallelism().map_or(1, |n| n.get()),
            on_battery: on_battery(),
            screen,
        }
    }

    fn software(&self) -> bool {
        let name = self.gpu_name.to_ascii_lowercase();
        self.gpu == GpuKind::Software
            || [
                "llvmpipe",
                "lavapipe",
                "softpipe",
                "swiftshader",
                "basic render",
            ]
            .iter()
            .any(|part| name.contains(part))
    }

    fn pixels(&self) -> u64 {
        self.screen
            .map_or(0, |(width, height)| u64::from(width) * u64::from(height))
    }

    /// The battery does not lower the tier: it would stay lowered after the charger is back.
    pub fn tier(&self) -> Tier {
        let name = self.gpu_name.to_ascii_lowercase();
        if self.software() || board_gpu(&name) || self.ram.is_some_and(|ram| ram < GIB * 5 / 2) {
            return Tier::Minimal;
        }
        let strikes = [
            old_gpu(&name),
            // A "4 GB" machine reports less than 4 GiB, more so when the iGPU takes its share.
            self.ram.is_some_and(|ram| ram < GIB * 9 / 2),
            self.cores <= 2,
        ]
        .into_iter()
        .filter(|&strike| strike)
        .count();
        match strikes {
            0 => Tier::Standard,
            1 => Tier::Low,
            _ => Tier::Minimal,
        }
    }

    fn render_scale(&self) -> u8 {
        let large = self.pixels() > FULL_HD_PIXELS;
        match self.tier() {
            _ if self.software() => 50,
            Tier::Minimal if large => 60,
            Tier::Minimal => 70,
            Tier::Low if large && self.gpu != GpuKind::Discrete => 80,
            Tier::Standard
                if self.gpu == GpuKind::Integrated
                    && self.pixels() >= HIGH_DPI_PIXELS
                    && !strong_integrated(&self.gpu_name.to_ascii_lowercase()) =>
            {
                80
            }
            Tier::Low | Tier::Standard => 100,
        }
    }

    /// The `options.txt` lines a first start on this machine gets on top of the defaults.
    pub fn first_start_lines(&self) -> String {
        let mut lines = match self.tier() {
            Tier::Standard => String::new(),
            Tier::Low => "renderDistance:8\nrenderClouds:fast\nparticles:1\n\
                          makoChunkCacheMiB:128\n"
                .to_string(),
            Tier::Minimal => "renderDistance:6\nfancyGraphics:false\nao:0\nrenderClouds:false\n\
                              particles:2\nentityShadows:false\nmakoAnimatedTextures:false\n\
                              makoEntityDistance:48\nmaxFps:60\nmakoChunkCacheMiB:64\n"
                .to_string(),
        };
        let scale = self.render_scale();
        if scale < 100 {
            lines.push_str(&format!("makoRenderScale:{scale}\n"));
        }
        lines
    }
}

/// Whether the machine ran on its battery a few seconds ago, cheap enough to ask every frame. Some
/// laptops take milliseconds to answer, so a thread asks the system; the first call starts it and
/// says no.
pub fn on_battery() -> bool {
    static START: Once = Once::new();
    static ON_BATTERY: AtomicBool = AtomicBool::new(false);
    START.call_once(|| {
        let spawned = std::thread::Builder::new()
            .name("mako-battery".into())
            .spawn(|| {
                mako_sysmem::background::lower_current_thread();
                loop {
                    ON_BATTERY.store(mako_sysmem::power::on_battery(), Ordering::Relaxed);
                    std::thread::sleep(BATTERY_POLL);
                }
            });
        if let Err(error) = spawned {
            log::warn!("cannot watch the battery: {error}");
        }
    });
    ON_BATTERY.load(Ordering::Relaxed)
}

/// The graphics of single-board computers such as the Raspberry Pi.
fn board_gpu(name: &str) -> bool {
    ["v3d", "videocore", "vc4", "mali-4", "mali-t"]
        .iter()
        .any(|part| name.contains(part))
}

fn old_gpu(name: &str) -> bool {
    if [
        "mali",
        "powervr",
        "radeon r2",
        "radeon r3",
        "radeon r4",
        "radeon r5 graphics",
        "intel gma",
    ]
    .iter()
    .any(|part| name.contains(part))
    {
        return true;
    }
    // "HD Graphics", bare or with four digits, is 2015 or older; three digits are newer.
    let Some((_, model)) = name.split_once("hd graphics") else {
        return false;
    };
    let digits = model
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .count();
    name.contains("intel") && !name.contains("uhd") && digits != 3
}

fn strong_integrated(name: &str) -> bool {
    ["apple", "680m", "780m", "880m", "890m", "arc"]
        .iter()
        .any(|part| name.contains(part))
}

/// A start on which the client has never saved the options. Probe before anything saves them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstStart {
    existing: String,
}

impl FirstStart {
    /// `MAKO_HW_DEFAULTS=0` turns the machine's defaults off.
    pub fn probe(path: Option<&Path>) -> Option<Self> {
        if std::env::var_os("MAKO_HW_DEFAULTS").is_some_and(|v| v == "0") {
            return None;
        }
        Self::read(path?)
    }

    fn read(path: &Path) -> Option<Self> {
        let existing = match std::fs::metadata(path) {
            Ok(meta) if meta.len() > MAX_FILE_BYTES => return None,
            Ok(_) => String::from_utf8_lossy(&std::fs::read(path).ok()?).into_owned(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(_) => return None,
        };
        // The client writes every key, `fov` first. The launcher's Quick setup writes only a
        // few, and those keep their values.
        let saved = existing.lines().any(|line| line.starts_with("fov:"));
        (!saved).then_some(Self { existing })
    }

    pub fn apply(&self, options: &mut GameOptions, machine: &Machine) -> Tier {
        options.apply_lines_to_both(&missing(&self.existing, &machine.first_start_lines()));
        machine.tier()
    }
}

fn missing(existing: &str, lines: &str) -> String {
    let key = |line: &str| line.split_once(':').map(|(key, _)| key.to_string());
    let have: Vec<String> = existing.lines().filter_map(key).collect();
    lines
        .lines()
        .filter(|line| key(line).is_some_and(|k| !have.contains(&k)))
        .map(|line| format!("{line}\n"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(gpu: GpuKind, name: &str, gib: u64, cores: usize) -> Machine {
        Machine {
            gpu,
            gpu_name: name.into(),
            ram: Some(gib * GIB - GIB / 4),
            cores,
            on_battery: false,
            screen: Some((1920, 1080)),
        }
    }

    #[test]
    fn tiers_follow_the_weakest_parts() {
        use GpuKind::{Discrete, Integrated, Software, Unknown};
        let cases = [
            (Discrete, "NVIDIA GeForce RTX 3060", 16, 12, Tier::Standard),
            (
                Integrated,
                "AMD Radeon Graphics (RADV RENOIR)",
                16,
                12,
                Tier::Standard,
            ),
            (
                Integrated,
                "Intel(R) UHD Graphics 620",
                8,
                8,
                Tier::Standard,
            ),
            (Integrated, "Intel(R) HD Graphics 620", 8, 4, Tier::Standard),
            (Integrated, "Intel(R) HD Graphics 4000", 8, 4, Tier::Low),
            (Integrated, "Intel(R) HD Graphics", 8, 4, Tier::Low),
            (Integrated, "Intel(R) UHD Graphics 620", 4, 8, Tier::Low),
            (Integrated, "Intel(R) HD Graphics 4000", 4, 4, Tier::Minimal),
            (Discrete, "NVIDIA GeForce GT 710", 4, 2, Tier::Minimal),
            (Integrated, "V3D 7.1.7", 8, 4, Tier::Minimal),
            (Software, "llvmpipe (LLVM 19)", 32, 16, Tier::Minimal),
            (Unknown, "SwiftShader Device", 32, 16, Tier::Minimal),
            (Integrated, "Apple M1", 8, 8, Tier::Standard),
            (
                Integrated,
                "Intel(R) Iris(R) Xe Graphics",
                2,
                8,
                Tier::Minimal,
            ),
        ];
        for (gpu, name, gib, cores, tier) in cases {
            assert_eq!(
                machine(gpu, name, gib, cores).tier(),
                tier,
                "{name} {gib} {cores}"
            );
        }
    }

    #[test]
    fn a_standard_machine_keeps_the_defaults() {
        let m = machine(GpuKind::Discrete, "Radeon RX 6700", 16, 12);
        assert_eq!(m.first_start_lines(), "");
        let mut unplugged = m.clone();
        unplugged.on_battery = true;
        assert_eq!(unplugged.first_start_lines(), "");
    }

    #[test]
    fn large_screens_lower_the_render_scale_of_integrated_graphics_only() {
        let mut m = machine(GpuKind::Integrated, "Intel(R) Iris(R) Plus Graphics", 16, 8);
        m.screen = Some((2880, 1800));
        assert_eq!(m.first_start_lines(), "makoRenderScale:80\n");
        m.gpu_name = "Apple M2".into();
        assert_eq!(m.first_start_lines(), "");
        m.gpu = GpuKind::Discrete;
        assert_eq!(m.first_start_lines(), "");
    }

    #[test]
    fn the_lines_are_read_by_the_options() {
        let m = machine(GpuKind::Software, "llvmpipe", 4, 2);
        let mut options = GameOptions::default();
        options.apply_lines(&m.first_start_lines());
        assert_eq!(options.render_distance, 6);
        assert_eq!(options.render_scale, 50);
        assert_eq!(options.max_fps, 60);
        assert_eq!(options.chunk_cache_mib, 64);
        assert!(!options.fancy_graphics);
    }

    #[test]
    fn a_first_start_of_1_21_11_fits_both_versions_to_the_machine() {
        let m = machine(GpuKind::Software, "llvmpipe", 4, 2);
        let first = FirstStart {
            existing: "renderClouds:true\n".into(),
        };
        let mut options = GameOptions::parse(&first.existing).for_modern();
        first.apply(&mut options, &m);
        let classic = GameOptions::parse(&options.to_text());
        for options in [&options, &classic, &classic.clone().for_modern()] {
            assert_eq!(options.render_distance, 6);
            assert_eq!(options.clouds, GameOptions::parse(&first.existing).clouds);
        }
    }

    #[test]
    fn keys_already_written_keep_their_values() {
        let lines = "renderDistance:6\nao:0\n";
        assert_eq!(missing("renderDistance:16\n", lines), "ao:0\n");
        assert_eq!(missing("", lines), lines);
    }

    #[test]
    fn only_a_never_saved_file_is_a_first_start() {
        let dir = std::env::temp_dir().join(format!("mako-first-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap_or_default();
        let path = dir.join("options.txt");
        let _ = std::fs::remove_file(&path);
        assert!(FirstStart::read(&path).is_some());
        std::fs::write(&path, "renderDistance:16\n").unwrap_or_default();
        assert!(FirstStart::read(&path).is_some());
        std::fs::write(&path, GameOptions::default().to_text()).unwrap_or_default();
        assert_eq!(FirstStart::read(&path), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
