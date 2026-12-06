import { describe, expect, it } from "vitest";
import type { Extension } from "../backend/seam";
import { musicMenu } from "./screen";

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
