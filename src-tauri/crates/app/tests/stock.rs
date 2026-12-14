//! Finding, judging and remembering Apple's software, against made-up firmware. The one test that reads Apple's
//! own restore image runs only when `RAINBOW_STOCK` names it, and skips otherwise.

use firmware_format::synthetic;
use installer_core::model::Model;
use installer_core::stock::sha256_hex;
use rainbow_installer_app::stock::{check, find, is_apple_link};
use std::io::Write;
use std::path::{Path, PathBuf};

/// The real model entry, with the made-up stock binary's hash in place of Apple's.
fn model() -> Model {
    Model { stock_sha256: sha256_hex(&synthetic::stock()), ..Model::ipod_4g_mono() }
}

/// A fresh Downloads folder and a fresh place to remember in, under Cargo's scratch directory.
fn mac(name: &str) -> (PathBuf, PathBuf) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("stock-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    let (downloads, memory) = (dir.join("Downloads"), dir.join("config"));
    std::fs::create_dir_all(&downloads).unwrap();
    (downloads, memory)
}

/// A restore image holding `firmware` as Apple's do, beside other files.
fn restore_image(path: &Path, firmware: &[u8]) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("manifest.plist", opts).unwrap();
    zip.write_all(b"<plist/>").unwrap();
    zip.start_file("Firmware-4.3.1.1", opts).unwrap();
    zip.write_all(firmware).unwrap();
    zip.finish().unwrap();
}

#[test]
fn finds_the_restore_image_in_downloads() {
    let (downloads, memory) = mac("found");
    restore_image(&downloads.join("iPod_4.3.1.1.ipsw"), &synthetic::stock());
    let found = find(&downloads, &model(), &memory).unwrap();
    assert_eq!(found.name, "iPod_4.3.1.1.ipsw");
    assert_eq!(found.path, downloads.join("iPod_4.3.1.1.ipsw").to_string_lossy());
    assert!(!found.remembered);
}

#[test]
fn finds_a_second_download_and_the_rev_a_image() {
    let (downloads, memory) = mac("renamed");
    restore_image(&downloads.join("iPod_4.3.1.1 (1).ipsw"), &synthetic::stock());
    assert_eq!(find(&downloads, &model(), &memory).unwrap().name, "iPod_4.3.1.1 (1).ipsw");

    let (downloads, memory) = mac("rev-a");
    restore_image(&downloads.join("iPod_10.3.1.1.ipsw"), &synthetic::stock());
    assert_eq!(find(&downloads, &model(), &memory).unwrap().name, "iPod_10.3.1.1.ipsw");
}

#[test]
fn finds_nothing_without_the_right_file() {
    let (downloads, memory) = mac("none");
    assert_eq!(find(&downloads, &model(), &memory), None);

    // Right names, wrong contents; and the right contents under a name we don't look for.
    std::fs::write(downloads.join("iPod_4.3.1.1.ipsw"), b"half a download").unwrap();
    restore_image(&downloads.join("iPod_10.3.1.1.ipsw"), &synthetic::area(0x1200, 0x6000));
    restore_image(&downloads.join("something.ipsw"), &synthetic::stock());
    assert_eq!(find(&downloads, &model(), &memory), None);
    assert_eq!(find(&downloads.join("missing"), &model(), &memory), None);
}

#[test]
fn accepts_the_right_file_and_remembers_it_for_later_runs() {
    let (downloads, memory) = mac("remember");
    let elsewhere = downloads.parent().unwrap().join("Documents");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let chosen = elsewhere.join("iPod_4.3.1.1.ipsw");
    restore_image(&chosen, &synthetic::stock());

    let c = check(&chosen, &model(), &memory);
    assert!(c.ok, "{c:?}");
    assert_eq!(c.file.unwrap().name, "iPod_4.3.1.1.ipsw");

    let found = find(&downloads, &model(), &memory).unwrap();
    assert!(found.remembered);
    assert_eq!(found.path, std::fs::canonicalize(&chosen).unwrap().to_string_lossy());

    // Once it is gone, Downloads is looked at again.
    std::fs::remove_file(&chosen).unwrap();
    assert_eq!(find(&downloads, &model(), &memory), None);
}

#[test]
fn each_model_remembers_its_own_file_and_the_4g_monos_memory_from_before_still_counts() {
    let (downloads, memory) = mac("by-model");
    let mono_file = downloads.join("Firmware-4.3.1.1");
    std::fs::write(&mono_file, synthetic::stock()).unwrap();
    // As an app from before other models remembered it.
    std::fs::create_dir_all(&memory).unwrap();
    let path = std::fs::canonicalize(&mono_file).unwrap();
    std::fs::write(memory.join("stock.json"), serde_json::json!({ "path": path }).to_string()).unwrap();

    let made_up_stock = synthetic::area(0x1200, 0x6000);
    let made_up = Model { id: "made-up-ipod".into(), stock_sha256: sha256_hex(&made_up_stock), ..model() };
    let made_up_file = downloads.join("Firmware-made-up");
    std::fs::write(&made_up_file, &made_up_stock).unwrap();
    assert!(check(&made_up_file, &made_up, &memory).ok);

    let mono_found = find(&downloads, &model(), &memory).unwrap();
    assert!(mono_found.remembered);
    assert_eq!(mono_found.path, path.to_string_lossy());
    let made_up_found = find(&downloads, &made_up, &memory).unwrap();
    assert!(made_up_found.remembered);
    assert_eq!(made_up_found.name, "Firmware-made-up");
}

#[test]
fn accepts_the_plain_firmware_binary() {
    let (downloads, memory) = mac("binary");
    let binary = downloads.join("Firmware-4.3.1.1");
    std::fs::write(&binary, synthetic::stock()).unwrap();
    assert!(check(&binary, &model(), &memory).ok);
}

#[test]
fn refuses_a_wrong_file_saying_what_it_was_and_what_to_look_for() {
    let (downloads, memory) = mac("wrong");
    let dmg = downloads.join("iTunes6.dmg");
    std::fs::write(&dmg, b"an installer disk image").unwrap();
    let c = check(&dmg, &model(), &memory);
    assert!(!c.ok);
    assert_eq!(
        c.reason.unwrap(),
        "iTunes6.dmg isn't iPod software. Look for iPod_4.3.1.1.ipsw, which Get it from Apple downloads, or iPod_10.3.1.1.ipsw."
    );
    assert_eq!(find(&downloads, &model(), &memory), None, "a refused file is not remembered");

    let other = downloads.join("iPod_25.1.1.ipsw");
    restore_image(&other, &synthetic::area(0x1200, 0x6000));
    let reason = check(&other, &model(), &memory).reason.unwrap();
    assert!(reason.starts_with("iPod_25.1.1.ipsw is iPod software, but not RetailOS 3.1.1 for the iPod 4th generation (mono)."), "{reason}");

    let empty = downloads.join("iPod_empty.ipsw");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&empty).unwrap());
    zip.start_file("manifest.plist", zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap();
    zip.finish().unwrap();
    assert!(check(&empty, &model(), &memory).reason.unwrap().starts_with("iPod_empty.ipsw is a restore image, but it holds no iPod software."));

    let reason = check(&downloads.join("gone.ipsw"), &model(), &memory).reason.unwrap();
    assert!(reason.starts_with("gone.ipsw couldn't be read ("), "{reason}");
}

#[test]
fn refuses_a_huge_file_without_reading_it() {
    let (downloads, memory) = mac("huge");
    let huge = downloads.join("iPhone_restore.ipsw");
    std::fs::File::create(&huge).unwrap().set_len(6 << 30).unwrap();
    assert!(check(&huge, &model(), &memory).reason.unwrap().starts_with("iPhone_restore.ipsw isn't iPod software."));
}

#[test]
fn opens_only_the_model_entrys_links() {
    let m = Model::ipod_4g_mono();
    assert!(m.stock_downloads.iter().all(|d| is_apple_link(&d.url, &m)));
    assert!(!is_apple_link("https://example.com/iPod_4.3.1.1.ipsw", &m));
    assert!(!is_apple_link("file:///Applications/Calculator.app", &m));
}

/// Apple's own restore image, found in a Downloads folder and accepted against the real model entry.
#[test]
fn finds_and_accepts_apples_restore_image() {
    let Ok(real) = std::env::var("RAINBOW_STOCK") else {
        eprintln!("skipped: set RAINBOW_STOCK to Apple's iPod_4.3.1.1.ipsw or Firmware-4.3.1.1");
        return;
    };
    let (downloads, memory) = mac("apple");
    std::fs::copy(&real, downloads.join("iPod_4.3.1.1.ipsw")).unwrap();
    let model = Model::ipod_4g_mono();
    let found = find(&downloads, &model, &memory).expect("Apple's file is found in Downloads");
    assert!(check(Path::new(&found.path), &model, &memory).ok);
    assert!(find(&downloads, &model, &memory).unwrap().remembered);
}
