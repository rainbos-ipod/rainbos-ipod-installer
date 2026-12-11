//! A system the installer can't reach an iPod on yet: it finds none attached, and every disk operation says so.

use crate::install::Disk;
use crate::model::Model;
use crate::usb::Identity;
use crate::watch::{Computer, Described, UsbDisk};
use injector::{BlockDevice, FileDevice};
use std::path::PathBuf;

const SYSTEM: &str = if cfg!(target_os = "windows") { "Windows" } else if cfg!(target_os = "linux") { "Linux" } else { "this system" };

fn unsupported() -> String {
    format!("RainbOS iPod Installer can't reach an iPod on {SYSTEM} yet")
}

pub struct Unsupported;

impl Computer for Unsupported {
    fn ipods(&self) -> Result<Vec<UsbDisk>, String> {
        Ok(Vec::new())
    }

    fn describe(&self, _: &UsbDisk) -> Described {
        Described::default()
    }

    fn open(&self, _: &UsbDisk, _: u64) -> Result<Box<dyn BlockDevice>, String> {
        Err(unsupported())
    }
}

pub fn identity(_: &str) -> Result<Option<Identity>, String> {
    Err(unsupported())
}

pub fn mount_disk(_: &str) -> Result<(), String> {
    Err(unsupported())
}

pub fn mount_point(_: &str) -> Option<PathBuf> {
    None
}

pub fn open_firmware(_: &str, _: &Model, _: bool) -> Result<(FileDevice, Vec<u8>), String> {
    Err(unsupported())
}

pub struct UnsupportedDisk {
    name: String,
}

impl UnsupportedDisk {
    pub fn new(name: &str, _: Model) -> UnsupportedDisk {
        UnsupportedDisk { name: name.to_string() }
    }
}

impl Disk for UnsupportedDisk {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn open_firmware(&mut self) -> Result<(Box<dyn BlockDevice>, Option<Vec<u8>>), String> {
        Err(unsupported())
    }

    fn volume(&mut self) -> Result<PathBuf, String> {
        Err(unsupported())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_no_ipod_and_opens_nothing() {
        assert_eq!(Unsupported.ipods(), Ok(vec![]));
        assert!(open_firmware("disk", &Model::ipod_4g_mono(), false).err().is_some_and(|e| e.contains("yet")));
        assert!(UnsupportedDisk::new("disk", Model::ipod_4g_mono()).open_firmware().is_err());
    }
}
