use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub struct FrameLog {
    expect_chunks: usize,
    warmup: Duration,
    measure: Duration,
    out: PathBuf,
    ready_at: Option<Instant>,
    started: Option<Instant>,
    last: Option<Instant>,
    times_ms: Vec<f32>,
    cpu_start: f64,
}

pub fn env_number(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn cpu_seconds() -> f64 {
    let Ok(stat) = std::fs::read_to_string("/proc/self/stat") else {
        return 0.0;
    };
    let Some(rest) = stat.rsplit_once(')').map(|(_, rest)| rest) else {
        return 0.0;
    };
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let ticks = |i: usize| {
        fields
            .get(i)
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    (ticks(11) + ticks(12)) / 100.0
}

impl FrameLog {
    pub fn from_env() -> Option<Self> {
        let out = std::env::var_os("MAKO_BENCH_OUT")?;
        Some(Self {
            expect_chunks: env_number("MAKO_BENCH_CHUNKS", 1) as usize,
            warmup: Duration::from_secs(env_number("MAKO_BENCH_WARMUP", 10)),
            measure: Duration::from_secs(env_number("MAKO_BENCH_SECONDS", 30)),
            out: PathBuf::from(out),
            ready_at: None,
            started: None,
            last: None,
            times_ms: Vec::new(),
            cpu_start: 0.0,
        })
    }

    pub fn frame(&mut self, now: Instant, chunks_loaded: usize, mesh_queue_empty: bool) -> bool {
        let ready = match self.ready_at {
            Some(at) => at,
            None => {
                if chunks_loaded >= self.expect_chunks && mesh_queue_empty {
                    self.ready_at = Some(now);
                }
                return false;
            }
        };
        if self.started.is_none() {
            if now.duration_since(ready) < self.warmup {
                return false;
            }
            self.started = Some(now);
            self.last = Some(now);
            self.cpu_start = cpu_seconds();
            return false;
        }
        if let Some(last) = self.last.replace(now) {
            self.times_ms
                .push(now.duration_since(last).as_secs_f32() * 1e3);
        }
        let started = self.started.unwrap_or(now);
        if now.duration_since(started) < self.measure {
            return false;
        }
        self.write(now.duration_since(started));
        true
    }

    fn write(&self, wall: Duration) {
        let cpu = cpu_seconds() - self.cpu_start;
        let mut text = String::new();
        let _ = writeln!(
            text,
            "# wall_s={:.3} cpu_s={cpu:.3} rss_kb={}",
            wall.as_secs_f64(),
            mako_sysmem::peak_memory().unwrap_or(0) / 1024
        );
        for t in &self.times_ms {
            let _ = writeln!(text, "{t:.4}");
        }
        if let Err(error) = std::fs::write(&self.out, text) {
            log::error!("cannot write the frame log {}: {error}", self.out.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log(out: &str) -> FrameLog {
        FrameLog {
            expect_chunks: 4,
            warmup: Duration::from_secs(2),
            measure: Duration::from_secs(3),
            out: std::env::temp_dir().join(out),
            ready_at: None,
            started: None,
            last: None,
            times_ms: Vec::new(),
            cpu_start: 0.0,
        }
    }

    #[test]
    fn waits_for_chunks_and_an_empty_mesh_queue_then_warms_up_then_measures() {
        let name = format!("mako-framelog-test-{}.txt", std::process::id());
        let mut log = log(&name);
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        assert!(!log.frame(at(0), 3, true));
        assert!(!log.frame(at(10), 4, false));
        assert!(log.ready_at.is_none());
        assert!(!log.frame(at(20), 4, true));
        assert!(!log.frame(at(1000), 4, true));
        assert!(log.started.is_none());
        assert!(!log.frame(at(2020), 4, true));
        assert!(log.started.is_some());
        assert!(log.times_ms.is_empty());
        assert!(!log.frame(at(2520), 4, true));
        assert!(!log.frame(at(3020), 4, true));
        assert_eq!(log.times_ms, vec![500.0, 500.0]);
        assert!(log.frame(at(5020), 4, true));
        let text = std::fs::read_to_string(&log.out).unwrap();
        let _ = std::fs::remove_file(&log.out);
        assert!(text.starts_with("# wall_s=3.000 cpu_s="));
        assert_eq!(text.lines().count(), 1 + 3);
    }
}
