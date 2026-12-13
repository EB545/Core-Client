//! Total memory of this computer, for the RAM slider.

/// Total physical memory in MB, if it can be read.
pub fn total_memory_mb() -> Option<u64> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut st: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        st.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut st) } != 0 {
            return Some(st.ullTotalPhys / (1024 * 1024));
        }
        None
    }
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        let line = text.lines().find(|l| l.starts_with("MemTotal:"))?;
        let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
        Some(kb / 1024)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        None
    }
}

/// A sensible heap size for modded Minecraft on a PC with `total_mb` of RAM.
pub fn recommended_mb(total_mb: u64) -> u32 {
    match total_mb {
        t if t >= 31_000 => 8192,
        t if t >= 15_000 => 6144,
        t if t >= 7_500 => 4096,
        _ => 2560,
    }
}
