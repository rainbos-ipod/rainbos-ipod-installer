//! The player's music volume as the installer reads and writes it, whatever holds it: a folder the system mounted
//! (`Path`), or an HFS+ partition the installer opens itself (`hfs::Hfs`), for a Mac-formatted player on a system
//! that can't write HFS+.
//!
//! Paths are relative to the volume, with `/` between parts, such as `RainbOS/ext/gapless.rbx`. A missing file or
//! folder is an error of kind `NotFound`. Every write is whole: `write` returns once the file's bytes are on the
//! disk, and `rename` replaces the file it renames over, so `RainbOS/` files can be written under a temporary name
//! and renamed into place.

pub mod hfs;
mod journal;
mod sectors;
#[doc(hidden)]
pub mod testing;

use std::fs;
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub use injector::BlockDevice;

/// A file opened for reading.
pub trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

/// One name in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stat {
    pub len: u64,
    pub dir: bool,
    pub modified: Option<SystemTime>,
}

pub trait Volume {
    /// `rel` as messages name it: a path on this computer, or the volume's name and the path on it.
    fn show(&self, rel: &str) -> String;
    fn read(&self, rel: &str) -> io::Result<Vec<u8>>;
    fn open(&self, rel: &str) -> io::Result<Box<dyn ReadSeek + '_>>;
    /// The names in the folder `rel`, `""` being the volume's top, in no particular order.
    fn list(&self, rel: &str) -> io::Result<Vec<Entry>>;
    fn stat(&self, rel: &str) -> io::Result<Stat>;
    /// Makes `rel` hold `bytes`, replacing any file there, in a folder that is already there.
    fn write(&self, rel: &str, bytes: &[u8]) -> io::Result<()>;
    /// Renames the file `from` to `to` in the same folder, replacing any file called `to`.
    fn rename(&self, from: &str, to: &str) -> io::Result<()>;
    fn remove_file(&self, rel: &str) -> io::Result<()>;
    /// Makes the folder `rel` and those above it, when they aren't there.
    fn create_dir_all(&self, rel: &str) -> io::Result<()>;
    /// Deletes the folder `rel` and everything in it.
    fn remove_dir_all(&self, rel: &str) -> io::Result<()>;
}

impl Volume for Path {
    fn show(&self, rel: &str) -> String {
        self.join(rel).display().to_string()
    }

    fn read(&self, rel: &str) -> io::Result<Vec<u8>> {
        fs::read(self.join(rel))
    }

    fn open(&self, rel: &str) -> io::Result<Box<dyn ReadSeek + '_>> {
        Ok(Box::new(fs::File::open(self.join(rel))?))
    }

    fn list(&self, rel: &str) -> io::Result<Vec<Entry>> {
        fs::read_dir(self.join(rel))?
            .map(|e| {
                let e = e?;
                Ok(Entry { name: e.file_name().to_string_lossy().into_owned(), dir: e.file_type()?.is_dir() })
            })
            .collect()
    }

    fn stat(&self, rel: &str) -> io::Result<Stat> {
        let m = fs::metadata(self.join(rel))?;
        Ok(Stat { len: m.len(), dir: m.is_dir(), modified: m.modified().ok() })
    }

    fn write(&self, rel: &str, bytes: &[u8]) -> io::Result<()> {
        let mut f = fs::File::create(self.join(rel))?;
        f.write_all(bytes)?;
        f.sync_all()
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        fs::rename(self.join(from), self.join(to))
    }

    fn remove_file(&self, rel: &str) -> io::Result<()> {
        fs::remove_file(self.join(rel))
    }

    fn create_dir_all(&self, rel: &str) -> io::Result<()> {
        fs::create_dir_all(self.join(rel))
    }

    fn remove_dir_all(&self, rel: &str) -> io::Result<()> {
        fs::remove_dir_all(self.join(rel))
    }
}

macro_rules! through {
    ($t:ty, $inner:ident) => {
        impl Volume for $t {
            fn show(&self, rel: &str) -> String {
                self.$inner().show(rel)
            }
            fn read(&self, rel: &str) -> io::Result<Vec<u8>> {
                self.$inner().read(rel)
            }
            fn open(&self, rel: &str) -> io::Result<Box<dyn ReadSeek + '_>> {
                self.$inner().open(rel)
            }
            fn list(&self, rel: &str) -> io::Result<Vec<Entry>> {
                self.$inner().list(rel)
            }
            fn stat(&self, rel: &str) -> io::Result<Stat> {
                self.$inner().stat(rel)
            }
            fn write(&self, rel: &str, bytes: &[u8]) -> io::Result<()> {
                self.$inner().write(rel, bytes)
            }
            fn rename(&self, from: &str, to: &str) -> io::Result<()> {
                self.$inner().rename(from, to)
            }
            fn remove_file(&self, rel: &str) -> io::Result<()> {
                self.$inner().remove_file(rel)
            }
            fn create_dir_all(&self, rel: &str) -> io::Result<()> {
                self.$inner().create_dir_all(rel)
            }
            fn remove_dir_all(&self, rel: &str) -> io::Result<()> {
                self.$inner().remove_dir_all(rel)
            }
        }
    };
}

through!(PathBuf, as_path);
through!(Box<dyn Volume + Send>, as_ref);

/// `rel`'s parts, refusing `.`, `..` and empty parts, which could name something outside the volume.
pub(crate) fn parts(rel: &str) -> io::Result<Vec<&str>> {
    let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
    if parts.iter().any(|p| *p == "." || *p == "..") {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{rel} leaves the volume")));
    }
    Ok(parts)
}
