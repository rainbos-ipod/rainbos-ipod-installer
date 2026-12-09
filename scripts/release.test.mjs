import { describe, expect, it } from "vitest";
import { archLabel, assetNames, checkTag, releaseNotes, workspaceVersion } from "./release.mjs";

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
});

describe("the release's files", () => {
  it("are named for the version and the Macs they run on", () => {
    expect(archLabel("universal-apple-darwin")).toBe("universal");
    expect(archLabel("aarch64-apple-darwin")).toBe("arm64");
    expect(archLabel("x86_64-apple-darwin")).toBe("x86_64");
    expect(() => archLabel("x86_64-pc-windows-msvc")).toThrow();
    expect(assetNames("0.2.0", "universal-apple-darwin")).toEqual({
      dmg: "Rainbow-iPod-Installer-0.2.0-mac-universal.dmg",
      zip: "Rainbow-iPod-Installer-0.2.0-mac-universal.app.zip",
    });
  });
});

describe("the release notes", () => {
  it("fill in the version and the files' names", () => {
    const notes = releaseNotes("Get {{dmg}} or {{zip}} for {{version}}; {{version}} again.", "0.2.0");
    expect(notes).toBe(
      "Get Rainbow-iPod-Installer-0.2.0-mac-universal.dmg or Rainbow-iPod-Installer-0.2.0-mac-universal.app.zip for 0.2.0; 0.2.0 again.",
    );
  });
});
