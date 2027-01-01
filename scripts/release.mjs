// The app's release: its tag, its files' names and its notes. The build scripts and the release workflow run it as
//   node scripts/release.mjs version            the workspace's version, from src-tauri/Cargo.toml
//   node scripts/release.mjs check-tag <tag>    fails unless the tag is v and that version
//   node scripts/release.mjs names <target>     the target's files' names, one per line: the .dmg, the zipped
//                                               app and the update's .app.tar.gz for a Mac, the AppImage for
//                                               Linux, the .msi for Windows
//   node scripts/release.mjs msi-version        the version the .msi carries, which Windows wants as numbers only
//   node scripts/release.mjs notes [part] [--signed]
//                                               the release notes, from .github/release-notes.md, for the part:
//                                               all (the default). --signed says the Mac app is signed and
//                                               notarised, which drops the steps for opening it
//   node scripts/release.mjs manifest <release dir>
//                                               latest.json, the update manifest the app's updater reads, from the
//                                               signatures beside the release's update files
//   node scripts/release.mjs check-updater-key  fails unless tauri.conf.json holds the updater's real public key
//
// Both a regular tag such as v0.7.0 and a prerelease tag such as v0.7.0-beta.1 make one release with Mac, Linux and
// Windows together. A regular release also carries latest.json, which GitHub serves at
// releases/latest/download/latest.json, sending Macs to its .app.tar.gz, Linux to its AppImage and Windows to its
// .msi.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));

/** The version in Cargo.toml's [workspace.package], which every crate and the app's bundle use. */
export function workspaceVersion(cargoToml) {
  const section = cargoToml.split(/^\[workspace\.package\]\s*$/m)[1]?.split(/^\[/m)[0] ?? "";
  const version = section.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
  if (!version) throw new Error("src-tauri/Cargo.toml has no [workspace.package] version");
  return version;
}

/** The version an app tag names. App tags are vX.Y.Z, optionally with a prerelease suffix such as -beta.1. */
export function checkTag(tag, cargoToml) {
  const tagged = tag.match(/^v(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)$/)?.[1];
  if (!tagged) throw new Error(`${tag} is not an app tag; app tags are vX.Y.Z`);
  const version = workspaceVersion(cargoToml);
  if (tagged !== version) throw new Error(`the tag ${tag} doesn't match the app's version ${version} in src-tauri/Cargo.toml`);
  return version;
}

/** How a file's name says which Macs it runs on. */
export function archLabel(target) {
  const labels = { "universal-apple-darwin": "universal", "aarch64-apple-darwin": "arm64", "x86_64-apple-darwin": "x86_64" };
  const label = labels[target];
  if (!label) throw new Error(`${target} is not a Mac target`);
  return label;
}

export const LINUX_TARGET = "x86_64-unknown-linux-gnu";
export const WINDOWS_TARGET = "x86_64-pc-windows-msvc";

export function isPrerelease(version) {
  return version.includes("-");
}

export function assetNames(version, target) {
  const base = `RainbOS-iPod-Installer-${version}`;
  if (target === LINUX_TARGET) return { appimage: `${base}-linux-x86_64.AppImage` };
  if (target === WINDOWS_TARGET) return { msi: `${base}-windows-x86_64.msi` };
  const mac = `${base}-mac-${archLabel(target)}`;
  return { dmg: `${mac}.dmg`, zip: `${mac}.app.zip`, updater: `${mac}.app.tar.gz` };
}

const RELEASES = "https://github.com/rainbos-ipod/rainbos-ipod-installer/releases";

/** The update files' signatures, by the asset name each signs: the Mac's .app.tar.gz, the AppImage and the .msi. */
const SIGNED = { mac: "updater", appimage: "appimage", msi: "msi" };

/**
 * latest.json, the manifest Tauri's updater reads, for a regular release. Both kinds of Mac get the universal app
 * and Linux the AppImage from the release; Windows gets the .msi from the beta prerelease beside it. `signatures`
 * holds each .sig file's contents, as `tauri build` writes them.
 */
export function updateManifest(version, signatures, { pubDate = new Date().toISOString() } = {}) {
  if (isPrerelease(version)) throw new Error(`${version} is a prerelease, which publishes no update manifest`);
  for (const key of Object.keys(SIGNED))
    if (!signatures[key]?.trim()) throw new Error(`the ${key} update file has no signature`);
  const mac = assetNames(version, "universal-apple-darwin");
  const linux = assetNames(version, LINUX_TARGET);
  const windows = assetNames(version, WINDOWS_TARGET);
  const release = `${RELEASES}/download/v${version}`;
  const macEntry = { url: `${release}/${mac.updater}`, signature: signatures.mac.trim() };
  return {
    version,
    notes: `See what's new in ${version}: ${RELEASES}/tag/v${version}`,
    pub_date: pubDate,
    platforms: {
      "darwin-aarch64": macEntry,
      "darwin-x86_64": macEntry,
      "linux-x86_64": { url: `${release}/${linux.appimage}`, signature: signatures.appimage.trim() },
      "windows-x86_64": { url: `${release}/${windows.msi}`, signature: signatures.msi.trim() },
    },
  };
}

/** Fails unless tauri.conf.json's updater public key is a minisign public key, as `tauri signer generate` writes. */
export function checkUpdaterKey(tauriConf) {
  const pubkey = JSON.parse(tauriConf).plugins?.updater?.pubkey ?? "";
  const decoded = Buffer.from(pubkey, "base64").toString("utf8");
  if (!decoded.startsWith("untrusted comment: minisign public key"))
    throw new Error("tauri.conf.json's plugins.updater.pubkey is not the updater's public key; set it to the contents of the .key.pub file");
}

/** The .msi's version: Windows Installer takes only numbers, so a prerelease such as 0.3.0-beta.1 carries 0.3.0. */
export function msiVersion(version) {
  return version.split("-")[0];
}

const PARTS = {
  all: { blocks: ["mac", "linux", "windows"], platforms: "Mac, Linux and Windows" },
};

/** The notes for the release. The template keeps the lines between {{#name}} and {{/name}} only for a part that has
 * that block: mac, linux, windows, and mac-unsigned unless `signed` says the Mac app is signed and notarised. It
 * fills in {{version}}, {{platforms}}, {{tag}} and each file's name, such as {{dmg}} or {{msi}}. */
export function releaseNotes(template, version, part = "all", { signed = false } = {}) {
  const chosen = Object.hasOwn(PARTS, part) ? PARTS[part] : undefined;
  if (!chosen) throw new Error(`${part} is not a part of the release; the parts are ${Object.keys(PARTS).join(", ")}`);
  const blocks = chosen.blocks.includes("mac") && !signed ? [...chosen.blocks, "mac-unsigned"] : chosen.blocks;
  const names = {
    ...assetNames(version, "universal-apple-darwin"),
    ...assetNames(version, LINUX_TARGET),
    ...assetNames(version, WINDOWS_TARGET),
    version,
    platforms: chosen.platforms,
    tag: `v${version}`,
  };
  let notes = template
    .replace(/^\{\{#([\w-]+)\}\}\n([\s\S]*?)^\{\{\/\1\}\}\n?/gm, (_, block, body) => (blocks.includes(block) ? body : ""))
    .replace(/\n{3,}/g, "\n\n");
  for (const [key, name] of Object.entries(names)) notes = notes.replaceAll(`{{${key}}}`, name);
  return notes;
}

function main([command, arg, ...rest]) {
  const cargo = () => readFileSync(`${root}/src-tauri/Cargo.toml`, "utf8");
  switch (command) {
    case "version":
      return workspaceVersion(cargo());
    case "check-tag":
      return checkTag(arg ?? "", cargo());
    case "names": {
      return Object.values(assetNames(workspaceVersion(cargo()), arg ?? "")).join("\n");
    }
    case "msi-version":
      return msiVersion(workspaceVersion(cargo()));
    case "notes": {
      const args = [arg, ...rest].filter((a) => a !== undefined);
      const signed = args.includes("--signed");
      const part = args.find((a) => a !== "--signed");
      const template = readFileSync(`${root}/.github/release-notes.md`, "utf8");
      return releaseNotes(template, workspaceVersion(cargo()), part, { signed }).trimEnd();
    }
    case "manifest": {
      const releaseDir = arg;
      const winDir = rest[0] ?? releaseDir;
      if (!releaseDir) throw new Error("usage: node scripts/release.mjs manifest <release dir>");
      const version = workspaceVersion(cargo());
      const names = { ...assetNames(version, "universal-apple-darwin"), ...assetNames(version, LINUX_TARGET), ...assetNames(version, WINDOWS_TARGET) };
      const read = (dir, name) => {
        try {
          return readFileSync(`${dir}/${name}.sig`, "utf8");
        } catch {
          return undefined;
        }
      };
      const signatures = {
        mac: read(releaseDir, names[SIGNED.mac]),
        appimage: read(releaseDir, names[SIGNED.appimage]),
        msi: read(winDir, names[SIGNED.msi]),
      };
      return JSON.stringify(updateManifest(version, signatures), null, 2);
    }
    case "check-updater-key":
      checkUpdaterKey(readFileSync(`${root}/src-tauri/crates/app/tauri.conf.json`, "utf8"));
      return "tauri.conf.json holds the updater's public key";
    default:
      throw new Error(
        "usage: node scripts/release.mjs version | check-tag <tag> | names <target> | msi-version | notes [all] [--signed] | manifest <release dir> | check-updater-key",
      );
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  try {
    console.log(main(process.argv.slice(2)));
  } catch (e) {
    console.error(`release: ${e.message}`);
    process.exit(1);
  }
}
