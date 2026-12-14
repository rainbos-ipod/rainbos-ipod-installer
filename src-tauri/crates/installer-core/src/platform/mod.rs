//! The computer the installer runs on, behind `watch::Computer` and `install::Disk`: which iPods are attached, what
//! their disks hold, and opening them. Each system has its own module, and `Host` and `HostDisk` name this
//! system's. The Mac asks `ioreg`, `diskutil` and `authopen`. Linux reads sysfs and asks udisks. Windows asks Plug
//! and Play and the storage drivers, opening disks through User Account Control.

pub mod ioreg;
pub mod pnp;
pub mod sysfs;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{identity, mount_disk, mount_point, open_firmware, MacDisk as HostDisk, MacOs as Host};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{identity, mount_disk, mount_point, open_firmware, Linux as Host, LinuxDisk as HostDisk};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{
    identity, mount_disk, mount_point, music_volume, open_firmware, open_with_helper, serve_elevated, WinDisk as HostDisk,
    Windows as Host,
};

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod unsupported;
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub use unsupported::{identity, mount_disk, mount_point, open_firmware, Unsupported as Host, UnsupportedDisk as HostDisk};

/// The player's music volume, as the player and music screens open it.
pub type MusicVolume = Box<dyn player_volume::Volume + Send>;

/// The music volume of the disk `bsd` for the player and music screens: the folder the system mounted it at, or
/// `None` when it isn't mounted. Windows also opens a Mac-formatted player's HFS+ volume itself.
#[cfg(not(windows))]
pub fn music_volume(bsd: &str, _write: bool) -> Option<Result<MusicVolume, String>> {
    mount_point(bsd).map(|p| Ok(Box::new(p) as MusicVolume))
}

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
