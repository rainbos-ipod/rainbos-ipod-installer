//! Builds the intended firmware area from the stock binary, the area read from the player, and patches.

use crate::model::Model;
use crate::hex;
use crate::patch::{Expect, Patch, Write};
use firmware_format::{assemble_in, parse_in, FormatError};
use sha2::{Digest, Sha256};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuildError {
    OtherBuild { patch: String, build: String },
    UnknownImage { patch: String, image: String },
    Overlap { first: String, second: String, start: usize, end: usize },
    Expected { patch: String, offset: u32, found: Vec<u8> },
    NewInside { patch: String, offset: u32, stock_len: usize },
    CheckedPast { patch: String, start: u32, end: usize, stock_len: usize },
    Format(FormatError),
    UnsupportedFormat(String),
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            BuildError::OtherBuild { patch, build } => {
                write!(f, "\"{patch}\" was written for another firmware build, not {build}")
            }
            BuildError::UnknownImage { patch, image } => {
                write!(f, "\"{patch}\" writes into image \"{image}\"; patches may write only into osos")
            }
            BuildError::Overlap { first, second, start, end } => write!(
                f,
                "\"{first}\" and \"{second}\" both write osos bytes {start:#x}..{end:#x}, so they cannot be built together"
            ),
            BuildError::Expected { patch, offset, found } => write!(
                f,
                "\"{patch}\" expects other bytes at osos {offset:#x}; the stock binary has {} there",
                hex::encode(found)
            ),
            BuildError::NewInside { patch, offset, stock_len } => write!(
                f,
                "\"{patch}\" writes new bytes at osos {offset:#x}, inside the stock image of {stock_len:#x} bytes"
            ),
            BuildError::CheckedPast { patch, start, end, stock_len } => write!(
                f,
                "\"{patch}\" expects bytes at osos {start:#x}..{end:#x}, beyond the stock image of {stock_len:#x} bytes"
            ),
            BuildError::Format(e) => write!(f, "{e}"),
            BuildError::UnsupportedFormat(name) => write!(f, "this installer cannot build the firmware format {name}"),
        }
    }
}

impl std::error::Error for BuildError {}

impl From<FormatError> for BuildError {
    fn from(e: FormatError) -> BuildError {
        BuildError::Format(e)
    }
}

/// The most of a mismatched stock range shown in an error.
const SHOWN: usize = 32;

/// Builds the intended firmware area. `stock` is the supported stock binary, already checked against the model's
/// hash; `base` is the area read from the player. Every write is checked against the stock bytes it expects, and
/// no two writes may touch the same byte, whichever patches they come from.
pub fn build(model: &Model, stock: &[u8], base: &[u8], patches: &[Patch]) -> Result<Vec<u8>, BuildError> {
    let osos = osos(model, stock, patches)?;
    Ok(assemble_in(base, stock, &osos, &model.layout(), model.sector())?)
}

/// The `osos` image `build` puts in the area: the stock binary's, with the patches' writes. It depends on nothing
/// read from the player, so it tells whether a player already holds what a build would write.
pub fn osos(model: &Model, stock: &[u8], patches: &[Patch]) -> Result<Vec<u8>, BuildError> {
    if model.format != firmware_format::NAME {
        return Err(BuildError::UnsupportedFormat(model.format.clone()));
    }
    let stock_osos = {
        let e = *parse_in(stock, model.sector())?.find("osos").ok_or(FormatError::NoImage("osos"))?;
        &stock[e.data()]
    };
    let stock_len = stock_osos.len();
    let mut writes: Vec<(&str, &Write)> = Vec::new();
    for p in patches {
        if p.stock_sha256 != model.stock_sha256 {
            return Err(BuildError::OtherBuild { patch: p.name.clone(), build: model.build.clone() });
        }
        for w in &p.writes {
            check_write(&p.name, w, stock_osos)?;
            writes.push((&p.name, w));
        }
    }

    writes.sort_by_key(|(_, w)| w.offset);
    let mut reach: Option<(&str, usize)> = None;
    for (name, w) in &writes {
        if let Some((owner, end)) = reach {
            if (w.offset as usize) < end {
                return Err(BuildError::Overlap {
                    first: owner.to_string(),
                    second: name.to_string(),
                    start: w.offset as usize,
                    end: end.min(w.end()),
                });
            }
        }
        if reach.is_none_or(|(_, end)| w.end() > end) {
            reach = Some((name, w.end()));
        }
    }

    let mut osos = stock_osos.to_vec();
    let len = writes.iter().map(|(_, w)| w.end()).max().unwrap_or(0).max(stock_len);
    osos.resize(len, 0);
    for (_, w) in &writes {
        osos[w.offset as usize..w.end()].copy_from_slice(&w.data);
    }
    Ok(osos)
}

fn check_write(patch: &str, w: &Write, stock_osos: &[u8]) -> Result<(), BuildError> {
    let stock_len = stock_osos.len();
    if w.image != "osos" {
        return Err(BuildError::UnknownImage { patch: patch.into(), image: w.image.clone() });
    }
    match &w.expect {
        Expect::New if (w.offset as usize) < stock_len => {
            Err(BuildError::NewInside { patch: patch.into(), offset: w.offset, stock_len })
        }
        Expect::New => Ok(()),
        Expect::Sha256(_) if w.end() > stock_len => {
            Err(BuildError::CheckedPast { patch: patch.into(), start: w.offset, end: w.end(), stock_len })
        }
        Expect::Sha256(want) => {
            let found = &stock_osos[w.offset as usize..w.end()];
            if Sha256::digest(found).as_slice() == want {
                Ok(())
            } else {
                let shown = found[..found.len().min(SHOWN)].to_vec();
                Err(BuildError::Expected { patch: patch.into(), offset: w.offset, found: shown })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Model;
    use crate::patch::Patch;
    use firmware_format::{parse, synthetic};
    use sha2::{Digest, Sha256};

    fn sha(b: &[u8]) -> String {
        hex::encode(&Sha256::digest(b))
    }

    /// A patch for the 4G mono's stock binary. `writes` is the JSON array of its writes.
    fn patch(name: &str, writes: &str) -> Patch {
        let json = format!(
            r#"{{"format": 1, "name": "{name}", "description": "A test patch.",
                "stock_sha256": "{}", "writes": {writes}}}"#,
            Model::ipod_4g_mono().stock_sha256
        );
        Patch::from_json(&json).unwrap()
    }

    fn osos(area: &[u8]) -> &[u8] {
        let e = *parse(area).unwrap().find("osos").unwrap();
        &area[e.data()]
    }

    #[test]
    fn applies_a_checked_write_in_place_and_grows_osos_with_a_new_one() {
        let stock = synthetic::stock();
        let old = &osos(&stock)[0x10..0x14];
        let p = patch(
            "grow",
            &format!(
                r#"[{{"image": "osos", "offset": "0x10", "data": "00a0e1e1", "expect_sha256": "{}"}},
                    {{"image": "osos", "offset": "0x1004", "data": "aabb", "expect": "new"}}]"#,
                sha(old)
            ),
        );
        let built = build(&Model::ipod_4g_mono(), &stock, &stock, &[p]).unwrap();
        let o = osos(&built);
        assert_eq!(o.len(), 0x1006);
        assert_eq!(o[0x10..0x14], [0x00, 0xa0, 0xe1, 0xe1]);
        assert_eq!(o[0x1000..], [0, 0, 0, 0, 0xaa, 0xbb]);
        assert_eq!(o[..0x10], osos(&stock)[..0x10]);
    }

    #[test]
    fn refuses_writes_from_two_patches_that_touch_the_same_byte() {
        let stock = synthetic::stock();
        let a = patch("first", r#"[{"image": "osos", "offset": "0x1000", "data": "01020304", "expect": "new"}]"#);
        let b = patch("second", r#"[{"image": "osos", "offset": "0x1003", "data": "05", "expect": "new"}]"#);
        let err = build(&Model::ipod_4g_mono(), &stock, &stock, &[a, b]).unwrap_err();
        assert_eq!(
            err.to_string(),
            "\"first\" and \"second\" both write osos bytes 0x1003..0x1004, so they cannot be built together"
        );
    }

    #[test]
    fn refuses_a_write_whose_expected_bytes_are_not_there() {
        let stock = synthetic::stock();
        let p = patch(
            "wrong",
            &format!(r#"[{{"image": "osos", "offset": "0x20", "data": "00000000", "expect_sha256": "{}"}}]"#, sha(&[0; 4])),
        );
        let err = build(&Model::ipod_4g_mono(), &stock, &stock, &[p]).unwrap_err();
        let found = hex::encode(&osos(&stock)[0x20..0x24]);
        assert_eq!(
            err.to_string(),
            format!("\"wrong\" expects other bytes at osos 0x20; the stock binary has {found} there")
        );
    }

    #[test]
    fn refuses_a_new_write_inside_the_stock_image_and_a_checked_write_past_it() {
        let stock = synthetic::stock();
        let inside = patch("inside", r#"[{"image": "osos", "offset": "0xfff", "data": "0102", "expect": "new"}]"#);
        let err = build(&Model::ipod_4g_mono(), &stock, &stock, &[inside]).unwrap_err();
        assert_eq!(err.to_string(), "\"inside\" writes new bytes at osos 0xfff, inside the stock image of 0x1000 bytes");

        let past = patch(
            "past",
            &format!(r#"[{{"image": "osos", "offset": "0xfff", "data": "0102", "expect_sha256": "{}"}}]"#, sha(&[0; 2])),
        );
        let err = build(&Model::ipod_4g_mono(), &stock, &stock, &[past]).unwrap_err();
        assert_eq!(err.to_string(), "\"past\" expects bytes at osos 0xfff..0x1001, beyond the stock image of 0x1000 bytes");
    }

    #[test]
    fn refuses_a_patch_written_for_another_stock_binary() {
        let stock = synthetic::stock();
        let json = r#"{"format": 1, "name": "other", "description": "", "stock_sha256": "00", "writes": []}"#;
        let err = build(&Model::ipod_4g_mono(), &stock, &stock, &[Patch::from_json(json).unwrap()]).unwrap_err();
        assert_eq!(err.to_string(), "\"other\" was written for another firmware build, not RetailOS 3.1.1");
    }
}
