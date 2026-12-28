use std::sync::OnceLock;

static CORES: OnceLock<Cores> = OnceLock::new();

/// The processor as far as this process may use it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cores {
    /// Hardware threads: twice the cores where every core runs two.
    pub logical: usize,
    pub physical: usize,
    /// Physical cores of the fast kind; all of them unless the processor also has efficiency cores.
    pub fast: usize,
}

impl Cores {
    pub fn efficiency(&self) -> usize {
        self.physical - self.fast
    }

    /// A container or an affinity mask can allow fewer threads than the machine has.
    fn within(self, logical: usize) -> Self {
        let logical = self.logical.clamp(1, logical);
        let physical = self.physical.clamp(1, logical);
        Self {
            logical,
            physical,
            fast: self.fast.clamp(1, physical),
        }
    }
}

/// Asks the system once and remembers the answer.
pub fn cores() -> Cores {
    *CORES.get_or_init(|| {
        let logical = std::thread::available_parallelism().map_or(1, |n| n.get());
        let alike = Cores {
            logical,
            physical: logical,
            fast: logical,
        };
        read().unwrap_or(alike).within(logical)
    })
}

#[cfg(any(windows, target_os = "linux"))]
fn read() -> Option<Cores> {
    count(hardware_threads())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn read() -> Option<Cores> {
    crate::os::cores()
}

/// One hardware thread that this process may use.
#[cfg(any(windows, target_os = "linux", test))]
pub(crate) struct HardwareThread {
    /// The number the system gives it.
    pub cpu: u32,
    pub core: u32,
    /// How fast the core is, on any scale.
    pub speed: u32,
}

#[cfg(any(windows, target_os = "linux"))]
pub(crate) fn hardware_threads() -> &'static [HardwareThread] {
    static THREADS: OnceLock<Vec<HardwareThread>> = OnceLock::new();
    THREADS.get_or_init(crate::os::hardware_threads)
}

/// Cores within a fifth of the fastest one count as fast, so a processor whose cores only differ in
/// their top clock has no efficiency cores.
#[cfg(any(windows, target_os = "linux", test))]
pub(crate) fn count(threads: &[HardwareThread]) -> Option<Cores> {
    let fastest = u64::from(threads.iter().map(|thread| thread.speed).max()?);
    let mut speeds = std::collections::BTreeMap::new();
    for thread in threads {
        speeds.insert(thread.core, u64::from(thread.speed));
    }
    let fast = speeds.values().filter(|&&speed| speed * 5 >= fastest * 4);
    Some(Cores {
        logical: threads.len(),
        physical: speeds.len(),
        fast: fast.count(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn threads(cores: &[(u32, u32)]) -> Vec<HardwareThread> {
        cores
            .iter()
            .zip(0..)
            .map(|(&(core, speed), cpu)| HardwareThread { cpu, core, speed })
            .collect()
    }

    #[test]
    fn two_threads_of_a_core_count_as_one_core() {
        let four = threads(&[(0, 1), (0, 1), (2, 1), (2, 1)]);
        let expected = Cores {
            logical: 4,
            physical: 2,
            fast: 2,
        };
        assert_eq!(count(&four), Some(expected));
        assert_eq!(count(&[]), None);
    }

    #[test]
    fn efficiency_cores_are_told_apart_but_small_differences_are_not() {
        let hybrid = count(&threads(&[(0, 1), (0, 1), (2, 0), (3, 0), (4, 0)]));
        assert_eq!(
            hybrid.map(|cores| (cores.fast, cores.efficiency())),
            Some((1, 3))
        );
        let arm = count(&threads(&[(0, 530), (1, 530), (2, 1024), (3, 1024)]));
        assert_eq!(arm.map(|cores| cores.fast), Some(2));
        let near = count(&threads(&[(0, 1024), (1, 930)]));
        assert_eq!(near.map(|cores| cores.fast), Some(2));
        let windows = count(&threads(&[(0, 0), (1, 0)]));
        assert_eq!(windows.map(|cores| cores.fast), Some(2));
    }

    #[test]
    fn a_container_limits_every_count() {
        let machine = Cores {
            logical: 16,
            physical: 8,
            fast: 8,
        };
        let inside = Cores {
            logical: 6,
            physical: 6,
            fast: 6,
        };
        assert_eq!(machine.within(6), inside);
        assert_eq!(machine.within(1).fast, 1);
    }

    #[test]
    fn this_machine_has_cores() {
        let cores = cores();
        assert!(cores.fast >= 1);
        assert!(cores.fast <= cores.physical);
        assert!(cores.physical <= cores.logical);
    }
}
