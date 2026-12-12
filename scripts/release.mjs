// The app's release: its tag, its files' names and its notes. The build scripts and the release workflow run it as
//   node scripts/release.mjs version            the workspace's version, from src-tauri/Cargo.toml
//   node scripts/release.mjs check-tag <tag>    fails unless the tag is v and that version
//   node scripts/release.mjs names <target>     the target's files' names, one per line: the .dmg, the zipped
//                                               app and the update's .app.tar.gz for a Mac, the AppImage and the
//                                               .deb for Linux, the .msi for Windows
//   node scripts/release.mjs msi-version        the version the .msi carries, which Windows wants as numbers only
//   node scripts/release.mjs beta-tag           the tag of the Linux and Windows beta that a regular release makes
//   node scripts/release.mjs notes [part] [--signed]
//                                               the release notes, from .github/release-notes.md, for the part:
//                                               all (the default), mac or linux-windows. --signed says the Mac app
//                                               is signed and notarised, which drops the steps for opening it
//   node scripts/release.mjs manifest <mac dir> <linux-windows dir>
//                                               latest.json, the update manifest the app's updater reads, from the
//                                               signatures beside the Mac release's and the beta's update files
//   node scripts/release.mjs check-updater-key  fails unless tauri.conf.json holds the updater's real public key
//
// A prerelease tag such as v0.7.0-beta.1 makes one prerelease with every file. A regular tag such as v0.6.0 makes
// two: v0.6.0 with the Mac files, and a beta prerelease on the tag v0.6.0-linux-windows-beta with the Linux and
// Windows files, whose names say beta. A regular release's Mac release also carries latest.json, which GitHub serves
// at releases/latest/download/latest.json, since the Mac release is the repository's Latest. It sends Macs to the
// Mac release's .app.tar.gz and Linux and Windows to the beta's AppImage and .msi.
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
  if (tag.endsWith(BETA_TAG_SUFFIX)) throw new Error(`${tag} is a Linux and Windows beta's tag, which the release makes itself`);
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
const BETA_TAG_SUFFIX = "-linux-windows-beta";

export function isPrerelease(version) {
  return version.includes("-");
}

/** The tag of the Linux and Windows beta prerelease that a regular release makes beside the Mac release. */
export function betaTag(version) {
  return `v${version}${BETA_TAG_SUFFIX}`;
}

export function assetNames(version, target) {
  const base = `RainbOS-iPod-Installer-${version}`;
  // Linux and Windows are in beta: on a regular version their files' names say so.
  const beta = isPrerelease(version) ? base : `${base}-beta`;
  if (target === LINUX_TARGET) return { appimage: `${beta}-linux-x86_64.AppImage`, deb: `${beta}-linux-x86_64.deb` };
  if (target === WINDOWS_TARGET) return { msi: `${beta}-windows-x86_64.msi` };
  const mac = `${base}-mac-${archLabel(target)}`;
  return { dmg: `${mac}.dmg`, zip: `${mac}.app.zip`, updater: `${mac}.app.tar.gz` };
}

const RELEASES = "https://github.com/rainbos-ipod/rainbos-ipod-installer/releases";

/** The update files' signatures, by the asset name each signs: the Mac's .app.tar.gz, the AppImage and the .msi. */
const SIGNED = { mac: "updater", appimage: "appimage", msi: "msi" };

/**
 * latest.json, the manifest Tauri's updater reads, for a regular release. Both kinds of Mac get the universal app
 * from the Mac release; Linux gets the AppImage and Windows the .msi from the beta prerelease beside it. The .deb
 * has no entry, since the app sends people who installed it to the release page instead. `signatures` holds each
 * .sig file's contents, as `tauri build` writes them.
 */
export function updateManifest(version, signatures, { pubDate = new Date().toISOString() } = {}) {
  if (isPrerelease(version)) throw new Error(`${version} is a prerelease, which publishes no update manifest`);
  for (const key of Object.keys(SIGNED))
    if (!signatures[key]?.trim()) throw new Error(`the ${key} update file has no signature`);
  const mac = assetNames(version, "universal-apple-darwin");
  const linux = assetNames(version, LINUX_TARGET);
  const windows = assetNames(version, WINDOWS_TARGET);
  const beta = `${RELEASES}/download/${betaTag(version)}`;
  const macEntry = { url: `${RELEASES}/download/v${version}/${mac.updater}`, signature: signatures.mac.trim() };
  return {
    version,
    notes: `See what's new in ${version}: ${RELEASES}/tag/v${version}`,
    pub_date: pubDate,
    platforms: {
      "darwin-aarch64": macEntry,
      "darwin-x86_64": macEntry,
      "linux-x86_64": { url: `${beta}/${linux.appimage}`, signature: signatures.appimage.trim() },
      "windows-x86_64": { url: `${beta}/${windows.msi}`, signature: signatures.msi.trim() },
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
  all: { blocks: ["mac", "linux-windows"], platforms: "Mac, Linux and Windows" },
  mac: { blocks: ["mac", "mac-only"], platforms: "Mac" },
  "linux-windows": { blocks: ["linux-windows"], platforms: "Linux and Windows" },
};

/** The notes for one part of a release: all its files, the Mac files or the Linux and Windows files. The template
 * keeps the lines between {{#name}} and {{/name}} only for a part that has that block: mac, linux-windows, or
 * mac-only for a Mac release apart from the Linux and Windows beta. A part with the Mac files also keeps
 * mac-unsigned unless `signed` says the Mac app is signed and notarised. It fills in {{version}}, {{platforms}}, {{tag}}, {{betaTag}} and
 * each file's name, such as {{dmg}} or {{msi}}, for the builds the workflow makes. */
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
    betaTag: betaTag(version),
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
    case "beta-tag":
      return betaTag(workspaceVersion(cargo()));
    case "notes": {
      const args = [arg, ...rest].filter((a) => a !== undefined);
      const signed = args.includes("--signed");
      const part = args.find((a) => a !== "--signed");
      const template = readFileSync(`${root}/.github/release-notes.md`, "utf8");
      return releaseNotes(template, workspaceVersion(cargo()), part, { signed }).trimEnd();
    }
    case "manifest": {
      const [macDir, betaDir] = [arg, rest[0]];
      if (!macDir || !betaDir) throw new Error("usage: node scripts/release.mjs manifest <mac dir> <linux-windows dir>");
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
        mac: read(macDir, names[SIGNED.mac]),
        appimage: read(betaDir, names[SIGNED.appimage]),
        msi: read(betaDir, names[SIGNED.msi]),
      };
      return JSON.stringify(updateManifest(version, signatures), null, 2);
    }
    case "check-updater-key":
      checkUpdaterKey(readFileSync(`${root}/src-tauri/crates/app/tauri.conf.json`, "utf8"));
      return "tauri.conf.json holds the updater's public key";
    default:
      throw new Error(
        "usage: node scripts/release.mjs version | check-tag <tag> | names <target> | msi-version | beta-tag | notes [all|mac|linux-windows] [--signed] | manifest <mac dir> <linux-windows dir> | check-updater-key",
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
