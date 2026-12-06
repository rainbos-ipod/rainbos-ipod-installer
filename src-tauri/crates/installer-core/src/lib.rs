//! Everything above the injector that needs no window: the model entry, the stock firmware the person supplies,
//! patch files, building the intended image, the checks that refuse a write, backups and the intent record.

pub mod attached;
pub mod backup;
pub mod build;
pub mod checks;
pub mod devices;
pub mod hex;
pub mod intent;
pub mod model;
pub mod ops;
pub mod patch;
pub mod recognise;
pub mod release;
pub mod stock;
pub mod usb;
pub mod watch;
