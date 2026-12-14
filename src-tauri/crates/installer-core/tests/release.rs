//! Reading a release folder as `rainbos-4g`'s `tools/release.py` writes it. The containers here are made up:
//! a header and hooks with no Apple instruction in them.

use installer_core::release::{self, MenuItem, Version};
use std::fs;
use std::path::{Path, PathBuf};

const CORE: &str = r#"{"format": 1, "name": "RainbOS core", "description": "Fixes.", "stock_sha256": "00",
  "writes": [{"image": "osos", "offset": "0x1000", "data": "00000000", "expect_sha256": "0000000000000000000000000000000000000000000000000000000000000000"}]}"#;

fn folder(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("release-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("extensions")).unwrap();
    fs::write(
        dir.join("release.json"),
        r#"{"format": 1, "version": "0.1", "core": {"name": "RainbOS", "description": "Fixes and a safe start."}}"#,
    )
    .unwrap();
    fs::write(dir.join("rainbos-core.json"), CORE).unwrap();
    dir
}

/// A container with the given name and hooks at the given sites.
fn rbx(name: &str, sites: &[(&str, u32)]) -> Vec<u8> {
    let mut b = b"RBX1".to_vec();
    b.extend(1u16.to_le_bytes());
    b.extend(5u16.to_le_bytes());
    for n in [4u32, 0, 0, sites.len() as u32, 0] {
        b.extend(n.to_le_bytes());
    }
    let mut field = [0u8; 20];
    field[..name.len()].copy_from_slice(name.as_bytes());
    b.extend(field);
    for (site, address) in sites {
        let mut s = [0u8; 24];
        s[..site.len()].copy_from_slice(site.as_bytes());
        b.extend(s);
        b.extend(address.to_le_bytes());
        b.extend(0u32.to_le_bytes());
        b.extend(0u32.to_le_bytes());
    }
    b.extend([0u8; 4]);
    b
}

fn add(dir: &Path, name: &str, manifest: &str, sites: &[(&str, u32)]) {
    fs::write(dir.join("extensions").join(format!("{name}.json")), manifest).unwrap();
    fs::write(dir.join("extensions").join(format!("{name}.rbx")), rbx(name, sites)).unwrap();
}

const ALBUM_ARTISTS: &str = r#"{
  "name": "album-artists",
  "display_name": "Album Artists",
  "description": "Browse by album artist.",
  "where": "Music › Album Artists",
  "menu_item": {"menu": "Music", "after": "Artists", "label": "Album Artists"},
  "sources": ["album_artists.c"],
  "hooks": [{"site": "parse_start", "handler": "on_parse_start"}]
}"#;

const HELLO: &str = r#"{"name": "hello", "display_name": "Hello", "description": "Says hello.", "where": "Music › Hello",
  "developer": true, "sources": ["hello.c"], "hooks": []}"#;

fn plain(name: &str, display: &str, extra: &str) -> String {
    format!(r#"{{"name": "{name}", "display_name": "{display}", "description": "Does a thing.", "where": "Everywhere"{extra}}}"#)
}

#[test]
fn lists_the_core_and_each_extension_from_its_manifest() {
    let dir = folder("listed");
    add(&dir, "album-artists", ALBUM_ARTISTS, &[("parse_start", 0xd31b0)]);
    let r = release::read(&dir).unwrap();
    assert_eq!(r.version, "0.1");
    assert_eq!((r.core.name.as_str(), r.core.description.as_str()), ("RainbOS", "Fixes and a safe start."));
    assert_eq!(r.extensions.len(), 1);
    let e = &r.extensions[0];
    assert_eq!((e.id.as_str(), e.name.as_str()), ("album-artists", "Album Artists"));
    assert_eq!(e.description, "Browse by album artist.");
    assert_eq!(e.place, "Music › Album Artists");
    assert_eq!(
        e.menu_item,
        Some(MenuItem { menu: "Music".into(), after: "Artists".into(), label: "Album Artists".into() })
    );
    assert!(e.conflicts.is_empty());
    assert_eq!(e.container, dir.join("extensions/album-artists.rbx"));
}

#[test]
fn hides_extensions_for_developers() {
    let dir = folder("developer");
    add(&dir, "album-artists", ALBUM_ARTISTS, &[]);
    add(&dir, "hello", HELLO, &[("about_version", 0x2000)]);
    let ids: Vec<_> = release::read(&dir).unwrap().extensions.into_iter().map(|e| e.id).collect();
    assert_eq!(ids, ["album-artists"]);
}

#[test]
fn a_declared_conflict_goes_both_ways() {
    let dir = folder("declared");
    add(&dir, "a", &plain("a", "A", r#", "conflicts": ["b"]"#), &[]);
    add(&dir, "b", &plain("b", "B", ""), &[]);
    add(&dir, "c", &plain("c", "C", ""), &[]);
    let r = release::read(&dir).unwrap();
    let conflicts: Vec<_> = r.extensions.iter().map(|e| (e.id.as_str(), e.conflicts.clone())).collect();
    assert_eq!(conflicts, [("a", vec!["b".to_string()]), ("b", vec!["a".to_string()]), ("c", vec![])]);
}

#[test]
fn extensions_hooking_one_site_conflict() {
    let dir = folder("overlap");
    add(&dir, "a", &plain("a", "A", ""), &[("list_wheel", 0x4000), ("other", 0x5000)]);
    add(&dir, "b", &plain("b", "B", ""), &[("list_wheel", 0x4000)]);
    add(&dir, "c", &plain("c", "C", ""), &[("elsewhere", 0x6000)]);
    let r = release::read(&dir).unwrap();
    let conflicts: Vec<_> = r.extensions.iter().map(|e| (e.id.as_str(), e.conflicts.clone())).collect();
    assert_eq!(conflicts, [("a", vec!["b".to_string()]), ("b", vec!["a".to_string()]), ("c", vec![])]);
}

#[test]
fn refuses_a_container_without_its_manifest_and_the_reverse() {
    let dir = folder("unpaired");
    fs::write(dir.join("extensions/stray.rbx"), rbx("stray", &[])).unwrap();
    let e = release::read(&dir).unwrap_err().to_string();
    assert!(e.contains("stray.rbx") && e.contains("stray.json"), "{e}");

    let dir = folder("unpaired-json");
    fs::write(dir.join("extensions/stray.json"), plain("stray", "Stray", "")).unwrap();
    let e = release::read(&dir).unwrap_err().to_string();
    assert!(e.contains("stray.rbx"), "{e}");
}

#[test]
fn refuses_a_container_whose_name_is_not_its_manifests() {
    let dir = folder("misnamed");
    fs::write(dir.join("extensions/a.json"), plain("a", "A", "")).unwrap();
    fs::write(dir.join("extensions/a.rbx"), rbx("b", &[])).unwrap();
    let e = release::read(&dir).unwrap_err().to_string();
    assert!(e.contains("a.rbx") && e.contains("\"b\""), "{e}");

    fs::write(dir.join("extensions/a.rbx"), b"not a container").unwrap();
    let e = release::read(&dir).unwrap_err().to_string();
    assert!(e.contains("a.rbx") && e.contains("not an extension container"), "{e}");
}

#[test]
fn refuses_a_manifest_missing_what_the_screen_needs() {
    let dir = folder("bare");
    add(&dir, "a", r#"{"name": "a", "sources": [], "hooks": []}"#, &[]);
    let e = release::read(&dir).unwrap_err().to_string();
    assert!(e.contains("a.json") && e.contains("display_name"), "{e}");
}

#[test]
fn refuses_a_folder_that_is_not_a_release() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("release-nothing");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let e = release::read(&dir).unwrap_err().to_string();
    assert!(e.contains("release.json"), "{e}");

    let dir = folder("bad-core");
    fs::write(dir.join("rainbos-core.json"), "{}").unwrap();
    let e = release::read(&dir).unwrap_err().to_string();
    assert!(e.contains("rainbos-core.json"), "{e}");
}

/// A container with the version trailer `build_ext.py` adds after the image.
fn versioned(name: &str, version: (u16, u16)) -> Vec<u8> {
    let mut b = rbx(name, &[("site", 0x1000)]);
    b.extend(b"RBXV");
    b.extend(version.0.to_le_bytes());
    b.extend(version.1.to_le_bytes());
    b
}

#[test]
fn reads_each_extensions_version_from_its_container_and_none_from_one_built_before_versions() {
    let dir = folder("versions");
    fs::write(dir.join("extensions/a.json"), plain("a", "A", r#", "version": "1.10""#)).unwrap();
    fs::write(dir.join("extensions/a.rbx"), versioned("a", (1, 10))).unwrap();
    add(&dir, "b", &plain("b", "B", ""), &[]);
    let r = release::read(&dir).unwrap();
    let a = Version { major: 1, minor: 10 };
    assert_eq!(r.extensions.iter().map(|e| e.version).collect::<Vec<_>>(), [Some(a), None]);
    assert_eq!(a.to_string(), "1.10");
    // None is older than any version, and versions compare as numbers.
    assert!(None < Some(Version { major: 0, minor: 0 }) && Some(Version { major: 1, minor: 9 }) < Some(a));
    assert_eq!(release::container_version(&rbx("b", &[])), None);
    assert_eq!(release::container_version(b"RBX1"), None);
}

#[test]
fn refuses_a_container_whose_version_is_not_its_manifests() {
    let dir = folder("version-differs");
    fs::write(dir.join("extensions/a.json"), plain("a", "A", r#", "version": "1.1""#)).unwrap();
    fs::write(dir.join("extensions/a.rbx"), versioned("a", (1, 0))).unwrap();
    let e = release::read(&dir).unwrap_err().to_string();
    assert!(e.contains("a.rbx") && e.contains("holds version 1.0, but a.json gives version 1.1"), "{e}");
}

#[test]
fn a_folder_whose_manifest_names_another_model_is_refused_for_this_one() {
    use installer_core::model::Model;
    let mono = Model::ipod_4g_mono();
    let made_up = Model { id: "made-up-ipod".into(), name: "Made-up iPod".into(), ..Model::ipod_4g_mono() };
    // A folder from before manifests is taken as it is.
    let dir = folder("for-model");
    assert!(release::read_for(&dir, &mono).is_ok());

    let manifest = |target: &str| format!(r#"{{"schema": 1, "compatibility": {{{target}"retailos": "3.1.1"}}}}"#);
    fs::write(dir.join("rainbos-4g-manifest.json"), manifest(r#""target": "ipod-4g-mono", "#)).unwrap();
    assert!(release::read_for(&dir, &mono).is_ok());
    let e = release::read_for(&dir, &made_up).unwrap_err().to_string();
    assert!(e.contains("rainbos-4g-manifest.json") && e.contains("for the iPod 4th generation (mono), not the Made-up iPod"), "{e}");

    fs::write(dir.join("rainbos-4g-manifest.json"), manifest("")).unwrap();
    assert!(release::read_for(&dir, &mono).is_ok());
    assert!(release::read_for(&dir, &made_up).is_err());
}
