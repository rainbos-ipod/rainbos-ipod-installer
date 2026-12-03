//! The USB identity a disk enumerates with, read from the I/O Registry through `ioreg`.

use plist::Value;
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub vendor: u16,
    pub product: u16,
    pub name: String,
}

/// The USB device that `bsd`, such as `disk4`, sits under, or `None` if it is not a USB disk.
pub fn identity(bsd: &str) -> Result<Option<Identity>, String> {
    let out = Command::new("/usr/sbin/ioreg")
        .args(["-a", "-l", "-r", "-c", "IOUSBHostDevice"])
        .output()
        .map_err(|e| format!("ioreg: {e}"))?;
    let devices = Value::from_reader_xml(out.stdout.as_slice()).map_err(|e| format!("ioreg output: {e}"))?;
    for dev in devices.as_array().into_iter().flatten() {
        let Some(d) = dev.as_dictionary() else { continue };
        if holds(dev, bsd) {
            let num = |k: &str| d.get(k).and_then(Value::as_unsigned_integer).unwrap_or(0) as u16;
            let name = d.get("USB Product Name").and_then(Value::as_string).unwrap_or("").to_string();
            return Ok(Some(Identity { vendor: num("idVendor"), product: num("idProduct"), name }));
        }
    }
    Ok(None)
}

fn holds(v: &Value, bsd: &str) -> bool {
    let Some(d) = v.as_dictionary() else { return false };
    if d.get("BSD Name").and_then(Value::as_string) == Some(bsd) {
        return true;
    }
    d.get("IORegistryEntryChildren").and_then(Value::as_array).into_iter().flatten().any(|c| holds(c, bsd))
}
