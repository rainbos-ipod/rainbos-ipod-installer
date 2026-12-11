//! The computer the installer runs on, behind `watch::Computer` and `install::Disk`: which iPods are attached, what
//! their disks hold, and opening them. Each system has its own module, and `Host` and `HostDisk` name this
//! system's. The Mac asks `ioreg`, `diskutil` and `authopen`. Linux reads sysfs and asks udisks. Windows finds no
//! iPod yet.

pub mod ioreg;
pub mod sysfs;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{identity, mount_disk, mount_point, open_firmware, MacDisk as HostDisk, MacOs as Host};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{identity, mount_disk, mount_point, open_firmware, Linux as Host, LinuxDisk as HostDisk};

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod unsupported;
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub use unsupported::{identity, mount_disk, mount_point, open_firmware, Unsupported as Host, UnsupportedDisk as HostDisk};

/// This computer, as messages to the person name it.
#[cfg(target_os = "macos")]
pub const THIS_COMPUTER: &str = "this Mac";
#[cfg(not(target_os = "macos"))]
pub const THIS_COMPUTER: &str = "this computer";

/// Where the person sees and deletes files.
#[cfg(target_os = "macos")]
pub const FILE_MANAGER: &str = "Finder";
#[cfg(target_os = "windows")]
pub const FILE_MANAGER: &str = "File Explorer";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub const FILE_MANAGER: &str = "your file manager";
