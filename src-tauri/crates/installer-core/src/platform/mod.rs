//! The computer the installer runs on, behind `watch::Computer` and `install::Disk`: which iPods are attached, what
//! their disks hold, and opening them. Each system has its own module, and `Host` and `HostDisk` name this
//! system's. The Mac asks `ioreg`, `diskutil` and `authopen`, and Windows asks Plug and Play and the storage
//! drivers, opening disks through User Account Control. Linux finds no iPod yet.

pub mod ioreg;
pub mod pnp;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{identity, mount_disk, mount_point, open_firmware, MacDisk as HostDisk, MacOs as Host};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{
    identity, mount_disk, mount_point, open_firmware, open_with_helper, serve_elevated, WinDisk as HostDisk, Windows as Host,
};

#[cfg(not(any(target_os = "macos", windows)))]
mod unsupported;
#[cfg(not(any(target_os = "macos", windows)))]
pub use unsupported::{identity, mount_disk, mount_point, open_firmware, Unsupported as Host, UnsupportedDisk as HostDisk};

/// Only Windows starts a copy of the installer to open disks, so elsewhere there is nothing to serve.
#[cfg(not(windows))]
pub fn serve_elevated() {}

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
