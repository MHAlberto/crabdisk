use craft_core::model::SystemMemoryInfo;
use sysinfo::{MemoryRefreshKind, Pid, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System};

/// Reads real system RAM, swap, and the current Craft Space process memory footprint via `sysinfo`.
pub fn read_system_memory() -> SystemMemoryInfo {
    let mut sys = System::new_with_specifics(
        RefreshKind::nothing().with_memory(MemoryRefreshKind::everything()),
    );
    sys.refresh_memory();

    let total_ram_bytes = sys.total_memory();
    let available_ram_bytes = sys.available_memory();
    let used_ram_bytes = total_ram_bytes.saturating_sub(available_ram_bytes);
    let total_swap_bytes = sys.total_swap();
    let used_swap_bytes = sys.used_swap();

    let current_pid = Pid::from_u32(std::process::id());
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[current_pid]),
        true,
        ProcessRefreshKind::nothing().with_memory(),
    );
    let app_rss_bytes = sys.process(current_pid).map(|p| p.memory());

    SystemMemoryInfo {
        total_ram_bytes,
        used_ram_bytes,
        available_ram_bytes,
        total_swap_bytes,
        used_swap_bytes,
        app_rss_bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_nonzero_system_ram() {
        let info = read_system_memory();
        assert!(info.total_ram_bytes > 0);
        assert!(info.used_ram_bytes <= info.total_ram_bytes);
    }
}
