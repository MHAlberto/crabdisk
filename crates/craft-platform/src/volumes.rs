use craft_core::model::{DeviceLayer, StorageMediaKind, VolumeInfo};
use sysinfo::{DiskKind, Disks};

/// Enumerates currently mounted and accessible storage volumes using OS APIs via `sysinfo`.
/// Does not fabricate SMART health, temperature, or SSD wear data.
pub fn list_volumes() -> Vec<VolumeInfo> {
    let disks = Disks::new_with_refreshed_list();
    let mut volumes = Vec::new();

    for disk in disks.list() {
        let mount_point = disk.mount_point().to_path_buf();
        let total_bytes = disk.total_space();
        let available_bytes = disk.available_space();
        let used_bytes = total_bytes.saturating_sub(available_bytes);
        let filesystem = disk.file_system().to_string_lossy().to_string();
        let raw_name = disk.name().to_string_lossy().trim().to_string();
        let name = if raw_name.is_empty() {
            mount_point.to_string_lossy().to_string()
        } else {
            raw_name
        };

        let is_removable = disk.is_removable();
        let media_kind = if is_removable {
            StorageMediaKind::Removable
        } else {
            match disk.kind() {
                DiskKind::SSD => StorageMediaKind::Ssd,
                DiskKind::HDD => StorageMediaKind::Hdd,
                DiskKind::Unknown(_) => StorageMediaKind::Unknown,
            }
        };

        let device_layer = if cfg!(windows) {
            DeviceLayer::LogicalVolume
        } else {
            DeviceLayer::Partition
        };

        let stable_id = format!(
            "{}::{}",
            mount_point.to_string_lossy().to_ascii_lowercase(),
            filesystem.to_ascii_lowercase()
        );

        volumes.push(VolumeInfo {
            stable_id,
            name,
            mount_point,
            filesystem,
            media_kind,
            device_layer,
            total_bytes,
            available_bytes,
            used_bytes,
            is_connected: true,
            is_removable,
            last_scanned_at: None,
        });
    }

    volumes.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    volumes
}
