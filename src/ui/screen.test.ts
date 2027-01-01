import { describe, expect, it } from "vitest";
import type { Backend, Extension, Player, Refusal } from "../backend/seam";
import { createInstaller, type State } from "../flow/installer";
import { holdsLabel, menu, musicNotice, onScreen, screenFor, writeWarning } from "./screen";
import { systemOf, wordsFor } from "./system";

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

  it("names every model with an entry for another iPod, and the player's own model's build for older software", () => {
    const model = (name: string, build: string) => ({ name, build, downloads: [] });
    const models = [model("iPod 4th generation (mono)", "RetailOS 3.1.1"), model("Made-up iPod", "Made-up OS 9.9")];
    const caption = (patch: Partial<State>) => screenFor(at({ phase: "refused", models, ...patch }), null).caption;
    expect(caption({ refusal: { kind: "unsupported-model" }, player: { ...player, model: "iPod photo" } })).toBe(
      "This iPod photo can't run RainbOS yet. RainbOS runs on the iPod 4th generation (mono) and the Made-up iPod.",
    );
    expect(caption({ refusal: { kind: "earlier-build" } })).toContain("Update it to RetailOS 3.1.1 in");
    expect(caption({ refusal: { kind: "earlier-build" }, player: { ...player, model: "Made-up iPod" } })).toContain(
      "Update it to Made-up OS 9.9 in",
    );
  });

  it("says a refused iPod's saved copy can go back, when there is one", () => {
    const refusal: Refusal = { kind: "unexpected-layout", detail: "its firmware area's directory doesn't parse" };
    const copy = { id: "a.bin", takenAt: "2026-11-30T12:00:00Z", holds: "apple" as const, problem: null };
    expect(screenFor(at({ phase: "refused", refusal }), null).caption).not.toMatch(/saved/);
    expect(screenFor(at({ phase: "refused", refusal, backups: [copy] }), null).caption).toMatch(
      /won't change it\. A copy of its software is saved on this Mac, and we can put it back\.$/,
    );
  });

  it("says the iPod is ejected and safe to unplug after an install, and where to find each feature", () => {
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
      "Done. Your iPod is ejected and safe to unplug; it restarts with RainbOS. Album Artists: Music › Album Artists. Gapless: Settings › Gapless.",
    );
    const busy = screenFor(
      at({ phase: "done", release, chosen: ["album-artists"], ejectFailed: true, note: "Spotlight is using your iPod." }),
      null,
    );
    expect(busy.caption).toBe(
      "Done. RainbOS is installed, but your iPod couldn't be ejected. Album Artists: Music › Album Artists.\n\nSpotlight is using your iPod.",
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
    const left = screenFor(at({ phase: "done", restored: true, note: "The RainbOS folder couldn't be removed. You can delete it in Finder." }), null);
    expect(left.caption).toMatch(/^Back as it was\..*\n\nThe RainbOS folder couldn't be removed\. You can delete it in Finder\.$/s);
  });

  it("warns what a write changes, where the copy is kept and how to put it back", () => {
    const release = { version: "0.4", core: { name: "RainbOS", description: "" }, extensions: [] };
    const folder = "~/Library/Application Support/RainbOS iPod Installer/backups/p";
    const first = writeWarning(at({ phase: "confirm", release, warning: true, backupFolder: folder }));
    expect(first[0]).toBe("This replaces Apple's software on Kim's iPod with RainbOS 0.4. Your music stays.");
    expect(first.join(" ")).toContain(`in ${folder}.`);
    expect(first.join(" ")).toMatch(/at any time.*choose Put back a saved copy\. If the iPod won't start, first hold Menu \+ centre/);
    expect(first.join(" ")).toMatch(/Finder.*erases your music/);
    const update = writeWarning(at({ phase: "confirm", release, player: { ...player, rainbos: "0.3" }, coreCurrent: false, warning: true }));
    expect(update[0]).toBe("This rewrites the software on Kim's iPod as RainbOS 0.4. Your music stays.");
    expect(update.join(" ")).toContain("in Application Support on this Mac.");
    expect(update.join(" ")).not.toMatch(/[\u2013\u2014]/);
  });

  it("names the saved copy being put back, when it was taken and what it holds", () => {
    const backups = [
      { id: "a.bin", takenAt: "2026-11-30T12:00:00Z", holds: "apple" as const, problem: null },
      { id: "b.bin", takenAt: "2026-12-06T12:00:00Z", holds: null, problem: "It has changed since it was saved." },
    ];
    const offer = screenFor(at({ phase: "restore", connected: true, backups, restoreChoice: "a.bin" }), null);
    expect(offer.caption).toMatch(/^This puts back the copy of your iPod's software saved on 30 November 2026 at \d\d:\d\d, which holds Apple's software,/);
    expect(offer.caption).not.toMatch(/RainbOS folder/);
    const removing = screenFor(at({ phase: "restore", connected: true, backups, restoreChoice: "a.bin", removeRainbos: true }), null);
    expect(removing.caption).toMatch(/The RainbOS folder on it is removed too\. Your music stays\./);
    expect(screenFor(at({ phase: "restore", connected: false, backups, restoreChoice: "a.bin" }), null).caption).toBe(
      "Plug in your iPod to put a saved copy back.",
    );
    expect(holdsLabel(backups[1])).toBe("It has changed since it was saved.");
  });

  it("says what replacing Rockbox's loader costs", () => {
    expect(screenFor(at({ phase: "rockbox", player: { ...player, rockbox: true } }), null).caption).toMatch(/Rockbox/);
  });
});

describe("the words for each system", () => {
  const player: Player = { id: "p", name: "Kim's iPod", model: "iPod 4th generation (mono)", capacity: "20 GB", software: "3.1.1", rainbos: null, rockbox: false };
  const at = (patch: Partial<State>) => ({ ...createInstaller({} as Backend).getState(), player, ...patch });

  it("are chosen from the web view's user agent", () => {
    expect(systemOf("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15")).toBe("mac");
    expect(systemOf("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15")).toBe("linux");
    expect(systemOf("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Edg/120.0")).toBe("windows");
  });

  it("never name the Mac or its apps on Linux or Windows", () => {
    const release = { version: "0.4", core: { name: "RainbOS", description: "" }, extensions: [] };
    const copy = { id: "a.bin", takenAt: "2026-11-30T12:00:00Z", holds: "apple" as const, problem: null };
    const states = [
      at({ phase: "reading" }),
      at({ phase: "refused", refusal: { kind: "earlier-build" }, backups: [copy] }),
      at({ phase: "refused", refusal: { kind: "unreadable", detail: "declined" } }),
      at({ phase: "interrupted", confirmingRestore: true }),
      at({ phase: "restore", backups: [copy], restoreChoice: "a.bin" }),
      at({ phase: "done", release }),
      at({ phase: "done", restored: true }),
    ];
    const music = { tracks: 10, wrongSizes: 2, missing: 0, unlisted: 0, appleSync: true };
    for (const system of ["linux", "windows"] as const) {
      const w = wordsFor(system);
      const text = [
        ...states.map((s) => screenFor(s, null, w).caption),
        ...writeWarning(at({ phase: "confirm", release, warning: true }), w),
        ...(musicNotice(at({ phase: "features", music, musicFixed: 2 }), w)?.lines ?? []),
      ].join("\n");
      expect(text).not.toMatch(/\bMac\b|macOS|Finder/);
      expect(text).toContain("this computer");
    }
  });
});
