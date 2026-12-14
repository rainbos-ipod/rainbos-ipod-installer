//! An HFS+ volume the installer opens itself, over its partition on the raw disk, for a Mac-formatted player on a
//! system that can't write HFS+: Windows, which has no HFS+ driver, and Linux, which mounts a journaled volume read
//! only.
//!
//! The MIT crate `fs-mac` reads and edits the volume. It keeps the catalog and the allocation bitmap in memory, and
//! on its own writes them back whole and in place with the volume header last, and never marks the volume as being
//! written, so a pulled cable can leave a catalog that is part old and part new under a header that says all is
//! well. Here each step it takes is a commit instead (see `journal`): a file's data goes straight to free blocks,
//! and the metadata it then writes is held back, cut down to the sectors that change, and written through the
//! volume's journal, or through a redo file on this computer when the volume has none. A step never both frees
//! blocks and takes new ones, so file data never lands on blocks the volume on the disk still gives to a file.

use crate::journal::{self, be32, Journal, Safety, HEADER_SECTOR, HFSJ};
use crate::sectors::{Sectors, S};
use crate::{parts, Entry, ReadSeek, Stat, Volume};
use disk_core::entry::FileEntry;
use disk_core::filesystem::{CreateDirectoryOptions, CreateFileOptions, EditableFilesystem, Filesystem, FilesystemError};
use fs_mac::hfsplus::HfsPlusFilesystem;
use injector::BlockDevice;
use std::collections::{BTreeMap, HashMap};
use std::io::{self, Cursor};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

pub use crate::journal::Redone;

/// How `open` made the volume safe to write, and what it found to finish first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    pub journaled: bool,
    /// Transactions in the volume's journal written in place before anything else.
    pub replayed: usize,
    pub redone: Redone,
}

pub struct Hfs {
    name: String,
    inner: Mutex<Inner>,
}

/// Why `Hfs::open_to_read` didn't open a volume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unread {
    /// A change that didn't finish is waiting: a transaction in the volume's journal, or a redo file on this
    /// computer. Reading the volume before it is finished could read a catalog that is part old and part new, and
    /// finishing it writes, so only `Hfs::open` finishes it.
    Unfinished(String),
    /// Anything else that stops `Hfs::open` too.
    Failed(String),
}

struct Inner {
    fs: HfsPlusFilesystem<Sectors>,
    sectors: Sectors,
    safety: Safety,
    /// The volume's last sector of the alternate volume header.
    alternate: u64,
    /// Listings read since the last change, by the folder's path in lower case.
    listings: HashMap<String, Vec<FileEntry>>,
    /// The file `open` read last, by its path in lower case: album art reads many thumbnails from one file.
    opened: Option<(String, Arc<Vec<u8>>)>,
    /// Why the volume on the disk may no longer be what `fs` holds: a change that didn't finish.
    broken: Option<String>,
    /// Opened by `open_to_read`, so every change is refused.
    read_only: bool,
}

struct Shared(Arc<Vec<u8>>);

impl AsRef<[u8]> for Shared {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

fn io_err(e: FilesystemError) -> io::Error {
    match e {
        FilesystemError::Io(e) => e,
        FilesystemError::NotFound(p) => io::Error::new(io::ErrorKind::NotFound, p),
        FilesystemError::AlreadyExists(p) => io::Error::new(io::ErrorKind::AlreadyExists, p),
        e => io::Error::other(e.to_string()),
    }
}

fn not_found(rel: &str) -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, format!("{rel} is not there"))
}

fn same_name(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

impl Hfs {
    /// Opens the HFS+ volume that fills `dev` to write it. `name` is how messages name it, such as `disk4s3`.
    /// `redo_dir` is the folder on this computer where a change to a volume with no journal keeps its redo file,
    /// named for the volume, so that the next open of the same volume, on whichever disk, finishes a change a
    /// pulled cable stopped. A journaled volume's own journal is replayed instead. Refuses a case-sensitive (HFSX)
    /// volume and one whose journal holds changes that a system that doesn't journal has mounted it over since.
    pub fn open(dev: Box<dyn BlockDevice + Send>, name: &str, redo_dir: &Path) -> Result<(Hfs, Opened), String> {
        Self::open_with(dev, name, Some(redo_dir), false).map_err(Unread::into_message)
    }

    /// Opens the volume to read it only, through a device that may refuse writes, such as a disk opened read-only.
    /// It writes nothing, and every change to it is refused. Where `open` would first finish a change that didn't
    /// finish, this refuses the volume as `Unread::Unfinished` instead.
    pub fn open_to_read(dev: Box<dyn BlockDevice + Send>, name: &str, redo_dir: &Path) -> Result<Hfs, Unread> {
        Self::open_with(dev, name, Some(redo_dir), true).map(|(h, _)| h)
    }

    /// Opens it as fs-mac on its own would write it, in place, for measuring that against a pulled cable.
    #[doc(hidden)]
    pub fn open_in_place(dev: Box<dyn BlockDevice + Send>, name: &str) -> Result<Hfs, String> {
        Self::open_with(dev, name, None, false).map(|(h, _)| h).map_err(Unread::into_message)
    }

    fn open_with(
        dev: Box<dyn BlockDevice + Send>,
        name: &str,
        redo: Option<&Path>,
        read_only: bool,
    ) -> Result<(Hfs, Opened), Unread> {
        let unfinished = |e: &str| Unread::Unfinished(format!("{name}: {e}"));
        let fail = |e: String| Unread::Failed(format!("{name}: {e}"));
        let len = dev.len();
        if len < 4 * S || len % S != 0 {
            return Err(fail(format!("{len} bytes is no HFS+ volume")));
        }
        let alternate = len / S - 2;
        let sectors = Sectors::new(dev);
        let mut opened = Opened { journaled: false, replayed: 0, redone: Redone::Nothing };
        let (vh, journal) = {
            let mut state = sectors.lock();
            let vh = state.on_disk(HEADER_SECTOR).map_err(|e| fail(e.to_string()))?;
            match &vh[..2] {
                b"H+" => {}
                b"HX" => return Err(fail("it is case-sensitive HFS+ (HFSX), which the player doesn't read".into())),
                _ => return Err(fail("it holds no HFS+ volume".into())),
            }
            (vh, Journal::load(&mut state, &vh).map_err(|e| fail(e.to_string()))?)
        };
        let safety = match (journal, redo) {
            (Some(mut j), redo) => {
                opened.journaled = true;
                if !j.header.is_empty() {
                    if &vh[8..12] != HFSJ {
                        return Err(fail(
                            "its journal holds changes, but a system that doesn't journal mounted it since; check it \
                             with Disk Utility's First Aid on a Mac"
                                .into(),
                        ));
                    }
                    if read_only {
                        return Err(unfinished("its journal holds a change that isn't written in place yet"));
                    }
                    opened.replayed = replay(&sectors, &mut j, len).map_err(fail)?;
                }
                if redo.is_some() { Safety::Journal(j) } else { Safety::InPlace }
            }
            (None, Some(dir)) => {
                // Its creation date and size name the volume; neither changes while it lives.
                let path = dir.join(format!("hfs-{:08x}-{:08x}.redo", be32(&vh, 16), be32(&vh, 44)));
                if read_only && path.exists() {
                    return Err(unfinished(&format!("{} holds a change that didn't finish", path.display())));
                }
                if !read_only {
                    opened.redone = journal::redo(&mut sectors.lock(), &path).map_err(|e| fail(e.to_string()))?;
                }
                Safety::Redo(path)
            }
            (None, None) => Safety::InPlace,
        };
        let mut fs = HfsPlusFilesystem::open_sized(sectors.clone(), 0, Some(len)).map_err(|e| fail(e.to_string()))?;
        fs.prepare_for_edit().map_err(|e| fail(e.to_string()))?;
        let inner =
            Inner { fs, sectors, safety, alternate, listings: HashMap::new(), opened: None, broken: None, read_only };
        Ok((Hfs { name: name.to_string(), inner: Mutex::new(inner) }, opened))
    }

    fn inner(&self) -> io::Result<std::sync::MutexGuard<'_, Inner>> {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(why) = &inner.broken {
            return Err(io::Error::other(format!("{}: a change stopped part way ({why}); open it again", self.name)));
        }
        Ok(inner)
    }

    /// Checks the volume's structures with fs-mac's own check, and returns what it found wrong.
    pub fn check(&self) -> io::Result<Vec<String>> {
        let mut inner = self.inner()?;
        let result = inner.fs.fsck().expect("HFS+ has a check").map_err(io_err)?;
        Ok(result.errors.iter().map(|e| format!("{e:?}")).collect())
    }
}

impl Unread {
    fn into_message(self) -> String {
        match self {
            Unread::Unfinished(m) | Unread::Failed(m) => m,
        }
    }
}

/// The music volume of a disk whose first sectors are `head`: its `Apple_HFS` partition, in 512-byte sectors, or
/// `None` when the disk has no Apple partition map and so no HFS+ volume to open.
pub fn partition(head: &[u8]) -> Option<Result<injector::disk::Partition, String>> {
    let map = match injector::disk::apple_map(head)? {
        Ok(map) => map,
        Err(e) => return Some(Err(e)),
    };
    let found = map.entries.iter().find(|e| e.kind == "Apple_HFS").ok_or("its Apple partition map has no Apple_HFS partition");
    Some(found.map_err(String::from).and_then(|e| {
        map.partition(e).ok_or_else(|| format!("its Apple_HFS partition at block {} doesn't fit a 32-bit sector number", e.start))
    }))
}

/// Writes in place each transaction a journal holds, as macOS would at mount, and returns how many.
fn replay(sectors: &Sectors, j: &mut Journal, len: u64) -> Result<usize, String> {
    let mut disk = sectors.clone();
    let header_vh = sectors.lock().on_disk(HEADER_SECTOR).map_err(|e| e.to_string())?;
    let block = be32(&header_vh, 12) as u64 * be32(&header_vh, 40) as u64;
    let jib = sectors.lock().on_disk(block / S).map_err(|e| e.to_string())?;
    let jib = fs_mac::hfsplus_journal::JournalInfoBlock::parse(&jib).map_err(|e| e.to_string())?;
    let report = fs_mac::hfsplus_journal::replay_journal_within(&mut disk, &jib, &mut j.header, 0, len)
        .map_err(|e| format!("replaying its journal: {e}"))?;
    if report.partial {
        return Err("its journal holds a damaged transaction; check it with Disk Utility's First Aid on a Mac".into());
    }
    sectors.lock().dev.sync().map_err(|e| e.to_string())?;
    Ok(report.transactions_applied as usize)
}

impl Inner {
    fn listing(&mut self, dir: &FileEntry, key: &str) -> io::Result<&Vec<FileEntry>> {
        if !self.listings.contains_key(key) {
            let entries = self.fs.list_directory(dir).map_err(io_err)?;
            self.listings.insert(key.to_string(), entries);
        }
        Ok(&self.listings[key])
    }

    /// The entry `rel` names, the volume's top for `""`.
    fn find(&mut self, rel: &str) -> io::Result<FileEntry> {
        let mut at = self.fs.root().map_err(io_err)?;
        let mut key = String::new();
        for part in parts(rel)? {
            if !at.is_directory() {
                return Err(not_found(rel));
            }
            let found = self.listing(&at, &key)?.iter().find(|e| same_name(&e.name, part)).cloned();
            at = found.ok_or_else(|| not_found(rel))?;
            key = format!("{key}/{}", part.to_lowercase());
        }
        Ok(at)
    }

    fn read(&mut self, rel: &str) -> io::Result<Vec<u8>> {
        let e = self.find(rel)?;
        if e.is_directory() {
            return Err(io::Error::other(format!("{rel} is a folder")));
        }
        // A file's data is read once and never compared with what a commit writes, so it isn't remembered.
        self.sectors.lock().remember = false;
        let bytes = self.fs.read_file(&e, usize::MAX);
        self.sectors.lock().remember = true;
        bytes.map_err(io_err)
    }

    /// The folder holding `rel`, the name `rel` gives in it, and the entry there under that name, if any.
    fn place(&mut self, rel: &str) -> io::Result<(FileEntry, String, Option<FileEntry>)> {
        let p = parts(rel)?;
        let (name, up) = p.split_last().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no name"))?;
        let parent = self.find(&up.join("/"))?;
        if !parent.is_directory() {
            return Err(not_found(rel));
        }
        let key = up.iter().map(|p| format!("/{}", p.to_lowercase())).collect::<String>();
        let there = self.listing(&parent, &key)?.iter().find(|e| same_name(&e.name, name)).cloned();
        Ok((parent, name.to_string(), there))
    }

    /// Makes one change with fs-mac, then commits the metadata it wrote.
    fn change<T>(&mut self, f: impl FnOnce(&mut HfsPlusFilesystem<Sectors>) -> Result<T, FilesystemError>) -> io::Result<T> {
        if self.read_only {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the volume was opened to read only"));
        }
        self.listings.clear();
        self.opened = None;
        let out = f(&mut self.fs).map_err(io_err)?;
        self.sectors.lock().held = Some(BTreeMap::new());
        let synced = self.fs.sync_metadata();
        let mut state = self.sectors.lock();
        let changed = state.take_changed();
        let committed = synced.map_err(io_err).and(changed).and_then(|mut changed| {
            if matches!(self.safety, Safety::Journal(_)) {
                // A journaling implementation says so in both volume headers, or macOS won't replay its journal.
                for (n, s) in changed.iter_mut() {
                    if *n == HEADER_SECTOR || *n == self.alternate {
                        s[8..12].copy_from_slice(HFSJ);
                    }
                }
            }
            journal::commit(&mut state, &mut self.safety, changed)
        });
        drop(state);
        if let Err(e) = committed {
            self.broken = Some(e.to_string());
            return Err(e);
        }
        Ok(out)
    }
}

fn modified(e: &FileEntry) -> Option<SystemTime> {
    e.modified_unix.map(|s| SystemTime::UNIX_EPOCH + Duration::from_secs(s))
}

impl Volume for Hfs {
    fn show(&self, rel: &str) -> String {
        format!("{rel} on {}", self.name)
    }

    fn read(&self, rel: &str) -> io::Result<Vec<u8>> {
        self.inner()?.read(rel)
    }

    fn open(&self, rel: &str) -> io::Result<Box<dyn ReadSeek + '_>> {
        let mut inner = self.inner()?;
        let key = rel.to_lowercase();
        let bytes = match &inner.opened {
            Some((k, b)) if *k == key => b.clone(),
            _ => {
                let b = Arc::new(inner.read(rel)?);
                inner.opened = Some((key, b.clone()));
                b
            }
        };
        Ok(Box::new(Cursor::new(Shared(bytes))))
    }

    fn list(&self, rel: &str) -> io::Result<Vec<Entry>> {
        let mut inner = self.inner()?;
        let dir = inner.find(rel)?;
        if !dir.is_directory() {
            return Err(io::Error::other(format!("{rel} is not a folder")));
        }
        let key = parts(rel)?.iter().map(|p| format!("/{}", p.to_lowercase())).collect::<String>();
        Ok(inner.listing(&dir, &key)?.iter().map(|e| Entry { name: e.name.clone(), dir: e.is_directory() }).collect())
    }

    fn stat(&self, rel: &str) -> io::Result<Stat> {
        let e = self.inner()?.find(rel)?;
        Ok(Stat { len: if e.is_directory() { 0 } else { e.size }, dir: e.is_directory(), modified: modified(&e) })
    }

    fn write(&self, rel: &str, bytes: &[u8]) -> io::Result<()> {
        let mut inner = self.inner()?;
        let (parent, name, there) = inner.place(rel)?;
        if let Some(old) = there {
            if old.is_directory() {
                return Err(io::Error::other(format!("{rel} is a folder")));
            }
            // Deleting and writing are two changes, so the new data never goes to the blocks the old file frees.
            inner.change(|fs| fs.delete_entry(&parent, &old))?;
        }
        let options = CreateFileOptions { mode: Some(0o100644), ..CreateFileOptions::default() };
        inner.change(|fs| fs.create_file(&parent, &name, &mut Cursor::new(bytes), bytes.len() as u64, &options))?;
        Ok(())
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        let mut inner = self.inner()?;
        let (parent, _, entry) = inner.place(from)?;
        let entry = entry.ok_or_else(|| not_found(from))?;
        let (to_parent, to_name, there) = inner.place(to)?;
        if to_parent.location != parent.location {
            return Err(io::Error::other(format!("{from} and {to} are in different folders")));
        }
        let replaced = there.filter(|t| t.location != entry.location);
        if replaced.as_ref().is_some_and(|t| t.is_directory()) {
            return Err(io::Error::other(format!("{to} is a folder")));
        }
        // One change: the file under its new name replaces the old one, or nothing happens.
        inner.change(|fs| {
            if let Some(old) = &replaced {
                fs.delete_entry(&parent, old)?;
            }
            fs.rename(&parent, &entry, &to_name)
        })
    }

    fn remove_file(&self, rel: &str) -> io::Result<()> {
        let mut inner = self.inner()?;
        let (parent, _, entry) = inner.place(rel)?;
        let entry = entry.ok_or_else(|| not_found(rel))?;
        if entry.is_directory() {
            return Err(io::Error::other(format!("{rel} is a folder")));
        }
        inner.change(|fs| fs.delete_entry(&parent, &entry))
    }

    fn create_dir_all(&self, rel: &str) -> io::Result<()> {
        let mut inner = self.inner()?;
        let mut done = String::new();
        for part in parts(rel)? {
            done = if done.is_empty() { part.to_string() } else { format!("{done}/{part}") };
            let (parent, name, there) = inner.place(&done)?;
            match there {
                Some(e) if e.is_directory() => {}
                Some(_) => return Err(io::Error::other(format!("{done} is a file"))),
                None => {
                    let options = CreateDirectoryOptions { mode: Some(0o40755), ..CreateDirectoryOptions::default() };
                    inner.change(|fs| fs.create_directory(&parent, &name, &options))?;
                }
            }
        }
        Ok(())
    }

    fn remove_dir_all(&self, rel: &str) -> io::Result<()> {
        let mut inner = self.inner()?;
        let (parent, _, top) = inner.place(rel)?;
        let top = top.ok_or_else(|| not_found(rel))?;
        // Each file and folder is its own change, deepest first, so a cut leaves part of the folder, never a
        // volume that is part changed.
        let mut stack = vec![(parent, top, false)];
        while let Some((parent, e, opened)) = stack.pop() {
            if e.is_directory() && !opened {
                let children = inner.fs.list_directory(&e).map_err(io_err)?;
                stack.push((parent, e.clone(), true));
                stack.extend(children.into_iter().map(|c| (e.clone(), c, false)));
            } else {
                inner.change(|fs| fs.delete_entry(&parent, &e))?;
            }
        }
        Ok(())
    }
}

