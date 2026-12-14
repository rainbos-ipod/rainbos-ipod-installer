//! Getting a release from GitHub: the newest firmware release and the extensions catalog, from a stand-in for
//! GitHub on this machine. The core patch and the containers are made up, with no Apple bytes in them.

use installer_core::download::{self, Source};
use installer_core::model::Model;
use installer_core::release::{MenuItem, Version};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const APP: &str = "0.2.0";

/// GitHub's API, its release downloads and raw.githubusercontent.com, all answered from `files` by path. Every
/// path asked for is kept in `asked`.
#[derive(Clone)]
struct GitHub {
    base: String,
    files: Arc<Mutex<HashMap<String, (u16, Vec<u8>)>>>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl GitHub {
    fn start() -> GitHub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let github = GitHub {
            base: format!("http://{}", listener.local_addr().unwrap()),
            files: Arc::default(),
            asked: Arc::default(),
        };
        let serving = github.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let path = line.split_whitespace().nth(1).unwrap_or_default().to_string();
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap_or(0) == 0 || header == "\r\n" {
                        break;
                    }
                }
                serving.asked.lock().unwrap().push(path.clone());
                let (status, body) = serving.files.lock().unwrap().get(&path).cloned().unwrap_or((404, b"Not Found".to_vec()));
                let head = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(&body));
            }
        });
        github
    }

    fn put(&self, path: &str, body: impl Into<Vec<u8>>) {
        self.files.lock().unwrap().insert(path.to_string(), (200, body.into()));
    }

    fn fail(&self, path: &str, status: u16) {
        self.files.lock().unwrap().insert(path.to_string(), (status, vec![]));
    }

    fn source(&self) -> Source {
        Source { api: format!("{}/api", self.base), raw: format!("{}/raw", self.base), owner: "kim".into() }
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }

    fn repository(&self) -> String {
        format!("{}/kim/rainbos-extensions", self.base)
    }
}

fn sha(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

fn core_patch() -> String {
    format!(
        r#"{{"format": 1, "name": "RainbOS core", "description": "Fixes.", "stock_sha256": "{}",
  "writes": [{{"image": "osos", "offset": "0x1000", "data": "00000000", "expect": "new"}}]}}"#,
        Model::ipod_4g_mono().stock_sha256
    )
}

/// A container with the given name, hooks at the given sites, and the version trailer `build_ext.py` adds.
fn rbx(name: &str, sites: &[u32], version: (u16, u16)) -> Vec<u8> {
    let mut b = b"RBX1".to_vec();
    b.extend(1u16.to_le_bytes());
    b.extend(8u16.to_le_bytes());
    for n in [4u32, 0, 0, sites.len() as u32, 0] {
        b.extend(n.to_le_bytes());
    }
    let mut field = [0u8; 20];
    field[..name.len()].copy_from_slice(name.as_bytes());
    b.extend(field);
    for address in sites {
        b.extend([0u8; 24]);
        b.extend(address.to_le_bytes());
        b.extend([0u8; 8]);
    }
    b.extend([0u8; 4]);
    b.extend(b"RBXV");
    b.extend(version.0.to_le_bytes());
    b.extend(version.1.to_le_bytes());
    b
}

const MANIFEST_PATH: &str = "/dl/v0.2.0/rainbos-4g-manifest.json";
const CORE_PATH: &str = "/dl/v0.2.0/rainbos-core.json";
const LATEST_PATH: &str = "/api/repos/kim/rainbos-4g/releases/latest";
const CATALOG_PATH: &str = "/raw/kim/rainbos-extensions/catalog/catalog.json";

fn manifest(core: &[u8], minimum_app: &str) -> String {
    manifest_for(core, minimum_app, "0.2.0", r#""target": "ipod-4g-mono", "#, "Fixes and a safe start.")
}

/// A manifest for release `version` whose compatibility starts with `target` (a `"target": ..., ` field or nothing),
/// with the core's card saying `card`.
fn manifest_for(core: &[u8], minimum_app: &str, version: &str, target: &str, card: &str) -> String {
    let (major, minor) = version.rsplit_once('.').unwrap().0.split_once('.').unwrap();
    format!(
        r#"{{"schema": 1, "name": "RainbOS", "version": "{version}", "about": "RainbOS {major}.{minor}", "minimum_installer_version": "{minimum_app}",
  "api": "1.8",
  "compatibility": {{{target}"retailos": "3.1.1", "apple_firmware": "Firmware-4.3.1.1",
    "apple_firmware_sha256": "{}"}},
  "core": {{"name": "RainbOS", "description": "{card}"}},
  "components": {{"core": {{"format": "rainbos-core-patch-v1",
    "files": {{"patch": {{"name": "rainbos-core.json", "size": {}, "sha256": "{}"}}}}}}}}}}"#,
        Model::ipod_4g_mono().stock_sha256,
        core.len(),
        sha(core)
    )
}

/// One catalog entry for the 4G mono, its container served at its release download, with `extra` fields added.
fn entry(github: &GitHub, id: &str, version: &str, min_api: &str, sites: &[u32], extra: &str) -> String {
    let (major, minor) = version.split_once('.').unwrap();
    let container = rbx(id, sites, (major.parse().unwrap(), minor.parse().unwrap()));
    let path = format!("/kim/rainbos-extensions/releases/download/{id}/v{version}/{id}.rbx");
    github.put(&path, container.clone());
    format!(
        r#"{{"id": "{id}", "name": "{id} name", "description": "Does {id}.", "where": "Music › {id}", "version": "{version}",
  "models": ["ipod-4g-mono"], "min_api": "{min_api}", "tag": "{id}/v{version}", "url": "{}{path}", "sha256": "{}", "size": {}{extra}}}"#,
        github.base,
        sha(&container),
        container.len()
    )
}

/// One model's container for an entry's `files`, served at its release download: `<id>.rbx` for the 4G mono, the
/// same as `entry` gives, and `<id>-<model>.rbx` for another model. Returns the file's JSON and its SHA-256.
fn model_file(github: &GitHub, id: &str, version: &str, model: &str, min_api: &str, sites: &[u32]) -> (String, String) {
    let (major, minor) = version.split_once('.').unwrap();
    let container = rbx(id, sites, (major.parse().unwrap(), minor.parse().unwrap()));
    let name = if model == "ipod-4g-mono" { format!("{id}.rbx") } else { format!("{id}-{model}.rbx") };
    let path = format!("/kim/rainbos-extensions/releases/download/{id}/v{version}/{name}");
    github.put(&path, container.clone());
    let json = format!(
        r#""{model}": {{"min_api": "{min_api}", "url": "{}{path}", "sha256": "{}", "size": {}}}"#,
        github.base,
        sha(&container),
        container.len()
    );
    (json, sha(&container))
}

/// The `files` field holding these files, for `entry`'s `extra`.
fn listing(files: &[&str]) -> String {
    format!(r#", "files": {{{}}}"#, files.join(", "))
}

/// An entry for `other_extensions`: for `models`, none of them the 4G mono, with only `files`.
fn other_entry(id: &str, version: &str, models: &str, files: &[&str]) -> String {
    format!(
        r#"{{"id": "{id}", "name": "{id} name", "description": "Does {id}.", "where": "Music › {id}", "version": "{version}",
  "models": {models}, "tag": "{id}/v{version}"{}}}"#,
        listing(files)
    )
}

/// A GitHub with release v0.2.0, its manifest naming `minimum_app`, and a catalog of `entries`.
fn published(github: &GitHub, minimum_app: &str, entries: &[String]) {
    published_with(github, minimum_app, entries, &[]);
}

/// As `published`, with `others` in the catalog's `other_extensions`. The made-up model's own firmware repository
/// publishes its release 0.1.0 beside the 4G mono's 0.2.0.
fn published_with(github: &GitHub, minimum_app: &str, entries: &[String], others: &[String]) {
    let core = core_patch().into_bytes();
    release_at(github, "rainbos-4g", "0.2.0", &manifest(&core, minimum_app), &core);
    let made_up_manifest = manifest_for(&core, minimum_app, "0.1.0", r#""target": "made-up-ipod", "#, MADE_UP_CARD);
    release_at(github, MADE_UP_REPOSITORY, "0.1.0", &made_up_manifest, &core);
    github.put(
        CATALOG_PATH,
        format!(
            r#"{{"format": 1, "repository": "{}", "extensions": [{}], "other_extensions": [{}]}}"#,
            github.repository(),
            entries.join(","),
            others.join(",")
        ),
    );
}

/// Release `version` of the firmware repository `repository`: its manifest `<repository>-manifest.json` and its core.
fn release_at(github: &GitHub, repository: &str, version: &str, manifest: &str, core: &[u8]) {
    let (manifest_path, core_path) =
        if repository == "rainbos-4g" { (MANIFEST_PATH.to_string(), CORE_PATH.to_string()) } else {
            (format!("/dl/{repository}/v{version}/{repository}-manifest.json"), format!("/dl/{repository}/v{version}/rainbos-core.json"))
        };
    github.put(
        &format!("/api/repos/kim/{repository}/releases/latest"),
        format!(
            r#"{{"tag_name": "v{version}", "draft": false, "assets": [
  {{"name": "{repository}-manifest.json", "size": {}, "browser_download_url": "{}{manifest_path}"}},
  {{"name": "rainbos-core.json", "size": {}, "browser_download_url": "{}{core_path}"}}]}}"#,
            manifest.len(),
            github.base,
            core.len(),
            github.base
        ),
    );
    github.put(&manifest_path, manifest);
    github.put(&core_path, core);
}

fn cache(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("download-{name}"));
    let _ = fs::remove_dir_all(&dir);
    dir
}

/// Every file under `dir`, or none when it doesn't exist.
fn files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else { return vec![] };
    entries.flat_map(|e| {
        let p = e.unwrap().path();
        if p.is_dir() { files(&p) } else { vec![p] }
    })
    .collect()
}

fn fetch(github: &GitHub, cache: &Path) -> Result<installer_core::release::Release, String> {
    fetch_for(github, cache, &Model::ipod_4g_mono())
}

fn fetch_for(github: &GitHub, cache: &Path, model: &Model) -> Result<installer_core::release::Release, String> {
    download::release(&github.source(), cache, APP, model).map_err(|e| e.to_string())
}

const MADE_UP_REPOSITORY: &str = "rainbos-made-up";
const MADE_UP_CARD: &str = "The made-up iPod's fixes.";

/// A made-up second model, never shipped, whose releases come from its own firmware repository. It runs the 4G
/// mono's Apple software, so the same core patch suits it.
fn made_up() -> Model {
    Model {
        id: "made-up-ipod".into(),
        name: "Made-up iPod".into(),
        firmware_repository: MADE_UP_REPOSITORY.into(),
        ..Model::ipod_4g_mono()
    }
}

/// The ids of the extensions offered for `model`.
fn offered(github: &GitHub, name: &str, model: &Model) -> Vec<String> {
    fetch_for(github, &cache(name), model).unwrap().extensions.into_iter().map(|e| e.id).collect()
}

#[test]
fn offers_only_the_extensions_that_list_the_players_model() {
    let github = GitHub::start();
    let for_models = |e: String, models: &str| e.replace(r#""models": ["ipod-4g-mono"]"#, &format!(r#""models": {models}"#));
    let (both_mono, _) = model_file(&github, "both", "1.0", "ipod-4g-mono", "1.8", &[]);
    let (both_made_up, _) = model_file(&github, "both", "1.0", "made-up-ipod", "1.8", &[]);
    let (made_up_only, _) = model_file(&github, "made-up-only", "1.0", "made-up-ipod", "1.8", &[]);
    let entries = [
        entry(&github, "both", "1.0", "1.8", &[], &listing(&[&both_mono, &both_made_up]))
            .replace(r#""ipod-4g-mono"]"#, r#""ipod-4g-mono", "made-up-ipod"]"#),
        entry(&github, "mono-only", "1.0", "1.8", &[], ""),
        for_models(entry(&github, "no-models", "1.0", "1.8", &[], ""), "[]"),
    ];
    published_with(&github, APP, &entries, &[other_entry("made-up-only", "1.0", r#"["made-up-ipod"]"#, &[&made_up_only])]);
    assert_eq!(offered(&github, "mono", &Model::ipod_4g_mono()), ["both", "mono-only"]);
    assert_eq!(offered(&github, "made-up", &made_up()), ["both", "made-up-only"]);
}

#[test]
fn each_model_gets_its_own_repositorys_release_and_its_own_containers() {
    let github = GitHub::start();
    let (mono, mono_sha) = model_file(&github, "up-next", "1.1", "ipod-4g-mono", "1.8", &[0x100]);
    let (made_up_file, made_up_sha) = model_file(&github, "up-next", "1.1", "made-up-ipod", "1.8", &[0x200]);
    let entries = [entry(&github, "up-next", "1.1", "1.8", &[0x100], &listing(&[&mono, &made_up_file]))
        .replace(r#""ipod-4g-mono"]"#, r#""ipod-4g-mono", "made-up-ipod"]"#)];
    published(&github, APP, &entries);
    github.asked();

    let r = fetch(&github, &cache("own-mono")).unwrap();
    assert_eq!((r.version.as_str(), r.core.description.as_str()), ("0.2", "Fixes and a safe start."));
    assert_eq!(r.extensions[0].container.file_stem().unwrap().to_string_lossy(), mono_sha);
    let asked = github.asked();
    assert_eq!(asked[..2], [LATEST_PATH, MANIFEST_PATH]);
    assert!(!asked.iter().any(|p| p.contains(MADE_UP_REPOSITORY)), "{asked:?}");

    let r = fetch_for(&github, &cache("own-made-up"), &made_up()).unwrap();
    assert_eq!((r.version.as_str(), r.core.description.as_str()), ("0.1", MADE_UP_CARD));
    assert_eq!(r.extensions[0].container.file_stem().unwrap().to_string_lossy(), made_up_sha);
    let asked = github.asked();
    assert_eq!(
        asked[..2],
        ["/api/repos/kim/rainbos-made-up/releases/latest", "/dl/rainbos-made-up/v0.1.0/rainbos-made-up-manifest.json"]
    );
    assert!(!asked.iter().any(|p| p.contains("rainbos-4g")), "{asked:?}");
}

#[test]
fn refuses_a_release_whose_manifest_names_another_model_and_downloads_nothing() {
    let github = GitHub::start();
    published(&github, APP, &[entry(&github, "up-next", "1.1", "1.8", &[], "")]);
    let core = core_patch().into_bytes();
    let card = "Fixes and a safe start.";
    // The made-up model's repository publishes a release built for the 4G mono.
    release_at(&github, MADE_UP_REPOSITORY, "0.1.0", &manifest(&core, APP).replace("0.2.0", "0.1.0"), &core);
    let dir = cache("other-model");
    github.asked();
    let e = fetch_for(&github, &dir, &made_up()).unwrap_err();
    assert!(e.contains("RainbOS 0.1.0") && e.contains("kim/rainbos-made-up"), "{e}");
    assert!(e.contains("for the iPod 4th generation (mono), not the Made-up iPod"), "{e}");
    assert_eq!(github.asked().len(), 2);
    assert!(files(&dir).is_empty());

    // The 4G mono's repository publishes one for a model this app has no entry for, named by its id.
    let other = manifest_for(&core, APP, "0.2.0", r#""target": "ipod-mini-9g", "#, card);
    release_at(&github, "rainbos-4g", "0.2.0", &other, &core);
    let e = fetch(&github, &dir).unwrap_err();
    assert!(e.contains("for the ipod-mini-9g, not the iPod 4th generation (mono)"), "{e}");
    assert!(files(&dir).is_empty());

    // A manifest with no target, as none was before ids were checked, is the 4G mono's.
    let untargeted = manifest_for(&core, APP, "0.2.0", "", card);
    release_at(&github, "rainbos-4g", "0.2.0", &untargeted, &core);
    assert_eq!(fetch(&github, &dir).unwrap().extensions.len(), 1);
    release_at(&github, MADE_UP_REPOSITORY, "0.1.0", &untargeted.replace("0.2.0", "0.1.0"), &core);
    let e = fetch_for(&github, &cache("untargeted-made-up"), &made_up()).unwrap_err();
    assert!(e.contains("for the iPod 4th generation (mono), not the Made-up iPod"), "{e}");
}

#[test]
fn gets_the_attached_models_file() {
    let github = GitHub::start();
    // The two models' containers differ, as two models' builds do: here by their hook sites.
    let (mono, mono_sha) = model_file(&github, "up-next", "1.1", "ipod-4g-mono", "1.8", &[0x100]);
    let (made_up_file, made_up_sha) = model_file(&github, "up-next", "1.1", "made-up-ipod", "1.8", &[0x200]);
    // A file that needs a newer API than the core's 1.8 isn't offered on its model, whatever the 4G mono's needs.
    let (newer, _) = model_file(&github, "lyrics", "1.0", "made-up-ipod", "1.9", &[]);
    let (lyrics_mono, _) = model_file(&github, "lyrics", "1.0", "ipod-4g-mono", "1.8", &[]);
    let both = |e: String| e.replace(r#""ipod-4g-mono"]"#, r#""ipod-4g-mono", "made-up-ipod"]"#);
    let entries = [
        both(entry(&github, "up-next", "1.1", "1.8", &[0x100], &listing(&[&mono, &made_up_file]))),
        both(entry(&github, "lyrics", "1.0", "1.8", &[], &listing(&[&lyrics_mono, &newer]))),
        // The entry's own fields are the 4G mono's file, so without `files` it has none for another model.
        both(entry(&github, "hold-menu", "1.0", "1.8", &[], "")),
    ];
    published(&github, APP, &entries);
    let containers = |name, model: &Model| -> Vec<(String, String)> {
        let r = fetch_for(&github, &cache(name), model).unwrap();
        r.extensions.into_iter().map(|e| (e.id, e.container.file_stem().unwrap().to_string_lossy().into_owned())).collect()
    };
    let mono_got = containers("files-mono", &Model::ipod_4g_mono());
    assert_eq!(mono_got.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(), ["up-next", "lyrics", "hold-menu"]);
    assert_eq!(mono_got[0].1, mono_sha);
    assert_eq!(containers("files-made-up", &made_up()), [("up-next".to_string(), made_up_sha)]);
}

/// The mini 2G's shipped entry, against a made-up release 0.1.0 of rainbos-mini, which has published none yet.
#[test]
fn the_mini_2g_gets_rainbos_minis_release_and_its_own_container() {
    let mini = installer_core::model::all().into_iter().find(|m| m.id == "ipod-mini-2g").unwrap();
    let github = GitHub::start();
    let (mono, _) = model_file(&github, "up-next", "1.1", "ipod-4g-mono", "1.8", &[0x100]);
    let (mini_file, mini_sha) = model_file(&github, "up-next", "1.1", "ipod-mini-2g", "1.8", &[0x200]);
    let entries = [entry(&github, "up-next", "1.1", "1.8", &[0x100], &listing(&[&mono, &mini_file]))
        .replace(r#""ipod-4g-mono"]"#, r#""ipod-4g-mono", "ipod-mini-2g"]"#)];
    published(&github, APP, &entries);
    let e = fetch_for(&github, &cache("mini-none"), &mini).unwrap_err();
    assert!(e.contains("no RainbOS release") && e.contains("kim/rainbos-mini"), "{e}");

    let mono_sha = Model::ipod_4g_mono().stock_sha256;
    let core = core_patch().replace(&mono_sha, &mini.stock_sha256).into_bytes();
    let manifest = manifest_for(&core, APP, "0.1.0", r#""target": "ipod-mini-2g", "#, "The mini's fixes.")
        .replace(&mono_sha, &mini.stock_sha256);
    release_at(&github, "rainbos-mini", "0.1.0", &manifest, &core);
    github.asked();
    let r = fetch_for(&github, &cache("mini"), &mini).unwrap();
    assert_eq!((r.version.as_str(), r.core.description.as_str()), ("0.1", "The mini's fixes."));
    assert_eq!(r.extensions[0].container.file_stem().unwrap().to_string_lossy(), mini_sha);
    let asked = github.asked();
    assert_eq!(asked[..2], ["/api/repos/kim/rainbos-mini/releases/latest", "/dl/rainbos-mini/v0.1.0/rainbos-mini-manifest.json"]);
    assert!(!asked.iter().any(|p| p.contains("rainbos-4g")), "{asked:?}");
}

#[test]
fn refuses_a_model_file_linked_outside_the_catalogs_repository() {
    let github = GitHub::start();
    let (made_up_file, _) = model_file(&github, "up-next", "1.1", "made-up-ipod", "1.8", &[]);
    let elsewhere = made_up_file.replace("/kim/rainbos-extensions/", "/mallory/x/");
    published_with(&github, APP, &[], &[other_entry("up-next", "1.1", r#"["made-up-ipod"]"#, &[&elsewhere])]);
    let e = fetch_for(&github, &cache("files-elsewhere"), &made_up()).unwrap_err();
    assert!(e.contains("catalog") && e.contains("mallory"), "{e}");
}

#[test]
fn refuses_a_catalog_entry_without_models_and_installs_the_rest() {
    let github = GitHub::start();
    let without = entry(&github, "up-next", "1.1", "1.8", &[], "").replace(r#""models": ["ipod-4g-mono"], "#, "");
    let unreadable =
        entry(&github, "lyrics", "1.0", "1.8", &[], "").replace(r#"["ipod-4g-mono"]"#, r#""ipod-4g-mono""#);
    published(&github, APP, &[entry(&github, "hold-menu", "1.0", "1.8", &[], ""), without, unreadable]);
    for (name, model) in [("no-models-mono", Model::ipod_4g_mono()), ("no-models-made-up", made_up())] {
        let r = fetch_for(&github, &cache(name), &model).unwrap();
        assert_eq!(r.core_patch.name, "RainbOS core");
        let ids: Vec<_> = r.extensions.iter().map(|e| e.id.as_str()).collect();
        let expected: &[&str] = if model.id == "ipod-4g-mono" { &["hold-menu"] } else { &[] };
        assert_eq!(ids, expected);
    }
}

#[test]
fn lists_the_newest_release_and_the_catalogs_extensions_its_api_supports() {
    let github = GitHub::start();
    let entries = [
        entry(&github, "album-artists", "1.0", "1.8", &[0xd31b0],
            r#", "menu_item": {"menu": "Music", "after": "Artists", "label": "Album Artists"}"#),
        entry(&github, "older-api", "1.10", "1.2", &[0xd31b0], ""),
        entry(&github, "newer-api", "1.0", "1.9", &[], ""),
        entry(&github, "next-major", "1.0", "2.0", &[], ""),
        entry(&github, "hello", "1.0", "1.0", &[], r#", "developer": true"#),
        entry(&github, "up-next", "1.1", "1.8", &[0x2000], r#", "conflicts": ["album-artists"]"#),
    ];
    published(&github, APP, &entries);
    let dir = cache("listed");
    let r = fetch(&github, &dir).unwrap();

    assert_eq!(r.version, "0.2");
    assert_eq!((r.core.name.as_str(), r.core.description.as_str()), ("RainbOS", "Fixes and a safe start."));
    assert_eq!(r.core_patch.name, "RainbOS core");
    let listed: Vec<_> = r.extensions.iter().map(|e| (e.id.as_str(), e.version, e.conflicts.clone())).collect();
    let v = |major, minor| Some(Version { major, minor });
    assert_eq!(
        listed,
        [
            // Declared by up-next, and older-api hooks the same site.
            ("album-artists", v(1, 0), vec!["older-api".to_string(), "up-next".to_string()]),
            ("older-api", v(1, 10), vec!["album-artists".to_string()]),
            ("up-next", v(1, 1), vec!["album-artists".to_string()]),
        ]
    );
    let artists = &r.extensions[0];
    assert_eq!((artists.name.as_str(), artists.place.as_str()), ("album-artists name", "Music › album-artists"));
    assert_eq!(artists.menu_item, Some(MenuItem { menu: "Music".into(), after: "Artists".into(), label: "Album Artists".into() }));
    assert!(artists.container.starts_with(&dir), "{}", artists.container.display());
    assert_eq!(fs::read(&artists.container).unwrap(), rbx("album-artists", &[0xd31b0], (1, 0)));
}

#[test]
fn a_second_look_downloads_nothing_it_already_has() {
    let github = GitHub::start();
    published(&github, APP, &[entry(&github, "up-next", "1.1", "1.8", &[], "")]);
    let dir = cache("again");
    fetch(&github, &dir).unwrap();
    let first = github.asked();
    assert!(first.iter().any(|p| p == CORE_PATH) && first.iter().any(|p| p.ends_with("up-next.rbx")), "{first:?}");

    let again = fetch(&github, &dir).unwrap();
    assert_eq!(again.extensions.len(), 1);
    assert_eq!(github.asked(), [LATEST_PATH, MANIFEST_PATH, CATALOG_PATH]);
}

#[test]
fn refuses_a_release_that_needs_a_newer_app_and_downloads_nothing() {
    let github = GitHub::start();
    published(&github, "0.3.0", &[entry(&github, "up-next", "1.1", "1.8", &[], "")]);
    let dir = cache("newer-app");
    let e = fetch(&github, &dir).unwrap_err();
    assert!(e.contains("RainbOS 0.2.0 needs version 0.3.0") && e.contains("this is 0.2.0"), "{e}");
    assert!(!github.asked().contains(&CORE_PATH.to_string()));
    assert!(files(&dir).is_empty());
}

#[test]
fn refuses_a_file_whose_hash_or_size_is_not_the_one_listed_and_keeps_nothing() {
    let github = GitHub::start();
    published(&github, APP, &[entry(&github, "up-next", "1.1", "1.8", &[], "")]);
    let path = "/kim/rainbos-extensions/releases/download/up-next/v1.1/up-next.rbx";
    let mut tampered = rbx("up-next", &[], (1, 1));
    tampered[40] ^= 1;
    github.put(path, tampered);
    let dir = cache("tampered");
    let e = fetch(&github, &dir).unwrap_err();
    assert!(e.contains("up-next.rbx") && e.contains("SHA-256"), "{e}");
    assert!(files(&dir).is_empty(), "{:?}", files(&dir));

    github.put(path, [rbx("up-next", &[], (1, 1)), vec![0]].concat());
    let e = fetch(&github, &dir).unwrap_err();
    assert!(e.contains("up-next.rbx") && e.contains("bytes"), "{e}");
    assert!(files(&dir).is_empty());

    published(&github, APP, &[]);
    github.put(CORE_PATH, core_patch().replace("Fixes", "fixes"));
    let e = fetch(&github, &dir).unwrap_err();
    assert!(e.contains("rainbos-core.json") && e.contains("SHA-256"), "{e}");
    assert!(files(&dir).is_empty());
}

#[test]
fn a_cached_file_that_changed_is_downloaded_again() {
    let github = GitHub::start();
    published(&github, APP, &[entry(&github, "up-next", "1.1", "1.8", &[], "")]);
    let dir = cache("changed");
    let r = fetch(&github, &dir).unwrap();
    fs::write(&r.extensions[0].container, b"damaged").unwrap();
    github.asked();
    let r = fetch(&github, &dir).unwrap();
    assert_eq!(fs::read(&r.extensions[0].container).unwrap(), rbx("up-next", &[], (1, 1)));
    assert!(github.asked().iter().any(|p| p.ends_with("up-next.rbx")));
}

#[test]
fn without_a_network_says_so_and_writes_nothing() {
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let source = Source { api: base.clone(), raw: base, owner: "kim".into() };
    let dir = cache("offline");
    let e = download::release(&source, &dir, APP, &Model::ipod_4g_mono()).unwrap_err().to_string();
    assert!(e.contains("couldn't reach GitHub") && e.contains("online"), "{e}");
    assert!(files(&dir).is_empty());
}

#[test]
fn says_when_there_is_no_release_yet() {
    let github = GitHub::start();
    let e = fetch(&github, &cache("none")).unwrap_err();
    assert!(e.contains("no RainbOS release") && e.contains("kim/rainbos-4g"), "{e}");

    published(&github, APP, &[]);
    github.fail(CATALOG_PATH, 500);
    let e = fetch(&github, &cache("no-catalog")).unwrap_err();
    assert!(e.contains("catalog") && e.contains("500"), "{e}");
}

#[test]
fn refuses_a_manifest_or_catalog_it_cant_read() {
    let github = GitHub::start();
    let dir = cache("bad");
    published(&github, APP, &[]);
    github.put(MANIFEST_PATH, "not json");
    let e = fetch(&github, &dir).unwrap_err();
    assert!(e.contains("rainbos-4g-manifest.json"), "{e}");

    published(&github, APP, &[]);
    let schema2 = manifest(core_patch().as_bytes(), APP).replace(r#""schema": 1"#, r#""schema": 2"#);
    github.put(MANIFEST_PATH, schema2);
    let e = fetch(&github, &dir).unwrap_err();
    assert!(e.contains("schema 2"), "{e}");

    published(&github, APP, &[]);
    let other = manifest(core_patch().as_bytes(), APP).replace(&Model::ipod_4g_mono().stock_sha256, &"0".repeat(64));
    github.put(MANIFEST_PATH, other);
    let e = fetch(&github, &dir).unwrap_err();
    assert!(e.contains("different Apple software"), "{e}");

    published(&github, APP, &[]);
    github.put(CATALOG_PATH, format!(r#"{{"format": 2, "repository": "{}", "extensions": []}}"#, github.repository()));
    let e = fetch(&github, &dir).unwrap_err();
    assert!(e.contains("catalog") && e.contains("format 2"), "{e}");

    // An id becomes a file name on the player, so one that isn't a plain name is refused.
    let bad = entry(&github, "up-next", "1.1", "1.8", &[], "").replace(r#""id": "up-next""#, r#""id": "../up-next""#);
    published(&github, APP, &[bad]);
    let e = fetch(&github, &dir).unwrap_err();
    assert!(e.contains("catalog") && e.contains("../up-next"), "{e}");

    // A link outside the catalog's repository is refused.
    let elsewhere = entry(&github, "up-next", "1.1", "1.8", &[], "").replace("/kim/rainbos-extensions/", "/mallory/x/");
    published(&github, APP, &[elsewhere]);
    let e = fetch(&github, &dir).unwrap_err();
    assert!(e.contains("catalog") && e.contains("mallory"), "{e}");

    // A container that holds another extension, or another version, than its entry says.
    let path = "/kim/rainbos-extensions/releases/download/up-next/v1.1/up-next.rbx";
    let wrong = entry(&github, "up-next", "1.1", "1.8", &[], "");
    let other = rbx("up-next", &[], (1, 0));
    let wrong = wrong.replace(&sha(&rbx("up-next", &[], (1, 1))), &sha(&other));
    published(&github, APP, &[wrong]);
    github.put(path, other);
    let e = fetch(&github, &dir).unwrap_err();
    assert!(e.contains("up-next") && e.contains("version 1.0") && e.contains("1.1"), "{e}");
    assert!(files(&dir).is_empty(), "{:?}", files(&dir));
}

/// The real thing, when the release's files from `tools/release.py --assets` and a catalog from `tools/catalog.py
/// build` are named: `RAINBOS_RELEASE_ASSETS` and `RAINBOS_CATALOG_BUILD` (the folder holding `catalog.json` and
/// `assets/`). The catalog's links are pointed at the stand-in.
#[test]
fn reads_a_release_and_catalog_the_tools_made() {
    let (Some(assets), Some(built)) = (std::env::var_os("RAINBOS_RELEASE_ASSETS"), std::env::var_os("RAINBOS_CATALOG_BUILD"))
    else {
        return;
    };
    let (assets, built) = (PathBuf::from(assets), PathBuf::from(built));
    let github = GitHub::start();
    let mut listed = vec![];
    for f in files(&assets) {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        let bytes = fs::read(&f).unwrap();
        listed.push(format!(r#"{{"name": "{name}", "size": {}, "browser_download_url": "{}/dl/{name}"}}"#, bytes.len(), github.base));
        github.put(&format!("/dl/{name}"), bytes);
    }
    github.put(LATEST_PATH, format!(r#"{{"tag_name": "v0.2.0", "assets": [{}]}}"#, listed.join(",")));
    let catalog: serde_json::Value = serde_json::from_slice(&fs::read(built.join("catalog.json")).unwrap()).unwrap();
    let repository = catalog["repository"].as_str().unwrap().to_string();
    let others = catalog["other_extensions"].as_array().cloned().unwrap_or_default();
    for e in catalog["extensions"].as_array().unwrap().iter().chain(&others) {
        let id = e["id"].as_str().unwrap();
        let urls = e["files"].as_object().map_or_else(|| vec![&e["url"]], |f| f.values().map(|f| &f["url"]).collect());
        for url in urls {
            let url = url.as_str().unwrap();
            let name = url.rsplit('/').next().unwrap();
            github.put(&url.replace(&repository, "/kim/rainbos-extensions"), fs::read(built.join("assets").join(id).join(name)).unwrap());
        }
    }
    github.put(CATALOG_PATH, serde_json::to_string(&catalog).unwrap().replace(&repository, &github.repository()));

    let r = fetch(&github, &cache("real")).unwrap();
    assert_eq!(r.core.name, "RainbOS");
    assert!(!r.core_patch.writes.is_empty());
    assert_eq!(r.extensions.len(), catalog["extensions"].as_array().unwrap().len());
    assert!(r.extensions.iter().all(|e| e.version.is_some() && !e.sites.is_empty()));
}
