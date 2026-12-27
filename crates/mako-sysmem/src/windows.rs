#![allow(unsafe_code)]

use std::mem::size_of;
use std::ptr::null_mut;

use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
use windows_sys::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::SystemInformation::{
    GetProductInfo, GetSystemCpuSetInformation, GlobalMemoryStatusEx, MEMORYSTATUSEX,
    OSVERSIONINFOW, SYSTEM_CPU_SET_INFORMATION,
};
use windows_sys::Win32::System::SystemServices::{
    HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, HEAP_OPTIMIZE_RESOURCES_INFORMATION,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessorNumber, GetCurrentThread, SetThreadPriority,
    THREAD_PRIORITY_BELOW_NORMAL,
};

use crate::cores::{Cores, HardwareThread, count};
use crate::trim::is_short;

pub fn process_memory() -> Option<u64> {
    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: size,
        PageFaultCount: 0,
        PeakWorkingSetSize: 0,
        WorkingSetSize: 0,
        QuotaPeakPagedPoolUsage: 0,
        QuotaPagedPoolUsage: 0,
        QuotaPeakNonPagedPoolUsage: 0,
        QuotaNonPagedPoolUsage: 0,
        PagefileUsage: 0,
        PeakPagefileUsage: 0,
    };
    // SAFETY: the pseudo handle from GetCurrentProcess is always valid, `counters` is a live
    // struct whose `cb` field holds its exact size, and the call only writes into it.
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
    (ok != 0).then_some(counters.WorkingSetSize as u64)
}

pub fn current_cpu() -> Option<u32> {
    // SAFETY: GetCurrentProcessorNumber takes no arguments and only reads the current CPU.
    Some(unsafe { GetCurrentProcessorNumber() })
}

pub fn total_memory() -> Option<u64> {
    memory_status().map(|status| status.ullTotalPhys)
}

pub fn memory_is_short() -> bool {
    memory_status().is_some_and(|status| is_short(status.ullAvailPhys, status.ullTotalPhys))
}

/// The graphics driver allocates from the process heaps, which keep freed memory in their caches.
pub fn release_system_heap() {
    let wanted = HEAP_OPTIMIZE_RESOURCES_INFORMATION {
        Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION,
        Flags: 0,
    };
    // SAFETY: a null heap means every heap of the process, `wanted` is a live struct of the given
    // size that the call only reads, and it may be made at any time from any thread.
    unsafe {
        HeapSetInformation(
            null_mut(),
            HeapOptimizeResources,
            (&raw const wanted).cast(),
            size_of::<HEAP_OPTIMIZE_RESOURCES_INFORMATION>(),
        )
    };
}

fn memory_status() -> Option<MEMORYSTATUSEX> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        dwMemoryLoad: 0,
        ullTotalPhys: 0,
        ullAvailPhys: 0,
        ullTotalPageFile: 0,
        ullAvailPageFile: 0,
        ullTotalVirtual: 0,
        ullAvailVirtual: 0,
        ullAvailExtendedVirtual: 0,
    };
    // SAFETY: `status` is a live struct whose `dwLength` field holds its exact size, and the
    // call only writes into it.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    (ok != 0).then_some(status)
}

pub fn version() -> Option<crate::WindowsVersion> {
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        dwMajorVersion: 0,
        dwMinorVersion: 0,
        dwBuildNumber: 0,
        dwPlatformId: 0,
        szCSDVersion: [0; 128],
    };
    // SAFETY: `info` is a live struct whose size field holds its exact size, and the call only writes into it.
    let status = unsafe { RtlGetVersion(&mut info) };
    if status != 0 {
        return None;
    }
    let mut product = 0;
    // SAFETY: `product` is a live u32 that the call writes to; the other arguments are plain numbers.
    let known =
        unsafe { GetProductInfo(info.dwMajorVersion, info.dwMinorVersion, 0, 0, &mut product) };
    Some(crate::WindowsVersion {
        major: info.dwMajorVersion,
        minor: info.dwMinorVersion,
        build: info.dwBuildNumber,
        product: if known != 0 { product } else { 0 },
    })
}

pub fn system_version() -> Option<crate::SystemVersion> {
    version().map(|windows| crate::SystemVersion {
        major: windows.major,
        minor: windows.minor,
        patch: windows.build,
    })
}

pub fn lower_current_thread() -> std::io::Result<()> {
    // SAFETY: the pseudo handle from GetCurrentThread is always valid for the calling thread,
    // and SetThreadPriority only changes that thread's scheduling priority.
    let ok = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    if ok != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

pub fn cores() -> Option<Cores> {
    let entry = size_of::<SYSTEM_CPU_SET_INFORMATION>();
    let mut bytes = 0;
    // SAFETY: with no buffer and length 0 the call only writes the size it needs into `bytes`; a
    // null process means no process in particular.
    unsafe { GetSystemCpuSetInformation(null_mut(), 0, &mut bytes, null_mut(), 0) };
    let mut sets = vec![SYSTEM_CPU_SET_INFORMATION::default(); bytes as usize / entry];
    let length = u32::try_from(sets.len() * entry).ok()?;
    // SAFETY: `sets` is a live, aligned buffer of `length` bytes and the call writes at most that
    // many into it.
    let ok =
        unsafe { GetSystemCpuSetInformation(sets.as_mut_ptr(), length, &mut bytes, null_mut(), 0) };
    // A later Windows may use longer entries, which this layout would misread.
    if ok == 0 || sets.iter().any(|set| set.Size as usize != entry) {
        return None;
    }
    let threads: Vec<HardwareThread> = sets
        .iter()
        .map(|set| {
            // SAFETY: `CpuSet` is the only variant of the union and holds only integers.
            let cpu = unsafe { set.Anonymous.CpuSet };
            HardwareThread {
                core: (u32::from(cpu.Group) << 8) | u32::from(cpu.CoreIndex),
                speed: u32::from(cpu.EfficiencyClass),
            }
        })
        .collect();
    count(&threads)
}

pub fn on_battery() -> bool {
    let mut status = SYSTEM_POWER_STATUS {
        ACLineStatus: 0,
        BatteryFlag: 0,
        BatteryLifePercent: 0,
        SystemStatusFlag: 0,
        BatteryLifeTime: 0,
        BatteryFullLifeTime: 0,
    };
    // SAFETY: `status` is a live struct and the call only writes into it.
    let ok = unsafe { GetSystemPowerStatus(&mut status) };
    ok != 0 && status.ACLineStatus == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_uses_some_memory_below_the_machine_total() {
        let used = process_memory().unwrap_or(0);
        let total = total_memory().unwrap_or(0);
        assert!(used > 0);
        assert!(total > used);
    }
}
