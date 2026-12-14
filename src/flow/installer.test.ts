import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Backend, PlayerReport } from "../backend/seam";
import { createMockBackend } from "../dev/mock";
import type { Scenario } from "../dev/scenarios";
import { musicNotice, screenFor } from "../ui/screen";
import { canRestore, changeOf, compareVersions, createInstaller, installButton, reviewSummary, type Installer } from "./installer";

let installer: Installer;
let stop: () => void;

function start(backend: Backend) {
  installer = createInstaller(backend);
  stop = installer.start();
  return installer;
}

const settle = () => vi.runAllTimersAsync();

async function arrive(scenario: Scenario, backend = createMockBackend(scenario)) {
  start(backend);
  await settle();
  return backend;
}

const state = () => installer.getState();

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  stop?.();
  vi.useRealTimers();
});

describe("with Apple's file in Downloads", () => {
  it("waits for the iPod, then offers the file it found", async () => {
    start(createMockBackend("fresh-found"));
    expect(state().phase).toBe("waiting");
    await settle();
    expect(state().phase).toBe("firmware");
    expect(state().player?.name).toBe("Michael's iPod");
    expect(state().stock).toMatchObject({ kind: "found", file: { name: "iPod_4.3.1.1.ipsw" } });
  });

  it("walks from the found file to done, installing what was chosen", async () => {
    const backend = await arrive("fresh-found");
    const install = vi.spyOn(backend, "install");
    installer.useFoundStock();
    await settle();
    expect(state().phase).toBe("features");
    expect(state().chosen).toContain("album-artists");
    installer.review();
    expect(state().phase).toBe("confirm");
    installer.install();
    installer.agree();
    expect(state().phase).toBe("installing");
    await vi.advanceTimersByTimeAsync(1);
    expect(state().progress?.done).toBe(0);
    await settle();
    expect(state().phase).toBe("done");
    expect(state().progress?.done).toBe(state().progress?.steps.length);
    expect(install).toHaveBeenCalledWith(
      expect.objectContaining({ playerId: state().player?.id, stockPath: expect.stringMatching(/iPod_4\.3\.1\.1\.ipsw$/) }),
      expect.any(Function),
    );
    expect(install.mock.calls[0][0].extensions).toEqual(state().chosen);
    expect(install.mock.calls[0][0].removeRockbox).toBe(false);
  });

  it("goes back from review to features and from features to Apple's software", async () => {
    await arrive("fresh-found");
    installer.useFoundStock();
    await settle();
    installer.review();
    installer.back();
    expect(state().phase).toBe("features");
    installer.back();
    expect(state().phase).toBe("firmware");
    expect(state().stock.kind).toBe("ok");
    installer.next();
    expect(state().phase).toBe("features");
  });

  it("offers the installed features on the same iPod after starting again", async () => {
    await arrive("fresh-found");
    installer.useFoundStock();
    await settle();
    installer.toggle("album-artists");
    installer.toggle("quick-scroll");
    const chosen = state().chosen;
    installer.review();
    installer.install();
    installer.agree();
    await settle();
    installer.startAgain();
    await settle();
    expect(state().phase).toBe("features");
    expect(state().player?.rainbos).not.toBeNull();
    expect(state().chosen).toEqual(chosen);
  });
});

describe("making album art", () => {
  it("counts the albums read while the art is made, then says how many got art", async () => {
    await arrive("fresh-found");
    installer.useFoundStock();
    await settle();
    expect(state().chosen).toContain("album-art");
    installer.review();
    installer.install();
    installer.agree();
    const counts: number[] = [];
    const unsubscribe = installer.subscribe(() => {
      const p = state().progress;
      if (p?.count && counts[counts.length - 1] !== p.count.done) counts.push(p.count.done);
    });
    await settle();
    unsubscribe();
    expect(counts[0]).toBe(0);
    expect(counts[counts.length - 1]).toBe(781);
    expect(counts).toEqual([...counts].sort((a, b) => a - b));
    expect(state().phase).toBe("done");
    expect(state().art).toEqual({ kind: "made", withArt: 412, withoutArt: 369 });
  });

  it("makes no art and reports none when Album Art isn't chosen", async () => {
    await arrive("fresh-found");
    installer.useFoundStock();
    await settle();
    installer.toggle("album-art");
    installer.review();
    installer.install();
    installer.agree();
    await settle();
    expect(state().progress?.steps).not.toContain("Making album art");
    expect(state().art).toBeNull();
  });
});

describe("with no file yet", () => {
  it("opens Apple's link and accepts the chosen file", async () => {
    const backend = await arrive("fresh-none");
    const openLink = vi.spyOn(backend, "openLink");
    expect(state().phase).toBe("firmware");
    expect(state().stock.kind).toBe("missing");
    installer.getFromApple();
    await settle();
    expect(openLink).toHaveBeenCalledWith(expect.stringMatching(/^https:\/\/secure-appldnld\.apple\.com\/.*iPod_4\.3\.1\.1\.ipsw$/));
    installer.chooseStockFile();
    await settle();
    expect(state().stock.kind).toBe("ok");
    installer.next();
    expect(state().phase).toBe("features");
  });

  it("stays put when the person cancels the dialog", async () => {
    const backend = await arrive("fresh-none");
    vi.spyOn(backend, "chooseStockFile").mockResolvedValue(null);
    installer.chooseStockFile();
    await settle();
    expect(state().phase).toBe("firmware");
    expect(state().stock.kind).toBe("missing");
  });

  it("can't move on without the file", async () => {
    await arrive("fresh-none");
    installer.next();
    expect(state().phase).toBe("firmware");
  });
});

describe("dropping a file on the window", () => {
  /** A backend whose drops the test makes. */
  function droppable(scenario: Scenario) {
    const backend = createMockBackend(scenario);
    let onDrop: (path: string) => void = () => {};
    backend.watchDrops = (cb) => {
      onDrop = cb;
      return () => (onDrop = () => {});
    };
    return { backend, drop: (path: string) => onDrop(path) };
  }

  it("accepts the right file", async () => {
    const { backend, drop } = droppable("fresh-none");
    await arrive("fresh-none", backend);
    drop("/Users/you/Desktop/iPod_4.3.1.1.ipsw");
    await settle();
    expect(state().stock).toMatchObject({ kind: "ok", file: { path: "/Users/you/Desktop/iPod_4.3.1.1.ipsw" } });
    installer.next();
    expect(state().phase).toBe("features");
  });

  it("refuses a wrong file with the reason and stays on the step", async () => {
    const { backend, drop } = droppable("fresh-found");
    await arrive("fresh-found", backend);
    drop("/Users/you/Desktop/iTunes6.dmg");
    await settle();
    expect(state().phase).toBe("firmware");
    expect(state().stock).toMatchObject({ kind: "wrong", reason: expect.stringContaining("iTunes6.dmg") });
  });

  it("ignores a drop on any other step", async () => {
    const { backend, drop } = droppable("fresh-found");
    await arrive("fresh-found", backend);
    const check = vi.spyOn(backend, "checkStock");
    installer.useFoundStock();
    await settle();
    check.mockClear();
    drop("/Users/you/Desktop/iTunes6.dmg");
    await settle();
    expect(check).not.toHaveBeenCalled();
    expect(state()).toMatchObject({ phase: "features", stock: { kind: "ok" } });
  });

  it("stops listening when the installer stops", async () => {
    const { backend, drop } = droppable("fresh-none");
    await arrive("fresh-none", backend);
    const check = vi.spyOn(backend, "checkStock");
    stop();
    drop("/Users/you/Desktop/iPod_4.3.1.1.ipsw");
    await settle();
    expect(check).not.toHaveBeenCalled();
  });
});

describe("with the wrong file first", () => {
  it("refuses it with the reason, stays on the step, then accepts the right one", async () => {
    await arrive("wrong-file");
    installer.chooseStockFile();
    await settle();
    expect(state().phase).toBe("firmware");
    expect(state().stock).toMatchObject({ kind: "wrong", reason: expect.stringContaining("iPod_4.3.1.1.ipsw") });
    installer.chooseStockFile();
    await settle();
    expect(state().stock.kind).toBe("ok");
  });
});

describe("with RainbOS already installed", () => {
  it("skips Apple's software, ticks what is on the iPod and what is new, and leaves off what was removed", async () => {
    await arrive("update");
    expect(state().phase).toBe("features");
    expect(state().stock).toMatchObject({ kind: "ok", file: { remembered: true } });
    expect(state().installed).toEqual(["album-artists"]);
    // Quick Scroll is new in this release; Battery percentage and Crossfeed were offered before and left off.
    expect(state().chosen).toEqual(["album-artists", "quick-scroll"]);
  });

  it("ticks only what is installed when nothing says what was offered before", async () => {
    const mock = createMockBackend("update");
    await arrive("update", { ...mock, readInstalled: async () => ({ extensions: ["album-artists"], versions: {}, offered: [], notes: [], crashes: [] }) });
    expect(state().chosen).toEqual(["album-artists"]);
  });

  it("doesn't choose an installed extension the release no longer has, and names it as removed", async () => {
    const mock = createMockBackend("update");
    const onPlayer = await mock.readInstalled("mock-michael");
    await arrive("update", { ...mock, readInstalled: async () => ({ ...onPlayer, extensions: ["album-artists", "old-thing"] }) });
    expect(state().chosen).not.toContain("old-thing");
    installer.review();
    expect(reviewSummary(state()).removing).toEqual(["old-thing"]);
  });

  it("keeps what the player wrote at its last start", async () => {
    await arrive("update");
    expect(state().notes).toContainEqual(expect.objectContaining({ id: "album-artists", memory: expect.any(Object) }));
    expect(state().crashes).toHaveLength(1);
  });

  it("names what is removed and installs without it", async () => {
    const backend = await arrive("update");
    const install = vi.spyOn(backend, "install");
    installer.toggle("album-artists");
    installer.review();
    expect(reviewSummary(state())).toMatchObject({ adding: ["Quick Scroll"], removing: ["Album Artists"] });
    installer.install();
    installer.agree();
    await settle();
    expect(state().phase).toBe("done");
    expect(install.mock.calls[0][0].extensions).toEqual(["quick-scroll"]);
  });

  it("says on review whether the iPod's software is written or stays as it is", async () => {
    await arrive("update");
    installer.review();
    await settle();
    // An older RainbOS: the new core is written.
    expect(state().coreCurrent).toBe(false);
    installer.install();
    installer.agree();
    await settle();
    installer.startAgain();
    await settle();
    installer.toggle("album-artists");
    installer.review();
    await settle();
    expect(state().coreCurrent).toBe(true);
    installer.back();
    expect(state().coreCurrent).toBeNull();
  });
});

describe("what an update removes", () => {
  const musicMenu = () => screenFor(state(), null).rows.map((r) => r.label);

  it("marks an unticked installed extension as removed and drops it from the preview, and ticking it undoes both", async () => {
    await arrive("update");
    // Album Artists is newer in this release than on the player.
    expect(changeOf(state(), "album-artists")).toBe("update");
    expect(changeOf(state(), "quick-scroll")).toBe("add");
    expect(changeOf(state(), "crossfeed")).toBeNull();
    expect(musicMenu()).toContain("Album Artists");

    installer.toggle("album-artists");
    expect(changeOf(state(), "album-artists")).toBe("remove");
    expect(musicMenu()).not.toContain("Album Artists");
    // Pointing at it says so, and the preview still leaves it out.
    const pointed = screenFor(state(), "album-artists");
    expect(pointed.caption).toBe("Album Artists will be removed from your iPod. Its settings are kept.");
    expect(pointed.rows.map((r) => r.label)).not.toContain("Album Artists");

    installer.toggle("album-artists");
    expect(changeOf(state(), "album-artists")).toBe("update");
    expect(musicMenu()).toContain("Album Artists");
  });

  it("marks nothing on a first install", async () => {
    await arrive("fresh-found");
    installer.useFoundStock();
    await settle();
    expect(changeOf(state(), "album-artists")).toBeNull();
    installer.toggle("album-artists");
    expect(changeOf(state(), "album-artists")).toBeNull();
  });

  it("lists on review what is added, removed and kept, and whether the iPod's software changes", async () => {
    await arrive("update");
    installer.toggle("album-artists");
    installer.review();
    expect(reviewSummary(state())).toMatchObject({ software: "checking" });
    await settle();
    expect(reviewSummary(state())).toEqual({
      adding: ["Quick Scroll"],
      updating: [],
      removing: ["Album Artists"],
      keeping: [],
      software: "update",
      artAgain: false,
    });
  });

  it("names the main button for what will happen, and won't install when nothing changes", async () => {
    const backend = await arrive("update");
    installer.review();
    await settle();
    expect(installButton(state())).toEqual({ label: "Update Michael's iPod", enabled: true });
    installer.install();
    installer.agree();
    await settle();
    installer.startAgain();
    await settle();

    // Now on 0.4 with Album Artists and Quick Scroll: nothing to do.
    installer.review();
    await settle();
    expect(reviewSummary(state())).toMatchObject({ software: "same", adding: [], removing: [], keeping: ["Album Artists", "Quick Scroll"] });
    expect(installButton(state())).toEqual({ label: "No changes", enabled: false });
    expect(screenFor(state(), null).caption).toBe("Nothing changes: your iPod already has RainbOS 0.4 with these features.");
    const install = vi.spyOn(backend, "install");
    installer.install();
    installer.agree();
    expect(state().phase).toBe("confirm");
    expect(install).not.toHaveBeenCalled();

    installer.back();
    installer.toggle("album-artists");
    installer.review();
    await settle();
    expect(installButton(state())).toEqual({ label: "Remove Album Artists", enabled: true });
    installer.back();
    installer.toggle("crossfeed");
    installer.review();
    await settle();
    expect(installButton(state())).toEqual({ label: "Update Michael's iPod", enabled: true });
  });

  it("makes the album art again when it is kept and nothing else changes", async () => {
    const mock = createMockBackend("update");
    const onPlayer = await mock.readInstalled("mock-michael");
    await arrive("update", { ...mock, coreIsCurrent: async () => true, readInstalled: async () => ({
        ...onPlayer,
        extensions: ["album-artists", "album-art"],
        versions: { "album-artists": "1.1", "album-art": "1.0" },
        offered: [],
      }),
    });
    installer.review();
    await settle();
    expect(reviewSummary(state())).toMatchObject({ artAgain: true, adding: [], removing: [] });
    expect(installButton(state())).toEqual({ label: "Make album art again", enabled: true });
  });

  it("keeps Install on a first install", async () => {
    await arrive("fresh-found");
    installer.useFoundStock();
    await settle();
    installer.review();
    expect(reviewSummary(state()).software).toBe("install");
    expect(installButton(state())).toEqual({ label: "Install on Michael's iPod", enabled: true });
  });
});

describe("what an update updates", () => {
  /** The update scenario with the release's core already on the player and Quick Scroll left off, so the only
   * change is what the versions say. */
  async function onlyVersions(versions?: Record<string, string | null>) {
    const mock = createMockBackend("update");
    const backend: Backend = {
      ...mock,
      coreIsCurrent: async () => true,
      readInstalled: async (id) => {
        const now = await mock.readInstalled(id);
        return { ...now, versions: versions ?? now.versions };
      },
    };
    await arrive("update", backend);
    installer.toggle("quick-scroll");
    return backend;
  }

  it("compares versions as numbers, with no version older than any", () => {
    expect(compareVersions("1.1", "1.0")).toBeGreaterThan(0);
    expect(compareVersions("1.10", "1.9")).toBeGreaterThan(0);
    expect(compareVersions("2.0", "1.12")).toBeGreaterThan(0);
    expect(compareVersions("1.0", "1.0")).toBe(0);
    expect(compareVersions("0.0", null)).toBeGreaterThan(0);
    expect(compareVersions(null, "1.0")).toBeLessThan(0);
    expect(compareVersions(undefined, null)).toBe(0);
  });

  it("tags an extension newer in the release as Update, lists it as updated and enables Update with no other change", async () => {
    const backend = await onlyVersions();
    expect(changeOf(state(), "album-artists")).toBe("update");
    expect(screenFor(state(), "album-artists").caption).toBe("A newer Album Artists is in this release.");

    installer.review();
    await settle();
    expect(reviewSummary(state())).toEqual({
      adding: [],
      updating: ["Album Artists"],
      removing: [],
      keeping: [],
      software: "same",
      artAgain: false,
    });
    expect(installButton(state())).toEqual({ label: "Update Michael's iPod", enabled: true });
    expect(screenFor(state(), null).caption).toBe("Your iPod's software stays as it is; only its features change. Updates Album Artists.");

    const install = vi.spyOn(backend, "install");
    installer.install();
    installer.agree();
    await vi.advanceTimersByTimeAsync(1);
    expect(install.mock.calls[0][0]).toMatchObject({ extensions: ["album-artists"], update: ["album-artists"] });
    expect(state().progress?.steps).toContain("Adding features to your iPod and updating Album Artists");
    await settle();
    expect(screenFor(state(), null).caption).toContain("Album Artists, updated: Music › Album Artists.");

    // The player now has the release's Album Artists, so there is nothing left to do.
    installer.startAgain();
    await settle();
    expect(changeOf(state(), "album-artists")).toBe("installed");
    installer.review();
    await settle();
    expect(installButton(state())).toEqual({ label: "No changes", enabled: false });
  });

  it("offers an update for a file on the player built before versions", async () => {
    await onlyVersions({ "album-artists": null });
    expect(changeOf(state(), "album-artists")).toBe("update");
  });

  it("leaves an extension alone when the player has the release's version, and unticking an update still removes it", async () => {
    await onlyVersions({ "album-artists": "1.1" });
    expect(changeOf(state(), "album-artists")).toBe("installed");
    installer.review();
    await settle();
    expect(installButton(state())).toEqual({ label: "No changes", enabled: false });

    await onlyVersions();
    installer.toggle("album-artists");
    expect(changeOf(state(), "album-artists")).toBe("remove");
  });

  it("keeps a newer extension on the player unless the person chooses to replace it", async () => {
    const backend = await onlyVersions({ "album-artists": "1.4" });
    expect(changeOf(state(), "album-artists")).toBe("newer");
    expect(screenFor(state(), "album-artists").caption).toBe("Your iPod has a newer Album Artists than this release. It stays as it is.");
    installer.review();
    await settle();
    expect(reviewSummary(state())).toMatchObject({ updating: [], keeping: ["Album Artists"] });
    expect(installButton(state()).label).toBe("No changes");

    installer.back();
    installer.toggleReplace("album-artists");
    expect(changeOf(state(), "album-artists")).toBe("replace");
    installer.review();
    await settle();
    expect(reviewSummary(state())).toMatchObject({ updating: ["Album Artists"], keeping: [] });
    const install = vi.spyOn(backend, "install");
    installer.install();
    installer.agree();
    await settle();
    expect(install.mock.calls[0][0].update).toEqual(["album-artists"]);

    // Choosing it again takes the choice back.
    await onlyVersions({ "album-artists": "1.4" });
    installer.toggleReplace("album-artists");
    installer.toggleReplace("album-artists");
    expect(changeOf(state(), "album-artists")).toBe("newer");
  });
});

describe("the warning before the iPod's software is written", () => {
  async function toReview(scenario: Scenario, backend = createMockBackend(scenario)) {
    await arrive(scenario, backend);
    if (state().phase === "firmware") installer.useFoundStock();
    await settle();
    installer.review();
    await settle();
    return { backend, install: vi.spyOn(backend, "install") };
  }

  it("asks before a first install, names the backup folder, and writes only once the person agrees", async () => {
    const { install } = await toReview("fresh-found");
    installer.agree();
    expect(state().warning).toBe(false);
    installer.install();
    expect(state()).toMatchObject({ phase: "confirm", warning: true });
    await settle();
    expect(state().backupFolder).toBe("~/Library/Application Support/RainbOS iPod Installer/backups/mock-michael");
    expect(install).not.toHaveBeenCalled();
    installer.agree();
    expect(state()).toMatchObject({ phase: "installing", warning: false });
    await settle();
    expect(install).toHaveBeenCalledTimes(1);
    expect(state().phase).toBe("done");
  });

  it("writes nothing when the person declines, and asks again at the next install", async () => {
    const { install } = await toReview("fresh-found");
    installer.install();
    installer.back();
    expect(state()).toMatchObject({ phase: "confirm", warning: false });
    await settle();
    expect(install).not.toHaveBeenCalled();
    installer.install();
    expect(state().warning).toBe(true);
    expect(install).not.toHaveBeenCalled();
  });

  it("asks before an update that rewrites the software, and not before one that changes only features", async () => {
    const { install } = await toReview("update");
    expect(state().coreCurrent).toBe(false);
    installer.install();
    expect(state().warning).toBe(true);
    installer.agree();
    await settle();
    expect(install).toHaveBeenCalledTimes(1);
    installer.startAgain();
    await settle();
    installer.toggle("album-artists");
    installer.review();
    await settle();
    expect(state().coreCurrent).toBe(true);
    installer.install();
    expect(state()).toMatchObject({ phase: "installing", warning: false });
  });

  it("asks while it isn't yet known whether the software changes", async () => {
    const { backend } = await toReview("update");
    vi.spyOn(backend, "coreIsCurrent").mockReturnValue(new Promise(() => {}));
    installer.back();
    installer.review();
    expect(state().coreCurrent).toBeNull();
    installer.install();
    expect(state().warning).toBe(true);
  });

  it("still asks when the backup folder can't be named", async () => {
    const backend = createMockBackend("fresh-found");
    vi.spyOn(backend, "backupFolder").mockRejectedValue(new Error("no home"));
    await toReview("fresh-found", backend);
    installer.install();
    await settle();
    expect(state()).toMatchObject({ phase: "confirm", warning: true, backupFolder: null });
  });
});

describe("after an interrupted install", () => {
  it("offers the saved copy for a half-written iPod rather than refusing it", async () => {
    const backend = createMockBackend("interrupted");
    const find = vi.spyOn(backend, "findUnfinished");
    await arrive("interrupted", backend);
    expect(state().phase).toBe("interrupted");
    expect(state().unfinished?.startedAt).toBe("2026-12-05T21:14:00Z");
    expect(find).toHaveBeenCalledWith(state().player?.id);
  });

  it("puts it back only after the person confirms, then goes on afresh", async () => {
    const backend = await arrive("interrupted");
    const restore = vi.spyOn(backend, "restoreBackup");
    installer.restore();
    expect(restore).not.toHaveBeenCalled();
    installer.askRestore();
    expect(state().confirmingRestore).toBe(true);
    installer.back();
    expect(state().confirmingRestore).toBe(false);
    installer.askRestore();
    installer.restore();
    expect(state().restoring).toBe(true);
    await settle();
    expect(restore).toHaveBeenCalledWith({ playerId: state().player?.id, backup: null, removeRainbos: false }, expect.any(Function));
    expect(state().phase).toBe("done");
    expect(state().restored).toBe(true);
    installer.startAgain();
    await settle();
    expect(state().phase).toBe("firmware");
  });

  it("offers the saved copy again when putting it back stops", async () => {
    const backend = await arrive("interrupted");
    vi.spyOn(backend, "restoreBackup").mockResolvedValueOnce({ ok: false, message: "Writing the saved copy back stopped." });
    installer.askRestore();
    installer.restore();
    await settle();
    expect(state().phase).toBe("failed");
    expect(state().problem).toBe("Writing the saved copy back stopped.");
    installer.startAgain();
    await settle();
    expect(state().phase).toBe("interrupted");
    expect(state().confirmingRestore).toBe(false);
  });
});

describe("putting back a saved copy", () => {
  it("offers a recognised iPod's saved copies, with the newest of Apple's software chosen", async () => {
    const backend = createMockBackend("update");
    const find = vi.spyOn(backend, "findBackups");
    await arrive("update", backend);
    expect(find).toHaveBeenCalledWith(state().player?.id);
    expect(state().backups.map((b) => b.holds)).toEqual(["rainbos", "apple"]);
    expect(canRestore(state())).toBe(true);
    installer.chooseRestore();
    expect(state()).toMatchObject({ phase: "restore", restoreChoice: state().backups[1].id, removeRainbos: false });
    expect(screenFor(state(), null).caption).toMatch(/saved on 30 November 2026 at \d\d:\d\d.*Apple's software.*music stays/i);
  });

  it("offers the copy a first install took from Done", async () => {
    await arrive("fresh-found");
    installer.useFoundStock();
    await settle();
    installer.review();
    installer.install();
    installer.agree();
    await settle();
    expect(state().phase).toBe("done");
    expect(state().backups.map((b) => b.holds)).toEqual(["apple"]);
    expect(canRestore(state())).toBe(true);
    installer.chooseRestore();
    installer.back();
    expect(state().phase).toBe("done");
  });

  it("offers nothing when there is no saved copy", async () => {
    await arrive("fresh-found");
    expect(state().backups).toEqual([]);
    expect(canRestore(state())).toBe(false);
    installer.chooseRestore();
    expect(state().phase).toBe("firmware");
  });

  it("goes back to where the person was", async () => {
    await arrive("update");
    installer.toggle("album-artists");
    const chosen = state().chosen;
    installer.chooseRestore();
    installer.back();
    expect(state()).toMatchObject({ phase: "features", chosen });
  });

  it("writes back the chosen copy, removing the RainbOS folder only when asked, then reads the iPod as the copy has it", async () => {
    const backend = await arrive("update");
    const restore = vi.spyOn(backend, "restoreBackup");
    installer.chooseRestore();
    installer.pickBackup(state().backups[0].id);
    installer.pickBackup(state().backups[1].id);
    installer.toggleRemoveRainbos();
    expect(restore).not.toHaveBeenCalled();
    installer.restore();
    expect(state().restoring).toBe(true);
    await settle();
    expect(restore).toHaveBeenCalledWith(
      { playerId: "mock-michael", backup: state().backups[1].id, removeRainbos: true },
      expect.any(Function),
    );
    expect(state().progress?.steps.at(-1)).toMatch(/Removing the RainbOS folder/);
    expect(state()).toMatchObject({ phase: "done", restored: true });
    installer.startAgain();
    await settle();
    expect(state().phase).toBe("features");
    expect(state().player?.rainbos).toBeNull();
    expect(state().installed).toEqual([]);
  });

  it("counts a restore whose RainbOS folder stayed as done, with a note", async () => {
    const backend = await arrive("update");
    const note = "The RainbOS folder couldn't be removed. You can delete it in Finder.";
    vi.spyOn(backend, "restoreBackup").mockResolvedValue({ ok: true, note });
    installer.chooseRestore();
    installer.toggleRemoveRainbos();
    installer.restore();
    await settle();
    expect(state()).toMatchObject({ phase: "done", restored: true, note });
    installer.startAgain();
    await settle();
    expect(state().note).toBeNull();
  });

  it("offers it for an iPod that won't start, and won't pick a copy that can't be written back", async () => {
    await arrive("broken");
    expect(state().phase).toBe("refused");
    expect(canRestore(state())).toBe(true);
    const [changed, apple] = state().backups;
    expect(changed.problem).toMatch(/changed/);
    installer.chooseRestore();
    expect(state().restoreChoice).toBe(apple.id);
    installer.pickBackup(changed.id);
    expect(state().restoreChoice).toBe(apple.id);
    installer.restore();
    await settle();
    expect(state()).toMatchObject({ phase: "done", restored: true });
    installer.startAgain();
    await settle();
    expect(state().phase).toBe("firmware");
  });

  it("says why when the copy is refused, and offers the copies again", async () => {
    const backend = await arrive("broken");
    const [changed] = state().backups;
    const refused = await backend.restoreBackup({ playerId: "mock-michael", backup: changed.id, removeRainbos: false }, () => {});
    expect(refused).toEqual({ ok: false, message: expect.stringMatching(/no longer hashes.*Nothing was written to your iPod\.$/) });
    vi.spyOn(backend, "restoreBackup").mockResolvedValueOnce(refused);
    installer.chooseRestore();
    installer.restore();
    await settle();
    expect(state()).toMatchObject({ phase: "failed", problem: (refused as { message: string }).message });
    installer.startAgain();
    await settle();
    expect(state().phase).toBe("refused");
    expect(canRestore(state())).toBe(true);
  });

  it("isn't offered while an install or a restore is under way", async () => {
    await arrive("update");
    installer.chooseRestore();
    installer.restore();
    expect(canRestore(state())).toBe(false);
    await settle();
  });
});

describe("refusals", () => {
  it("refuses an iPod we don't support", async () => {
    await arrive("unknown");
    expect(state().phase).toBe("refused");
    expect(state().refusal).toEqual({ kind: "unsupported-model" });
    expect(state().player?.model).toBe("iPod photo");
  });

  it.each([
    ["earlier-build", { kind: "earlier-build" }],
    ["unexpected-layout", { kind: "unexpected-layout", detail: expect.any(String) }],
    ["unreadable", { kind: "unreadable", detail: expect.any(String) }],
  ] as const)("refuses an iPod in the %s scenario and writes nothing", async (scenario, refusal) => {
    const backend = createMockBackend(scenario);
    const install = vi.spyOn(backend, "install");
    const restore = vi.spyOn(backend, "restoreBackup");
    await arrive(scenario, backend);
    expect(state().phase).toBe("refused");
    expect(state().refusal).toEqual(refusal);
    installer.install();
    installer.agree();
    installer.restore();
    await settle();
    expect(install).not.toHaveBeenCalled();
    expect(restore).not.toHaveBeenCalled();
  });

  it("waits for another iPod after Try another iPod", async () => {
    await arrive("unknown");
    installer.tryAnother();
    await settle();
    expect(state().phase).toBe("waiting");
  });
});

describe("with Rockbox's loader on the iPod", () => {
  it("asks before going on, and stays put until the person agrees", async () => {
    await arrive("rockbox");
    expect(state().phase).toBe("rockbox");
    expect(state().refusal).toBeNull();
    installer.next();
    expect(state().phase).toBe("rockbox");
  });

  it("goes on once the person agrees, and tells the install to replace the loader", async () => {
    const backend = await arrive("rockbox");
    const install = vi.spyOn(backend, "install");
    installer.replaceRockbox();
    await settle();
    expect(state().phase).toBe("firmware");
    installer.chooseStockFile();
    await settle();
    installer.next();
    installer.review();
    installer.install();
    installer.agree();
    await settle();
    expect(install.mock.calls[0][0].removeRockbox).toBe(true);
  });

  it("waits for another iPod when the person declines", async () => {
    await arrive("rockbox");
    installer.tryAnother();
    await settle();
    expect(state().phase).toBe("waiting");
  });
});

describe("choosing features", () => {
  it("won't choose one that isn't ready", async () => {
    await arrive("update");
    const soon = state().release!.extensions.find((e) => !e.ready)!;
    installer.toggle(soon.id);
    expect(state().chosen).not.toContain(soon.id);
  });

  it("won't choose one that conflicts with a chosen one, and says why", async () => {
    const mock = createMockBackend("update");
    const release = await mock.readRelease();
    release.extensions.push({ id: "artists-plus", name: "Artists Plus", description: "", where: "Music", ready: true, conflicts: ["album-artists"] });
    await arrive("update", { ...mock, readRelease: async () => release });
    expect(installer.blockedReason("artists-plus")).toBe("Can't be used with Album Artists.");
    installer.toggle("artists-plus");
    expect(state().chosen).not.toContain("artists-plus");
    installer.toggle("album-artists");
    installer.toggle("artists-plus");
    expect(state().chosen).toContain("artists-plus");
    expect(installer.blockedReason("album-artists")).toBe("Can't be used with Artists Plus.");
  });
});

describe("a player that comes and goes", () => {
  function controllable(): Backend & { emit: (r: PlayerReport | null) => void } {
    let listener: (r: PlayerReport | null) => void = () => {};
    const base = createMockBackend("fresh-found");
    return {
      ...base,
      watchPlayer(onChange) {
        listener = onChange;
        onChange(null);
        return () => {};
      },
      emit: (r) => listener(r),
    };
  }

  const report: PlayerReport = {
    player: { id: "p1", name: "Kim's iPod", model: "iPod 4th generation (mono)", capacity: "40 GB", software: "3.1.1", rainbos: null, rockbox: false },
    refusal: null,
  };

  it("shows the iPod while its software is read, then moves on by itself", async () => {
    const backend = controllable();
    start(backend);
    backend.emit({ ...report, reading: true });
    await settle();
    expect(state().phase).toBe("reading");
    expect(state().player?.name).toBe("Kim's iPod");
    backend.emit(report);
    await settle();
    expect(state().phase).toBe("firmware");
  });

  it("returns to Connect when the iPod is unplugged while it is read", async () => {
    const backend = controllable();
    start(backend);
    backend.emit({ ...report, reading: true });
    backend.emit(null);
    await settle();
    expect(state().phase).toBe("waiting");
  });

  it("returns to Connect when the iPod is unplugged", async () => {
    const backend = controllable();
    start(backend);
    backend.emit(report);
    await settle();
    expect(state().phase).toBe("firmware");
    backend.emit(null);
    expect(state().phase).toBe("waiting");
    expect(state().player).toBeNull();
  });

  it("keeps the person's place when the same iPod is reported again", async () => {
    const backend = controllable();
    start(backend);
    backend.emit(report);
    await settle();
    installer.useFoundStock();
    await settle();
    installer.toggle("album-artists");
    backend.emit({ ...report });
    await settle();
    expect(state().phase).toBe("features");
    expect(state().chosen).not.toContain("album-artists");
  });

  it("says what happened when the install fails", async () => {
    const backend = controllable();
    backend.install = async () => ({ ok: false, message: "The copy didn't read back as written. Nothing was changed." });
    start(backend);
    backend.emit(report);
    await settle();
    installer.useFoundStock();
    await settle();
    installer.review();
    installer.install();
    installer.agree();
    await settle();
    expect(state().phase).toBe("failed");
    expect(state().problem).toBe("The copy didn't read back as written. Nothing was changed.");
  });
});

describe("getting RainbOS from GitHub", () => {
  const OFFLINE = "This Mac couldn't reach GitHub to get RainbOS. Check that it's online, then try again.";

  it("says it is getting RainbOS while the release downloads, then moves on", async () => {
    const backend = createMockBackend("fresh-found");
    let deliver: () => void = () => {};
    const release = backend.readRelease();
    backend.readRelease = () => new Promise((resolve) => (deliver = () => resolve(release)));
    await arrive("fresh-found", backend);
    expect(state().phase).toBe("fetching");
    expect(screenFor(state(), null).caption).toMatch(/Getting the newest RainbOS/);
    deliver();
    await settle();
    expect(state().phase).toBe("firmware");
  });

  it("says why it couldn't, writes nothing, and tries again", async () => {
    const backend = createMockBackend("fresh-found");
    const install = vi.spyOn(backend, "install");
    const read = backend.readRelease;
    let fails = 1;
    backend.readRelease = vi.fn(async () => (fails-- > 0 ? Promise.reject(new Error(OFFLINE)) : read()));
    await arrive("fresh-found", backend);
    expect(state().phase).toBe("unavailable");
    expect(state().problem).toBe(OFFLINE);
    expect(screenFor(state(), null).caption).toBe(`${OFFLINE} Nothing was written to your iPod.`);
    installer.review();
    installer.install();
    expect(install).not.toHaveBeenCalled();
    installer.startAgain();
    await settle();
    expect(backend.readRelease).toHaveBeenCalledTimes(2);
    expect(state().phase).toBe("firmware");
    expect(state().problem).toBeNull();
  });

  it("stands for no network in the mock, then works on the second try", async () => {
    await arrive("offline");
    expect(state().phase).toBe("unavailable");
    expect(state().problem).toMatch(/couldn't reach GitHub/);
    installer.startAgain();
    await settle();
    expect(state().phase).toBe("firmware");
  });
});

describe("the music library's sizes", () => {
  it("checks the library when the iPod is recognised and offers to repair the sizes that differ", async () => {
    const backend = await arrive("music-drift");
    expect(state().phase).toBe("features");
    expect(state().music).toMatchObject({ tracks: 5530, wrongSizes: 5487 });
    const notice = musicNotice(state())!;
    expect(notice.repair).toBe(true);
    expect(notice.lines[0]).toMatch(/5487 of 5530 songs/);

    const repair = vi.spyOn(backend, "repairMusic");
    const check = vi.spyOn(backend, "checkMusic");
    installer.repairMusic();
    expect(state().repairingMusic).toBe(true);
    expect(musicNotice(state())).toMatchObject({ busy: true, repair: false });
    await settle();
    expect(repair).toHaveBeenCalledWith(state().player?.id);
    expect(check).toHaveBeenCalledTimes(1);
    expect(state()).toMatchObject({ repairingMusic: false, musicFixed: 5487, music: { wrongSizes: 0 } });
    expect(musicNotice(state())!.lines[0]).toMatch(/Repaired 5487 songs/);
    expect(musicNotice(state())!.repair).toBe(false);
  });

  it("reports missing and unlisted files without offering to change them, and suggests turning off Finder's sync", async () => {
    await arrive("music-drift");
    const lines = musicNotice(state())!.lines.join(" ");
    expect(lines).toMatch(/2 songs .* no music file/);
    expect(lines).toMatch(/3 music files .* aren't in the library/);
    expect(lines).toMatch(/Finder/);
    installer.repairMusic();
    await settle();
    expect(state().music).toMatchObject({ missing: 2, unlisted: 3 });
  });

  it("shows no notice and repairs nothing when the sizes match", async () => {
    const backend = createMockBackend("update");
    const repair = vi.spyOn(backend, "repairMusic");
    await arrive("update", backend);
    expect(state().music).toMatchObject({ wrongSizes: 0, missing: 0, unlisted: 0 });
    expect(musicNotice(state())).toBeNull();
    installer.repairMusic();
    await settle();
    expect(repair).not.toHaveBeenCalled();
  });

  it("hides the notice once closed, and while installing", async () => {
    await arrive("music-drift");
    installer.review();
    await settle();
    installer.install();
    installer.agree();
    expect(state().phase).toBe("installing");
    expect(musicNotice(state())).toBeNull();
    await settle();
    expect(musicNotice(state())).not.toBeNull();
    installer.dismissMusic();
    expect(musicNotice(state())).toBeNull();
  });

  it("goes on without a notice when the library can't be checked", async () => {
    const backend = createMockBackend("music-drift");
    backend.checkMusic = async () => {
      throw new Error("no iTunesDB");
    };
    await arrive("music-drift", backend);
    expect(state().phase).toBe("features");
    expect(musicNotice(state())).toBeNull();
  });

  it("goes on to the install and offers Put back when the features on the iPod can't be read", async () => {
    const why =
      "Your iPod's music volume couldn't be opened: the last change to it didn't finish, and installing, updating or putting back a saved copy finishes it.";
    const backend = createMockBackend("update");
    backend.readInstalled = async () => {
      throw new Error(why);
    };
    backend.checkMusic = async () => {
      throw new Error(why);
    };
    await arrive("update", backend);
    expect(state().phase).toBe("features");
    expect(state()).toMatchObject({ volumeProblem: why, installed: [], problem: null });
    expect(canRestore(state())).toBe(true);
    installer.review();
    expect(installButton(state()).enabled).toBe(true);
    expect(musicNotice(state())?.lines[0]).toMatch(/didn't finish.*choose them again/);
    installer.dismissMusic();
    expect(musicNotice(state())).toBeNull();
  });

  it("drops what reading the features found once an install or Put back has written the iPod", async () => {
    const unreadable = async () => {
      const backend = createMockBackend("update");
      backend.readInstalled = async () => {
        throw new Error("Your iPod's music volume couldn't be opened: the last change to it didn't finish.");
      };
      backend.checkMusic = async () => {
        throw new Error("no iTunesDB");
      };
      await arrive("update", backend);
      expect(musicNotice(state())).not.toBeNull();
    };

    await unreadable();
    installer.review();
    installer.install();
    if (state().warning) installer.agree();
    await settle();
    expect(state().phase).toBe("done");
    expect(state().volumeProblem).toBeNull();
    expect(musicNotice(state())).toBeNull();
    stop();

    await unreadable();
    installer.chooseRestore();
    installer.restore();
    await settle();
    expect(state()).toMatchObject({ phase: "done", restored: true, volumeProblem: null });
    expect(musicNotice(state())).toBeNull();
  });

  it("says why when the repair stops, and offers it again", async () => {
    const backend = createMockBackend("music-drift");
    backend.repairMusic = async () => ({ ok: false, message: "the volume is read-only" });
    await arrive("music-drift", backend);
    installer.repairMusic();
    await settle();
    const notice = musicNotice(state())!;
    expect(notice.lines.join(" ")).toMatch(/the volume is read-only/);
    expect(notice.repair).toBe(true);
    expect(state().music?.wrongSizes).toBe(5487);
  });

  it("won't install while the library is being repaired", async () => {
    const backend = await arrive("music-drift");
    const install = vi.spyOn(backend, "install");
    installer.review();
    await settle();
    installer.repairMusic();
    installer.install();
    installer.agree();
    expect(install).not.toHaveBeenCalled();
    expect(state().phase).toBe("confirm");
    await settle();
  });
});
