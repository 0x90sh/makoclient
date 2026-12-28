//! The parts of the processor that share an L3 cache.
//!
//! Most processors have one. A Ryzen with two chiplets has one for each, and Zen 1 and 2 have one
//! for every three or four cores. Data that a thread hands to a thread in another group travels
//! through the memory controller, which takes several times as long as within a group. So the frame
//! threads are kept together in one group, and workers join them where there is room.
//!
//! A processor with one group is left alone, and so is a process that the player or a tool limited
//! to some processors. `MAKO_CACHE_GROUPS=0` turns this off.

use std::cell::Cell;
use std::cmp::Reverse;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::cores::cores;
use crate::threads::{FrameThread, ThreadUse, usage};

#[cfg(not(any(windows, target_os = "linux")))]
use self::one_group::{keep_frame_thread_in, keep_worker_in, may_place, rank};
#[cfg(any(windows, target_os = "linux"))]
use crate::os::{keep_frame_thread_in, keep_worker_in, may_place, rank};

const FRAME_THREADS: usize = FrameThread::ALL.len();
const CHECK_EVERY: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheGroup {
    /// The hardware threads in this group, by the number the system gives them.
    pub cpus: Vec<u32>,
    /// Physical cores.
    pub cores: usize,
    /// Size of the shared cache; 0 where the system does not say.
    pub bytes: u64,
}

/// The groups this process may use, at least one. macOS names no groups, so it has one there.
pub fn cache_groups() -> &'static [CacheGroup] {
    static GROUPS: OnceLock<Vec<CacheGroup>> = OnceLock::new();
    GROUPS.get_or_init(|| {
        let found = read();
        if found.is_empty() {
            let cores = cores();
            vec![CacheGroup {
                cpus: (0..cores.logical as u32).collect(),
                cores: cores.physical,
                bytes: 0,
            }]
        } else {
            found
        }
    })
}

#[cfg(any(windows, target_os = "linux"))]
fn read() -> Vec<CacheGroup> {
    let threads = crate::cores::hardware_threads();
    group(threads, &crate::os::l3_caches(threads))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn read() -> Vec<CacheGroup> {
    Vec::new()
}

/// The systems that name no groups have nothing to choose from, so none of these does anything.
#[cfg(not(any(windows, target_os = "linux")))]
mod one_group {
    pub fn may_place() -> bool {
        false
    }

    pub fn rank(_cpus: &[u32]) -> u32 {
        0
    }

    pub fn keep_frame_thread_in(_cpus: &[u32]) {}

    pub fn keep_worker_in(_cpus: &[u32]) {}
}

/// Every frame thread calls this now and then, on itself. Tools such as Process Lasso limit a game
/// only after it has started, so the thread looks again every second.
pub(crate) fn keep_frame_thread() {
    thread_local! {
        static CHECKED: Cell<Option<Instant>> = const { Cell::new(None) };
    }
    let Some(index) = frame_group() else {
        return;
    };
    let now = Instant::now();
    if CHECKED
        .get()
        .is_some_and(|last| now.duration_since(last) < CHECK_EVERY)
    {
        return;
    }
    CHECKED.set(Some(now));
    keep_frame_thread_in(&cache_groups()[index].cpus);
}

/// Every worker of a pool of `workers` threads calls this when it starts, to run beside the frame
/// threads if the group has room for the whole pool. A worker that starts threads of its own must
/// not call it, because on Linux they would inherit the limit.
pub fn join_frame_group(workers: usize) {
    if let Some(index) = frame_group() {
        let group = &cache_groups()[index];
        if has_room(group, workers) {
            keep_worker_in(&group.cpus);
        }
    }
}

/// A line for the thread report: the groups, the one that is kept, and where the frame threads ran.
/// There is none on a processor with one group.
pub fn report() -> Option<String> {
    let groups = cache_groups();
    if groups.len() < 2 {
        return None;
    }
    let kept = frame_group().filter(|_| may_place());
    let used = FrameThread::ALL.map(|thread| (thread.name(), usage(thread)));
    Some(describe(groups, kept, &used))
}

/// The group for the frame threads, or `None` to leave every thread where the system puts it.
fn frame_group() -> Option<usize> {
    static CHOSEN: OnceLock<Option<usize>> = OnceLock::new();
    *CHOSEN.get_or_init(|| {
        if std::env::var_os("MAKO_CACHE_GROUPS").is_some_and(|value| value == "0") {
            return None;
        }
        // On Linux the count follows the limits of the thread that asks first, so it must be known
        // before a worker gets one.
        cores();
        let groups = cache_groups();
        if groups.len() < 2 {
            return None;
        }
        let ranks: Vec<u32> = groups.iter().map(|group| rank(&group.cpus)).collect();
        let index = choose(groups, &ranks)?;
        log::info!(
            "{} cache groups; the frame threads prefer group {}",
            groups.len(),
            index + 1
        );
        Some(index)
    })
}

/// The largest cache wins, then the fastest cores. A group with fewer cores than there are frame
/// threads would make them wait for each other.
fn choose(groups: &[CacheGroup], ranks: &[u32]) -> Option<usize> {
    if groups.len() < 2 {
        return None;
    }
    groups
        .iter()
        .zip(ranks)
        .enumerate()
        .filter(|(_, (group, _))| group.cores >= FRAME_THREADS)
        .max_by_key(|&(index, (group, &rank))| (group.bytes, rank, Reverse(index)))
        .map(|(index, _)| index)
}

/// Whether a whole core remains for every frame thread when each worker has a hardware thread.
fn has_room(group: &CacheGroup, workers: usize) -> bool {
    let per_core = group.cpus.len().div_ceil(group.cores.max(1));
    group.cpus.len() >= FRAME_THREADS * per_core + workers
}

fn describe(groups: &[CacheGroup], kept: Option<usize>, used: &[(&str, ThreadUse)]) -> String {
    let list: Vec<String> = groups
        .iter()
        .map(|group| format!("{} cores {} MiB", group.cores, group.bytes >> 20))
        .collect();
    let kept = kept.map_or_else(
        || "frame threads run anywhere".to_owned(),
        |index| format!("frame threads kept in group {}", index + 1),
    );
    let shares: Vec<String> = used
        .iter()
        .map(|(name, used)| {
            let shares: Vec<String> = groups
                .iter()
                .map(|group| share(group, used).to_string())
                .collect();
            format!("{name} {}", shares.join("/"))
        })
        .collect();
    format!(
        "cache groups: {}; {kept}; samples in each group in %: {}",
        list.join(", "),
        shares.join(", ")
    )
}

fn share(group: &CacheGroup, used: &ThreadUse) -> u64 {
    let inside: u64 = used
        .cpus
        .iter()
        .filter(|(cpu, _)| group.cpus.contains(cpu))
        .map(|(_, count)| count)
        .sum();
    inside * 100 / used.samples.max(1)
}

/// One L3 cache and every hardware thread of the machine that uses it.
#[cfg(any(windows, target_os = "linux", test))]
pub(crate) struct Cache {
    pub cpus: Vec<u32>,
    pub bytes: u64,
}

/// Cores without an L3 cache, such as the low-power cores of some Intel processors, are in no group.
#[cfg(any(windows, target_os = "linux", test))]
fn group(threads: &[crate::cores::HardwareThread], caches: &[Cache]) -> Vec<CacheGroup> {
    let mut groups = Vec::new();
    for cache in caches {
        let members = threads
            .iter()
            .filter(|thread| cache.cpus.contains(&thread.cpu));
        let cores: std::collections::BTreeSet<u32> =
            members.clone().map(|thread| thread.core).collect();
        if !cores.is_empty() {
            groups.push(CacheGroup {
                cpus: members.map(|thread| thread.cpu).collect(),
                cores: cores.len(),
                bytes: cache.bytes,
            });
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cores::HardwareThread;

    const MIB: u64 = 1 << 20;

    /// Processors whose cores run two threads each, numbered as Linux does it on AMD: first one
    /// thread of every core, then the second ones.
    fn ryzen(cores_per_group: u32, caches: &[u64]) -> Vec<CacheGroup> {
        let cores = cores_per_group * caches.len() as u32;
        let threads: Vec<HardwareThread> = (0..cores * 2)
            .map(|cpu| HardwareThread {
                cpu,
                core: cpu % cores,
                speed: 1,
            })
            .collect();
        let caches: Vec<Cache> = caches
            .iter()
            .zip(0..)
            .map(|(&mib, index)| Cache {
                cpus: (0..cores * 2)
                    .filter(|cpu| cpu % cores / cores_per_group == index)
                    .collect(),
                bytes: mib * MIB,
            })
            .collect();
        group(&threads, &caches)
    }

    #[test]
    fn chiplets_are_groups_with_their_own_threads() {
        assert_eq!(ryzen(8, &[32]).len(), 1);
        let two = ryzen(8, &[96, 32]);
        assert_eq!(two.len(), 2);
        assert_eq!(two[0].cores, 8);
        assert_eq!(two[0].bytes, 96 * MIB);
        assert_eq!(two[1].cpus[..2], [8, 9]);
        assert_eq!(two[1].cpus[8..], [24, 25, 26, 27, 28, 29, 30, 31]);
    }

    #[test]
    fn cores_without_a_cache_and_caches_out_of_reach_are_left_out() {
        let threads: Vec<HardwareThread> = (0..6)
            .map(|cpu| HardwareThread {
                cpu,
                core: cpu,
                speed: 1,
            })
            .collect();
        let shared = |cpus: std::ops::Range<u32>| Cache {
            cpus: cpus.collect(),
            bytes: 24 * MIB,
        };
        let groups = group(&threads, &[shared(0..4), shared(8..16)]);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].cpus, [0, 1, 2, 3]);
    }

    #[test]
    fn processors_with_one_cache_are_left_alone() {
        let ryzen_5800x = ryzen(8, &[32]);
        assert_eq!(choose(&ryzen_5800x, &[166]), None);

        // Eight fast cores with two threads each and sixteen efficiency cores share one cache.
        let threads: Vec<HardwareThread> = (0..32)
            .map(|cpu| HardwareThread {
                cpu,
                core: if cpu < 16 { cpu / 2 } else { cpu },
                speed: u32::from(cpu < 16),
            })
            .collect();
        let cache = Cache {
            cpus: (0..32).collect(),
            bytes: 36 * MIB,
        };
        let intel_hybrid = group(&threads, &[cache]);
        assert_eq!(intel_hybrid[0].cores, 24);
        assert_eq!(choose(&intel_hybrid, &[0]), None);
    }

    #[test]
    fn the_faster_chiplet_wins_when_the_caches_are_equal() {
        let ryzen_5950x = ryzen(8, &[32, 32]);
        assert_eq!(choose(&ryzen_5950x, &[231, 196]), Some(0));
        assert_eq!(choose(&ryzen_5950x, &[196, 231]), Some(1));
        assert_eq!(choose(&ryzen_5950x, &[0, 0]), Some(0));
        assert!(has_room(&ryzen_5950x[0], 8));
        assert!(!has_room(&ryzen_5950x[0], 11));
    }

    #[test]
    fn the_large_cache_wins_over_the_higher_clock() {
        let ryzen_7950x3d = ryzen(8, &[96, 32]);
        assert_eq!(choose(&ryzen_7950x3d, &[196, 236]), Some(0));
        assert!(has_room(&ryzen_7950x3d[0], 8));
        // The same processor type with the large cache on the second chiplet.
        let ryzen_9950x3d = ryzen(8, &[32, 96]);
        assert_eq!(choose(&ryzen_9950x3d, &[236, 196]), Some(1));
    }

    #[test]
    fn small_groups_hold_the_frame_threads_but_not_the_workers() {
        let ryzen_3600 = ryzen(3, &[16, 16]);
        assert_eq!(choose(&ryzen_3600, &[200, 190]), Some(0));
        assert!(!has_room(&ryzen_3600[0], 8));
        let ryzen_5900x = ryzen(6, &[32, 32]);
        assert!(!has_room(&ryzen_5900x[0], 8));
        let ryzen_3100 = ryzen(2, &[8, 8]);
        assert_eq!(choose(&ryzen_3100, &[200, 190]), None);
    }

    #[test]
    fn the_report_shows_where_the_frame_threads_ran() {
        let groups = ryzen(8, &[96, 32]);
        let used = ThreadUse {
            samples: 4,
            cpus: vec![(0, 2), (17, 1), (8, 1)],
            ..ThreadUse::default()
        };
        let used = [("main", used), ("encode", ThreadUse::default())];
        assert_eq!(
            describe(&groups, Some(0), &used),
            "cache groups: 8 cores 96 MiB, 8 cores 32 MiB; frame threads kept in group 1; \
             samples in each group in %: main 75/25, encode 0/0"
        );
        assert!(describe(&groups, None, &used).contains("run anywhere"));
    }

    #[test]
    fn this_machine_has_a_group_with_threads() {
        let groups = cache_groups();
        assert!(!groups.is_empty());
        assert!(groups.iter().all(|group| !group.cpus.is_empty()));
        assert!(groups.iter().all(|group| group.cores >= 1));
    }
}
