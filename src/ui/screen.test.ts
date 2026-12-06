import { describe, expect, it } from "vitest";
import type { Backend, Extension, Player, Refusal } from "../backend/seam";
import { createInstaller, type State } from "../flow/installer";
import { musicMenu, screenFor } from "./screen";

const ext = (id: string, label: string, after: string, menu = "Music"): Extension => ({
  id,
  name: label,
  description: "",
  where: "",
  ready: true,
  menuItem: { menu, after, label },
});

describe("the preview's Music menu", () => {
  it("adds an extension's item after the item it names, highlighted when pointed at", () => {
    const rows = musicMenu([ext("album-artists", "Album Artists", "Artists")], "album-artists");
    expect(rows.map((r) => r.label)).toEqual(["Playlists", "Artists", "Album Artists", "Albums", "Songs", "Podcasts", "Genres"]);
    expect(rows[2]).toEqual({ label: "Album Artists", isNew: true, highlight: true });
  });

  it("highlights only the item pointed at", () => {
    const rows = musicMenu([ext("a", "Album Artists", "Artists"), ext("b", "Composers", "Genres")], "b");
    expect(rows.filter((r) => r.highlight).map((r) => r.label)).toEqual(["Composers"]);
    expect(rows.filter((r) => r.isNew).map((r) => r.label)).toEqual(["Album Artists", "Composers"]);
  });

  it("puts an item whose anchor is missing at the end, and leaves other menus' items out", () => {
    const rows = musicMenu([ext("a", "Audiobooks", "Nowhere"), ext("b", "Gapless", "Shuffle", "Settings")], null);
    expect(rows.map((r) => r.label)).toEqual(["Playlists", "Artists", "Albums", "Songs", "Podcasts", "Genres", "Audiobooks"]);
  });

  it("highlights nothing when pointing at an extension that adds no Music item", () => {
    const rows = musicMenu([ext("a", "Album Artists", "Artists")], "quick-scroll");
    expect(rows.some((r) => r.highlight)).toBe(false);
  });
});

describe("what the iPod and caption say about the player", () => {
  const player: Player = { id: "p", name: "Kim's iPod", model: "iPod 4th generation (mono)", capacity: "20 GB", software: "3.1.1", rainbos: null, rockbox: false };
  const at = (patch: Partial<State>) => ({ ...createInstaller({} as Backend).getState(), player, ...patch });

  it("shows the iPod as it is while it is read, and answers Finder's offer to restore it", () => {
    const s = screenFor(at({ phase: "reading" }), null);
    expect(s.rows.map((r) => r.label)).toEqual(["Kim's iPod", "20 GB", "Version 3.1.1"]);
    expect(s.caption).toMatch(/Finder.*restore.*Cancel/);
  });

  it("gives each refusal its own words", () => {
    const refusals: Refusal[] = [
      { kind: "unsupported-model" },
      { kind: "earlier-build" },
      { kind: "unexpected-layout", detail: "no FAT32 music volume in its partition table" },
      { kind: "unreadable", detail: "permission declined" },
    ];
    const captions = refusals.map((refusal) => screenFor(at({ phase: "refused", refusal }), null).caption);
    expect(new Set(captions).size).toBe(refusals.length);
    expect(captions[2]).toContain("no FAT32 music volume");
    expect(captions[3]).toMatch(/Finder.*Cancel/);
  });

  it("says what replacing Rockbox's loader costs", () => {
    expect(screenFor(at({ phase: "rockbox", player: { ...player, rockbox: true } }), null).caption).toMatch(/Rockbox/);
  });
});
