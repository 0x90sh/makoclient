#![allow(unsafe_code)]

use std::fs;
use std::io;

pub fn process_memory() -> Option<u64> {
    let text = fs::read_to_string("/proc/self/statm").ok()?;
    let resident: u64 = text.split_whitespace().nth(1)?.parse().ok()?;
    // SAFETY: sysconf takes a plain number and only looks up a value.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    resident.checked_mul(u64::try_from(page).ok()?)
}

pub fn total_memory() -> Option<u64> {
    meminfo(&fs::read_to_string("/proc/meminfo").ok()?, "MemTotal")
}

/// The bytes behind `name` in `/proc/meminfo`, whose values are in KiB.
fn meminfo(text: &str, name: &str) -> Option<u64> {
    let value = text
        .lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))?;
    let kib: u64 = value.trim().trim_end_matches("kB").trim().parse().ok()?;
    kib.checked_mul(1024)
}

pub fn system_version() -> Option<crate::SystemVersion> {
    crate::parse_version(&fs::read_to_string("/proc/sys/kernel/osrelease").ok()?)
}

pub fn current_cpu() -> Option<u32> {
    // SAFETY: sched_getcpu takes no arguments and only returns the current CPU, or -1.
    u32::try_from(unsafe { libc::sched_getcpu() }).ok()
}

pub fn lower_current_thread() -> io::Result<()> {
    use_batch_scheduling();
    lower_priority()
}

/// A batch thread does not interrupt a running one when it wakes up, so a worker that gets a job
/// waits for a free core instead of pushing a frame thread off its own. Without it the worker only
/// runs at a lower priority, so a refusal is not an error.
fn use_batch_scheduling() {
    // SAFETY: sched_getscheduler only returns the policy; 0 is the calling thread.
    if unsafe { libc::sched_getscheduler(0) } != libc::SCHED_OTHER {
        return;
    }
    // SAFETY: the struct holds only integers and time values, for which zero is valid.
    let param: libc::sched_param = unsafe { std::mem::zeroed() };
    // SAFETY: `param` is a live struct that the call only reads; 0 is the calling thread.
    unsafe { libc::sched_setscheduler(0, libc::SCHED_BATCH, &raw const param) };
}

fn lower_priority() -> io::Result<()> {
    const NICE: libc::c_int = 5;
    // SAFETY: gettid takes no arguments and only returns the id of the calling thread.
    let tid = unsafe { libc::gettid() };
    // SAFETY: getpriority only reads its integer arguments; on Linux a thread id selects one thread.
    let current = unsafe { libc::getpriority(libc::PRIO_PROCESS, tid as libc::id_t) };
    // A thread that is already at least this nice (the game started under `nice -n 10`) must stay
    // so: raising its priority again needs privileges the process does not have and would fail.
    // getpriority returns -1 on error too, but then the thread is not "nicer" and we try anyway.
    if current >= NICE {
        return Ok(());
    }
    // SAFETY: as above.
    let result = unsafe { libc::setpriority(libc::PRIO_PROCESS, tid as libc::id_t, NICE) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

pub fn on_battery() -> bool {
    crate::power::linux_on_battery(std::path::Path::new("/sys/class/power_supply"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meminfo_values_are_found_by_their_whole_name() {
        let text = "MemTotal:       14204928 kB\nMemFree:          512340 kB\nMemAvailable:    6291456 kB\nHugePages_Total:       0\n";
        assert_eq!(meminfo(text, "MemTotal"), Some(14_204_928 * 1024));
        assert_eq!(meminfo(text, "MemAvailable"), Some(6 << 30));
        assert_eq!(meminfo(text, "Mem"), None);
        assert_eq!(meminfo("MemTotal: lots kB\n", "MemTotal"), None);
    }
}
