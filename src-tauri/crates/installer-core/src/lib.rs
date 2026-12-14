//! Everything above the injector that needs no window: the model entry, the stock firmware the person supplies,
//! releases downloaded from GitHub, patch files, building the intended image, the checks that refuse a write, backups and the intent record, and
//! installing a release on a player and reading what it left there, and checking and repairing the sizes its music
//! database records.

pub mod backup;
pub mod build;
pub mod checks;
pub mod devices;
pub mod download;
pub mod hex;
pub mod hfs_volume;
pub mod install;
pub mod intent;
pub mod model;
pub mod music;
pub mod on_player;
pub mod ops;
pub mod patch;
pub mod platform;
pub mod recognise;
pub mod recover;
pub mod release;
pub mod stock;
pub mod store;
pub mod usb;
pub mod volume;
pub mod watch;
