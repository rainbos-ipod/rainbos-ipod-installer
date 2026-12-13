import { describe, expect, it } from "vitest";
import {
  archLabel,
  assetNames,
  betaTag,
  checkTag,
  checkUpdaterKey,
  msiVersion,
  releaseNotes,
  updateManifest,
  workspaceVersion,
} from "./release.mjs";

const cargo = `[workspace]
members = ["crates/app"]

[workspace.package]
edition = "2021"
version = "0.2.0"
`;

describe("an app tag", () => {
  it("is v and the workspace's version", () => {
    expect(workspaceVersion(cargo)).toBe("0.2.0");
    expect(checkTag("v0.2.0", cargo)).toBe("0.2.0");
    expect(checkTag("v0.3.0-beta.1", cargo.replace("0.2.0", "0.3.0-beta.1"))).toBe("0.3.0-beta.1");
  });

  it("is refused when it names another version or isn't an app tag", () => {
    expect(() => checkTag("v0.2.1", cargo)).toThrow(/v0\.2\.1.*0\.2\.0/);
    expect(() => checkTag("0.2.0", cargo)).toThrow(/vX\.Y\.Z/);
    expect(() => checkTag("album-artists/v1.0", cargo)).toThrow(/vX\.Y\.Z/);
  });

  it("is refused when it is the Windows beta's tag, which the release makes", () => {
    expect(betaTag("0.2.0")).toBe("v0.2.0-windows-beta");
    expect(() => checkTag("v0.2.0-windows-beta", cargo)).toThrow(/beta's tag/);
    expect(() => checkTag("v0.2.0-windows-beta", cargo.replace("0.2.0", "0.2.0-windows-beta"))).toThrow(/beta's tag/);
  });
});

describe("the release's files", () => {
  it("are named for the version and the Macs they run on", () => {
    expect(archLabel("universal-apple-darwin")).toBe("universal");
    expect(archLabel("aarch64-apple-darwin")).toBe("arm64");
    expect(archLabel("x86_64-apple-darwin")).toBe("x86_64");
    expect(() => archLabel("x86_64-pc-windows-msvc")).toThrow();
    expect(assetNames("0.2.0", "universal-apple-darwin")).toEqual({
      dmg: "RainbOS-iPod-Installer-0.2.0-mac-universal.dmg",
      zip: "RainbOS-iPod-Installer-0.2.0-mac-universal.app.zip",
      updater: "RainbOS-iPod-Installer-0.2.0-mac-universal.app.tar.gz",
    });
  });

  it("are named for Linux and Windows too, Windows as a beta on a regular version", () => {
    expect(assetNames("0.2.0", "x86_64-unknown-linux-gnu")).toEqual({
      appimage: "RainbOS-iPod-Installer-0.2.0-linux-x86_64.AppImage",
      deb: "RainbOS-iPod-Installer-0.2.0-linux-x86_64.deb",
    });
    expect(assetNames("0.2.0", "x86_64-pc-windows-msvc")).toEqual({ msi: "RainbOS-iPod-Installer-0.2.0-beta-windows-x86_64.msi" });
    expect(assetNames("0.3.0-beta.1", "x86_64-unknown-linux-gnu").appimage).toBe(
      "RainbOS-iPod-Installer-0.3.0-beta.1-linux-x86_64.AppImage",
    );
    expect(assetNames("0.3.0-beta.1", "x86_64-pc-windows-msvc").msi).toBe("RainbOS-iPod-Installer-0.3.0-beta.1-windows-x86_64.msi");
    expect(() => assetNames("0.2.0", "aarch64-unknown-linux-gnu")).toThrow();
  });

  it("give the .msi a version of numbers only", () => {
    expect(msiVersion("0.2.0")).toBe("0.2.0");
    expect(msiVersion("0.3.0-beta.1")).toBe("0.3.0");
  });
});

describe("the release notes", () => {
  it("fill in the version and the files' names", () => {
    const notes = releaseNotes("Get {{dmg}} or {{zip}} for {{version}}; {{version}} again.", "0.2.0");
    expect(notes).toBe(
      "Get RainbOS-iPod-Installer-0.2.0-mac-universal.dmg or RainbOS-iPod-Installer-0.2.0-mac-universal.app.zip for 0.2.0; 0.2.0 again.",
    );
    expect(releaseNotes("{{appimage}} {{deb}} {{msi}}", "0.2.0")).toBe(
      "RainbOS-iPod-Installer-0.2.0-linux-x86_64.AppImage RainbOS-iPod-Installer-0.2.0-linux-x86_64.deb RainbOS-iPod-Installer-0.2.0-beta-windows-x86_64.msi",
    );
  });

  it("keep only the blocks for their part of the release", () => {
    const template = [
      "For {{platforms}}.",
      "{{#release-only}}",
      "Windows is in {{betaTag}}.",
      "{{/release-only}}",
      "",
      "{{#mac}}",
      "Get {{dmg}}.",
      "{{/mac}}",
      "{{#linux}}",
      "Get {{appimage}}.",
      "{{/linux}}",
      "{{#windows}}",
      "",
      "Beta: get {{msi}}.",
      "{{/windows}}",
      "",
      "Bye.",
      "",
    ].join("\n");
    expect(releaseNotes(template, "0.2.0", "release")).toBe(
      "For Mac and Linux.\nWindows is in v0.2.0-windows-beta.\n\nGet RainbOS-iPod-Installer-0.2.0-mac-universal.dmg.\nGet RainbOS-iPod-Installer-0.2.0-linux-x86_64.AppImage.\n\nBye.\n",
    );
    expect(releaseNotes(template, "0.2.0", "windows")).toBe(
      "For Windows.\n\nBeta: get RainbOS-iPod-Installer-0.2.0-beta-windows-x86_64.msi.\n\nBye.\n",
    );
    expect(releaseNotes(template, "0.3.0-beta.1")).toBe(
      "For Mac, Linux and Windows.\n\nGet RainbOS-iPod-Installer-0.3.0-beta.1-mac-universal.dmg.\nGet RainbOS-iPod-Installer-0.3.0-beta.1-linux-x86_64.AppImage.\n\nBeta: get RainbOS-iPod-Installer-0.3.0-beta.1-windows-x86_64.msi.\n\nBye.\n",
    );
    expect(() => releaseNotes(template, "0.2.0", "ios")).toThrow(/not a part/);
  });

  it("keep the steps for opening an unsigned Mac app only when the Mac app is unsigned", () => {
    const template = ["Get {{dmg}}.", "{{#mac-unsigned}}", "Click Open Anyway.", "{{/mac-unsigned}}", "Bye.", ""].join("\n");
    expect(releaseNotes(template, "0.2.0", "release")).toBe(
      "Get RainbOS-iPod-Installer-0.2.0-mac-universal.dmg.\nClick Open Anyway.\nBye.\n",
    );
    expect(releaseNotes(template, "0.3.0-beta.1", "all")).toContain("Open Anyway");
    expect(releaseNotes(template, "0.2.0", "release", { signed: true })).toBe("Get RainbOS-iPod-Installer-0.2.0-mac-universal.dmg.\nBye.\n");
    expect(releaseNotes(template, "0.3.0-beta.1", "all", { signed: true })).not.toContain("Open Anyway");
    expect(releaseNotes(template, "0.2.0", "windows")).not.toContain("Open Anyway");
  });
});

describe("the update manifest", () => {
  const signatures = { mac: "mac-sig", appimage: "appimage-sig", msi: "msi-sig" };
  const download = "https://github.com/rainbos-ipod/rainbos-ipod-installer/releases/download";

  it("sends Macs and Linux to the release and Windows to its beta, each with its signature", () => {
    const manifest = updateManifest("0.7.0", signatures, { pubDate: "2026-12-12T17:00:00.000Z" });
    expect(manifest).toEqual({
      version: "0.7.0",
      notes: "See what's new in 0.7.0: https://github.com/rainbos-ipod/rainbos-ipod-installer/releases/tag/v0.7.0",
      pub_date: "2026-12-12T17:00:00.000Z",
      platforms: {
        "darwin-aarch64": { url: `${download}/v0.7.0/RainbOS-iPod-Installer-0.7.0-mac-universal.app.tar.gz`, signature: "mac-sig" },
        "darwin-x86_64": { url: `${download}/v0.7.0/RainbOS-iPod-Installer-0.7.0-mac-universal.app.tar.gz`, signature: "mac-sig" },
        "linux-x86_64": {
          url: `${download}/v0.7.0/RainbOS-iPod-Installer-0.7.0-linux-x86_64.AppImage`,
          signature: "appimage-sig",
        },
        "windows-x86_64": {
          url: `${download}/v0.7.0-windows-beta/RainbOS-iPod-Installer-0.7.0-beta-windows-x86_64.msi`,
          signature: "msi-sig",
        },
      },
    });
  });

  it("is refused for a prerelease, which never offers itself as an update", () => {
    expect(() => updateManifest("0.7.0-beta.1", signatures)).toThrow(/prerelease/);
  });

  it("is refused when a platform's signature is missing or empty", () => {
    expect(() => updateManifest("0.7.0", { ...signatures, msi: undefined })).toThrow(/msi/);
    expect(() => updateManifest("0.7.0", { ...signatures, appimage: " \n" })).toThrow(/appimage/);
  });
});

describe("the updater's public key", () => {
  const conf = (pubkey) => JSON.stringify({ plugins: { updater: { pubkey } } });
  const real = Buffer.from("untrusted comment: minisign public key: 0123456789ABCDEF\nRWQBAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4fICEiIw==\n").toString("base64");

  it("is a minisign public key, as tauri signer generate writes it", () => {
    expect(() => checkUpdaterKey(conf(real))).not.toThrow();
  });

  it("is refused while tauri.conf.json holds the placeholder or nothing", () => {
    expect(() => checkUpdaterKey(conf("REPLACE-WITH-rainbos-updater.key.pub"))).toThrow(/public key/);
    expect(() => checkUpdaterKey(JSON.stringify({}))).toThrow(/public key/);
  });
});
