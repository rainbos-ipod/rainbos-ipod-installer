import { describe, expect, it } from "vitest";
import type { Extension } from "../backend/seam";
import { menu, onScreen } from "./screen";

const ext = (id: string, label: string, after: string, menuName = "Music"): Extension => ({
  id,
  name: label,
  description: "",
  where: "",
  ready: true,
  menuItem: { menu: menuName, after, label },
});

const MUSIC = ["Playlists", "Artists", "Albums", "Songs", "Podcasts", "Genres", "Composers", "Audiobooks"];

describe("the preview's menus", () => {
  it("adds an extension's item after the item it names, highlighted when pointed at", () => {
    const rows = menu("Music", [ext("album-artists", "Album Artists", "Artists")], "album-artists");
    expect(rows.map((r) => r.label)).toEqual(["Playlists", "Artists", "Album Artists", ...MUSIC.slice(2)]);
    expect(rows[2]).toEqual({ label: "Album Artists", isNew: true, highlight: true });
  });

  it("highlights only the item pointed at", () => {
    const rows = menu("Music", [ext("a", "Album Artists", "Artists"), ext("b", "Up Next", "Audiobooks")], "b");
    expect(rows.filter((r) => r.highlight).map((r) => r.label)).toEqual(["Up Next"]);
    expect(rows.filter((r) => r.isNew).map((r) => r.label)).toEqual(["Album Artists", "Up Next"]);
  });

  it("puts an item whose anchor is missing at the end, and leaves other menus' items out", () => {
    const rows = menu("Music", [ext("a", "Hello", "Nowhere"), ext("b", "Gapless", "Repeat", "Settings")], null);
    expect(rows.map((r) => r.label)).toEqual([...MUSIC, "Hello"]);
  });

  it("adds a Settings item to Apple's Settings menu", () => {
    const rows = menu("Settings", [ext("gapless", "Gapless", "Repeat", "Settings")], "gapless");
    expect(rows.slice(2, 6).map((r) => r.label)).toEqual(["Shuffle", "Repeat", "Gapless", "Backlight Timer"]);
    expect(rows[4]).toEqual({ label: "Gapless", isNew: true, highlight: true });
  });

  it("highlights nothing when pointing at an extension that adds no item to the menu", () => {
    const rows = menu("Music", [ext("a", "Album Artists", "Artists")], "quick-scroll");
    expect(rows.some((r) => r.highlight)).toBe(false);
  });
});

describe("what fits on the iPod's screen", () => {
  const rows = (n: number, lit?: number) => Array.from({ length: n }, (_, i) => ({ label: `${i}`, ...(i === lit ? { highlight: true } : {}) }));

  it("shows the top of a long menu when nothing lower is highlighted", () => {
    expect(onScreen(rows(10, 2), 6).map((r) => r.label)).toEqual(["0", "1", "2", "3", "4", "5"]);
    expect(onScreen(rows(10), 6)).toHaveLength(6);
  });

  it("scrolls so a highlighted row below the screen is the last one shown, as the iPod scrolls", () => {
    expect(onScreen(rows(15, 9), 6).map((r) => r.label)).toEqual(["4", "5", "6", "7", "8", "9"]);
  });
});
