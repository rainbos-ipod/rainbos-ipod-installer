import { describe, expect, it } from "vitest";
import type { Backend, Extension, Player, Refusal } from "../backend/seam";
import { createInstaller, type State } from "../flow/installer";
import { menu, onScreen, screenFor } from "./screen";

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

  it("says to eject the iPod after an install, and where to find each feature", () => {
    const release = {
      version: "0.2",
      core: { name: "RainbOS", description: "" },
      extensions: [
        { ...ext("album-artists", "Album Artists", "Artists"), where: "Music › Album Artists" },
        { ...ext("gapless", "Gapless", "Repeat", "Settings"), where: "Settings › Gapless" },
      ],
    };
    const s = screenFor(at({ phase: "done", release, chosen: ["album-artists", "gapless"] }), null);
    expect(s.caption).toBe(
      "Done. Eject it in Finder and unplug it; it restarts with RainbOS. Album Artists: Music › Album Artists. Gapless: Settings › Gapless.",
    );
  });

  it("says on review of an update whether the iPod's software stays as it is", () => {
    const release = { version: "0.2", core: { name: "RainbOS", description: "" }, extensions: [ext("album-artists", "Album Artists", "Artists"), ext("up-next", "Up Next", "Audiobooks")] };
    const update = at({ phase: "confirm", player: { ...player, rainbos: "0.2" }, release, installed: ["album-artists"], chosen: ["up-next"] });
    expect(screenFor({ ...update, coreCurrent: true }, null).caption).toBe(
      "Your iPod's software stays as it is; only its features change. Adds Up Next. Removes Album Artists, keeping its settings.",
    );
    expect(screenFor({ ...update, coreCurrent: false }, null).caption).toBe(
      "Updates to RainbOS 0.2. Adds Up Next. Removes Album Artists, keeping its settings.",
    );
  });

  it("shows the album art's count on the iPod and in the caption while it is made", () => {
    const steps = ["Adding features to your iPod", "Making album art"];
    const s = screenFor(at({ phase: "installing", progress: { steps, done: 1, count: { done: 312, total: 781, unit: "albums" } } }), null);
    expect(s.rows.map((r) => r.label)).toEqual(["Making album art", "312 of 781 albums"]);
    expect(s.bar).toBeCloseTo(312 / 781);
    expect(s.caption).toBe("Making album art: 312 of 781 albums.");
  });

  it("says after an install how many albums got art, or why none was made", () => {
    const release = { version: "0.2", core: { name: "RainbOS", description: "" }, extensions: [] };
    const made = screenFor(at({ phase: "done", release, art: { kind: "made", withArt: 1, withoutArt: 780 } }), null);
    expect(made.caption).toMatch(/1 of 781 albums got art\. The other 780 have no picture in their music files\.$/);
    const failed = screenFor(at({ phase: "done", release, art: { kind: "failed", problem: "no iTunesDB" } }), null);
    expect(failed.caption).toMatch(/Album art wasn't made: no iTunesDB\.$/);
  });

  it("says why a pointed-at feature didn't load at the player's last start", () => {
    const release = { version: "0.2", core: { name: "RainbOS", description: "" }, extensions: [{ ...ext("up-next", "Up Next", "Audiobooks"), description: "Queues songs.", where: "Music" }] };
    const notes = [{ id: "up-next", file: "UP-NEXT.RBX", refused: "memory: no room for its 4516 bytes", memory: null }];
    expect(screenFor(at({ phase: "features", release, notes }), "up-next").caption).toBe(
      "Queues songs. (Music) It didn't load when your iPod last started: memory: no room for its 4516 bytes.",
    );
  });

  it("says when the unfinished install started, asks before putting it back, and says it is back as it was", () => {
    const unfinished = { startedAt: "2026-12-05T12:00:00Z" };
    const offer = screenFor(at({ phase: "interrupted", unfinished }), null);
    expect(offer.title).toBe("Unfinished");
    expect(offer.caption).toMatch(/5 December.*stopped part way/);
    const confirm = screenFor(at({ phase: "interrupted", unfinished, confirmingRestore: true }), null);
    expect(confirm.caption).toMatch(/music stays.*password/i);
    expect(screenFor(at({ phase: "done", restored: true }), null).caption).toMatch(/^Back as it was/);
  });

  it("says what replacing Rockbox's loader costs", () => {
    expect(screenFor(at({ phase: "rockbox", player: { ...player, rockbox: true } }), null).caption).toMatch(/Rockbox/);
  });
});
