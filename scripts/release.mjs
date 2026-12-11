// The app's release: its tag, its files' names and its notes. The build scripts and the release workflow run it as
//   node scripts/release.mjs version            the workspace's version, from src-tauri/Cargo.toml
//   node scripts/release.mjs check-tag <tag>    fails unless the tag is v and that version
//   node scripts/release.mjs names <target>     the target's files' names, one per line: the .dmg and the zipped
//                                               app for a Mac, the AppImage and the .deb for Linux, the .msi for
//                                               Windows
//   node scripts/release.mjs msi-version        the version the .msi carries, which Windows wants as numbers only
//   node scripts/release.mjs notes              the release notes, from .github/release-notes.md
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

export function assetNames(version, target) {
  const base = `RainbOS-iPod-Installer-${version}`;
  if (target === LINUX_TARGET) return { appimage: `${base}-linux-x86_64.AppImage`, deb: `${base}-linux-x86_64.deb` };
  if (target === WINDOWS_TARGET) return { msi: `${base}-windows-x86_64.msi` };
  const mac = `${base}-mac-${archLabel(target)}`;
  return { dmg: `${mac}.dmg`, zip: `${mac}.app.zip` };
}

/** The .msi's version: Windows Installer takes only numbers, so a prerelease such as 0.3.0-beta.1 carries 0.3.0. */
export function msiVersion(version) {
  return version.split("-")[0];
}

/** The notes' template with {{version}} and each file's name, such as {{dmg}} or {{msi}}, filled in for the builds the
 * workflow makes. */
export function releaseNotes(template, version) {
  const names = {
    ...assetNames(version, "universal-apple-darwin"),
    ...assetNames(version, LINUX_TARGET),
    ...assetNames(version, WINDOWS_TARGET),
  };
  let notes = template.replaceAll("{{version}}", version);
  for (const [key, name] of Object.entries(names)) notes = notes.replaceAll(`{{${key}}}`, name);
  return notes;
}

function main([command, arg]) {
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
    case "notes":
      return releaseNotes(readFileSync(`${root}/.github/release-notes.md`, "utf8"), workspaceVersion(cargo())).trimEnd();
    default:
      throw new Error("usage: node scripts/release.mjs version | check-tag <tag> | names <target> | msi-version | notes");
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
