//! The parts of the processor that share an L3 cache.
//!
//! Most processors have one. A Ryzen with two chiplets has one for each, and Zen 1 and 2 have one
//! for every three or four cores. Data that a thread hands to a thread in another group travels
//! through the memory controller, which takes several times as long as within a group.

use std::sync::OnceLock;

use crate::cores::cores;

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
    fn this_machine_has_a_group_with_threads() {
        let groups = cache_groups();
        assert!(!groups.is_empty());
        assert!(groups.iter().all(|group| !group.cpus.is_empty()));
        assert!(groups.iter().all(|group| group.cores >= 1));
    }
}
