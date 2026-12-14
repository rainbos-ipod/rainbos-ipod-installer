//! Patch files, as `rainbos-4g`'s build emits them. A patch names the stock binary it was written against and
//! lists its writes into `osos`. Each write states what it expects to find as the SHA-256 of the stock bytes it
//! replaces, so the file never holds Apple's bytes, or says it writes past the end of the stock image.

use crate::hex;
use serde::Deserialize;
use std::fmt;

pub const FORMAT: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expect {
    /// The SHA-256 of the stock bytes this write replaces.
    Sha256([u8; 32]),
    /// The write lands past the end of the stock image, where there is nothing to expect.
    New,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Write {
    pub image: String,
    /// An offset into the image's data: on the 4G mono, the runtime address less `0x10000000`.
    pub offset: u32,
    pub data: Vec<u8>,
    pub expect: Expect,
}

impl Write {
    pub fn end(&self) -> usize {
        self.offset as usize + self.data.len()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Patch {
    pub name: String,
    pub description: String,
    pub stock_sha256: String,
    pub writes: Vec<Write>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchError(pub String);

impl fmt::Display for PatchError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for PatchError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPatch {
    format: u32,
    name: String,
    description: String,
    stock_sha256: String,
    writes: Vec<RawWrite>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWrite {
    image: String,
    offset: Offset,
    data: String,
    expect_sha256: Option<String>,
    expect: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Offset {
    Number(u32),
    Text(String),
}

impl Patch {
    pub fn from_json(text: &str) -> Result<Patch, PatchError> {
        let raw: RawPatch = serde_json::from_str(text).map_err(|e| PatchError(format!("not a patch file: {e}")))?;
        let name = raw.name;
        let bad = |what: String| PatchError(format!("patch \"{name}\": {what}"));
        if raw.format != FORMAT {
            return Err(bad(format!("format {} is not the supported format {FORMAT}", raw.format)));
        }
        let mut writes = Vec::new();
        for (i, w) in raw.writes.into_iter().enumerate() {
            let offset = match w.offset {
                Offset::Number(n) => n,
                Offset::Text(t) => t
                    .strip_prefix("0x")
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .ok_or_else(|| bad(format!("write {i}: offset {t:?} is not a 0x-prefixed hex number")))?,
            };
            let data = hex::decode(&w.data).ok_or_else(|| bad(format!("write {i}: data is not hex")))?;
            if data.is_empty() {
                return Err(bad(format!("write {i}: writes no bytes")));
            }
            let expect = match (w.expect_sha256, w.expect.as_deref()) {
                (Some(h), None) => Expect::Sha256(
                    hex::decode(&h)
                        .and_then(|v| v.try_into().ok())
                        .ok_or_else(|| bad(format!("write {i}: expect_sha256 is not 32 hex bytes")))?,
                ),
                (None, Some("new")) => Expect::New,
                _ => return Err(bad(format!("write {i}: needs exactly one of expect_sha256 or \"expect\": \"new\""))),
            };
            writes.push(Write { image: w.image, offset, data, expect });
        }
        Ok(Patch { name, description: raw.description, stock_sha256: raw.stock_sha256, writes })
    }
}
