//! Storage usage of the system drive (for the performance tab).

use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::core::w;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Disk {
    pub used_gb: f32,
    pub total_gb: f32,
}

impl Disk {
    pub fn fraction(&self) -> f32 {
        if self.total_gb > 0.0 { (self.used_gb / self.total_gb).clamp(0.0, 1.0) } else { 0.0 }
    }
}

pub fn disk() -> Disk {
    unsafe {
        let (mut free, mut total, mut avail) = (0u64, 0u64, 0u64);
        if GetDiskFreeSpaceExW(w!("C:\\"), Some(&mut avail), Some(&mut total), Some(&mut free)).is_ok() {
            let gb = 1024.0 * 1024.0 * 1024.0;
            return Disk { used_gb: ((total - free) as f64 / gb) as f32, total_gb: (total as f64 / gb) as f32 };
        }
        Disk::default()
    }
}
