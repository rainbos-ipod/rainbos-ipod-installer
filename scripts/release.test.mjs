import { describe, expect, it } from "vitest";
import { archLabel, assetNames, betaTag, checkTag, msiVersion, releaseNotes, workspaceVersion } from "./release.mjs";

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

  it("is refused when it is the Linux and Windows beta's tag, which the release makes", () => {
    expect(betaTag("0.2.0")).toBe("v0.2.0-linux-windows-beta");
    expect(() => checkTag("v0.2.0-linux-windows-beta", cargo)).toThrow(/beta's tag/);
    expect(() => checkTag("v0.2.0-linux-windows-beta", cargo.replace("0.2.0", "0.2.0-linux-windows-beta"))).toThrow(/beta's tag/);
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
    });
  });

  it("are named for Linux and Windows too, as a beta on a regular version", () => {
    expect(assetNames("0.2.0", "x86_64-unknown-linux-gnu")).toEqual({
      appimage: "RainbOS-iPod-Installer-0.2.0-beta-linux-x86_64.AppImage",
      deb: "RainbOS-iPod-Installer-0.2.0-beta-linux-x86_64.deb",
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
      "RainbOS-iPod-Installer-0.2.0-beta-linux-x86_64.AppImage RainbOS-iPod-Installer-0.2.0-beta-linux-x86_64.deb RainbOS-iPod-Installer-0.2.0-beta-windows-x86_64.msi",
    );
  });

  it("keep only the blocks for their part of the release", () => {
    const template = [
      "For {{platforms}}.",
      "{{#mac-only}}",
      "Linux and Windows are in {{betaTag}}.",
      "{{/mac-only}}",
      "",
      "{{#mac}}",
      "Get {{dmg}}.",
      "{{/mac}}",
      "{{#linux-windows}}",
      "",
      "Beta: get {{msi}}.",
      "{{/linux-windows}}",
      "",
      "Bye.",
      "",
    ].join("\n");
    expect(releaseNotes(template, "0.2.0", "mac")).toBe(
      "For Mac.\nLinux and Windows are in v0.2.0-linux-windows-beta.\n\nGet RainbOS-iPod-Installer-0.2.0-mac-universal.dmg.\n\nBye.\n",
    );
    expect(releaseNotes(template, "0.2.0", "linux-windows")).toBe(
      "For Linux and Windows.\n\nBeta: get RainbOS-iPod-Installer-0.2.0-beta-windows-x86_64.msi.\n\nBye.\n",
    );
    expect(releaseNotes(template, "0.3.0-beta.1")).toBe(
      "For Mac, Linux and Windows.\n\nGet RainbOS-iPod-Installer-0.3.0-beta.1-mac-universal.dmg.\n\nBeta: get RainbOS-iPod-Installer-0.3.0-beta.1-windows-x86_64.msi.\n\nBye.\n",
    );
    expect(() => releaseNotes(template, "0.2.0", "ios")).toThrow(/not a part/);
  });

  it("keep the steps for opening an unsigned Mac app only when the Mac app is unsigned", () => {
    const template = ["Get {{dmg}}.", "{{#mac-unsigned}}", "Click Open Anyway.", "{{/mac-unsigned}}", "Bye.", ""].join("\n");
    expect(releaseNotes(template, "0.2.0", "mac")).toBe(
      "Get RainbOS-iPod-Installer-0.2.0-mac-universal.dmg.\nClick Open Anyway.\nBye.\n",
    );
    expect(releaseNotes(template, "0.3.0-beta.1", "all")).toContain("Open Anyway");
    expect(releaseNotes(template, "0.2.0", "mac", { signed: true })).toBe("Get RainbOS-iPod-Installer-0.2.0-mac-universal.dmg.\nBye.\n");
    expect(releaseNotes(template, "0.3.0-beta.1", "all", { signed: true })).not.toContain("Open Anyway");
    expect(releaseNotes(template, "0.2.0", "linux-windows")).not.toContain("Open Anyway");
  });
});
