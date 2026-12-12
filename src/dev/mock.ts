// Development only. A pretend player, computer and release (as if downloaded from GitHub) behind the seam, in memory.
// Nothing here touches a disk.
// Each scenario decides what the pretend player and Downloads hold; the mock then behaves as the real commands
// will, including remembering an accepted file and what an install put on the player.
import type { Backend, Backup, MusicCheck, OnPlayer, PlayerReport, Progress, Refusal, Release, StockFile } from "../backend/seam";
import { HERE } from "../ui/system";
import type { Scenario } from "./scenarios";

const STOCK_NAME = "iPod_4.3.1.1.ipsw";
const APP_RELEASES = "https://github.com/rainbos-ipod/rainbos-ipod-installer/releases";
const DOWNLOADS = "/Users/you/Downloads";

const MODEL = {
  name: "iPod 4th generation (mono)",
  build: "RetailOS 3.1.1",
  downloads: [
    {
      label: "iPod 4th generation (mono)",
      url: "https://secure-appldnld.apple.com/iPod/SBML/osx/bundles/061-2691.20060912.ipDcw/iPod_4.3.1.1.ipsw",
    },
  ],
};

const RELEASE: Release = {
  version: "0.4",
  core: { name: "RainbOS", description: "Safe start, EQ fixes, long audiobook fixes, memory fixes, and what every feature below needs." },
  extensions: [
    {
      id: "album-artists",
      name: "Album Artists",
      description: "Browse by album artist, so compilations and guest spots stop cluttering Artists.",
      where: "Music › Album Artists",
      ready: true,
      menuItem: { menu: "Music", after: "Artists", label: "Album Artists" },
      // Fixed since the update scenario's player got 1.0.
      version: "1.1",
    },
    { id: "gapless", name: "Gapless playback", description: "Live albums and mixes play without a pause between tracks.", where: "Settings › Gapless", ready: false },
    { id: "hold-menu", name: "Hold Menu for Home", description: "Hold Menu on any screen to jump back to the main menu.", where: "Everywhere", ready: false },
    // Pretend, so the list is long enough to scroll.
    {
      id: "quick-scroll",
      name: "Quick Scroll",
      description: "Spin fast through a long list and a big letter shows where you are.",
      where: "Every long list",
      ready: true,
      version: "1.0",
    },
    {
      id: "battery-percent",
      name: "Battery percentage",
      description: "Shows the charge as a number at the top of the screen.",
      where: "Top of the screen",
      ready: true,
      version: "1.0",
    },
    { id: "album-shuffle", name: "Album shuffle", description: "Shuffle whole albums, each played in order.", where: "Settings › Shuffle", ready: false },
    {
      id: "crossfeed",
      name: "Crossfeed",
      description: "Softens hard-panned stereo on headphones.",
      where: "Settings › Crossfeed",
      ready: true,
      menuItem: { menu: "Settings", after: "Sound Check", label: "Crossfeed" },
      version: "1.0",
    },
    {
      id: "album-art",
      name: "Album Art",
      description: "Shows each album's cover beside the song on Now Playing.",
      where: "Now Playing",
      ready: true,
      menuItem: { menu: "Settings", after: "Contrast", label: "Update Album Art" },
      version: "1.0",
    },
    { id: "podcast-chapters", name: "Podcast chapters", description: "Chapter titles and episode notes for podcasts.", where: "Podcasts", ready: false },
  ],
};

const INSTALL_STEPS = [
  "Saving a copy of your iPod's software",
  "Checking the copy",
  "Preparing RainbOS",
  "Writing RainbOS to your iPod",
  "Checking what was written",
];

const UPDATE_STEPS = ["Your iPod's software already has this RainbOS, so it stays as it is"];

/** The step that copies extensions, naming those it updates, as the real one does. */
function addingStep(update: string[]): string {
  const names = update.map((id) => RELEASE.extensions.find((e) => e.id === id)?.name ?? id);
  const adding = "Adding features to your iPod";
  if (!names.length) return adding;
  const last = names.pop();
  return `${adding} and updating ${names.length ? `${names.join(", ")} and ${last}` : last}`;
}

const ART_STEP = "Making album art";
/** The pretend library: as many albums as the development player, more of them with art. */
const ALBUMS = { total: 781, withArt: 412 };

const RESTORE_STEPS = ["Checking the saved copy", "Writing it back to your iPod and checking it", "Tidying up your iPod's music volume"];
const REMOVING = "Removing the RainbOS folder from your iPod's music volume";

/** A saved copy as the store names it, taken at `takenAt`. */
const saved = (takenAt: string, holds: Backup["holds"], problem: string | null = null): Backup => ({
  id: takenAt.replace(/:|\.\d+/g, "").replace(/Z$/, "Z.bin"),
  takenAt,
  holds,
  problem,
});
const CHANGED = "It has changed since it was saved, or its record is missing, so it can't be trusted or written back.";

/** The saved copies each scenario's computer holds: those an earlier install took, newest first. */
const BACKUPS: Partial<Record<Scenario, Backup[]>> = {
  update: [saved("2026-12-04T20:15:00Z", "rainbos"), saved("2026-11-30T19:02:00Z", "apple")],
  "music-drift": [saved("2026-12-01T18:40:00Z", "apple")],
  interrupted: [saved("2026-12-05T21:14:00Z", "apple")],
  // The newest copy's file changed after it was saved, so only the one before it can go back.
  broken: [saved("2026-12-06T10:05:00Z", null, CHANGED), saved("2026-12-02T09:30:00Z", "apple")],
};

const REFUSALS: Partial<Record<Scenario, Refusal>> = {
  "earlier-build": { kind: "earlier-build" },
  "unexpected-layout": { kind: "unexpected-layout", detail: "no FAT32 music volume in its partition table" },
  unreadable: { kind: "unreadable", detail: `${HERE.system} didn't give read access` },
};

export type MockOptions = {
  /** How long after the app opens the pretend player arrives, as a real one would. */
  arriveMs?: number;
  /** How long each install or restore step takes. */
  stepMs?: number;
  /** How long reading a supported player takes, password prompt included. */
  readMs?: number;
};

export function createMockBackend(scenario: Scenario, { arriveMs = 2200, stepMs = 1100, readMs = 1500 }: MockOptions = {}): Backend {
  let report: PlayerReport =
    scenario === "unknown"
      ? {
          player: { id: "mock-kim", name: "Kim's iPod", model: "iPod photo", capacity: "60 GB", software: "1.2.1", rainbos: null, rockbox: false },
          refusal: { kind: "unsupported-model" },
        }
      : {
          player: {
            id: "mock-michael",
            name: "Michael's iPod",
            model: MODEL.name,
            capacity: "20 GB",
            software: scenario === "earlier-build" ? "3.1" : "3.1.1",
            rainbos: scenario === "update" ? "0.3" : scenario === "music-drift" ? RELEASE.version : null,
            rockbox: scenario === "rockbox",
          },
          refusal: REFUSALS[scenario] ?? null,
        };
  // An update's player had 0.3 with Album Artists 1.0, and its person left off two features 0.3 offered.
  let onPlayer: OnPlayer =
    scenario === "update"
      ? {
          extensions: ["album-artists"],
          versions: { "album-artists": "1.0" },
          offered: ["album-artists", "battery-percent", "crossfeed", "album-art"],
          notes: [{ id: "album-artists", file: "ALBUM-~1.RBX", refused: null, memory: { block: 5740, heapMost: 13448 } }],
          crashes: [{ name: "0001.txt", summary: "RainbOS 0.3 stopped in Album Artists: data abort at 0x11f30000" }],
        }
      : scenario === "music-drift"
        ? {
            extensions: ["album-artists", "album-art"],
            versions: { "album-artists": "1.1", "album-art": "1.0" },
            offered: RELEASE.extensions.map((e) => e.id),
            notes: [],
            crashes: [],
          }
        : { extensions: [], versions: {}, offered: [], notes: [], crashes: [] };
  // The development player on 2026-12-07: lyrics written into the files, then Finder wrote the library with the
  // sizes from before.
  let music: MusicCheck =
    scenario === "music-drift"
      ? { tracks: 5530, wrongSizes: 5487, missing: 2, unlisted: 3, appleSync: true }
      : { tracks: 5530, wrongSizes: 0, missing: 0, unlisted: 0, appleSync: false };
  let unfinished = scenario === "interrupted";
  // A firmware area left half written doesn't read as Apple's software, so the player is reported as it would be.
  if (unfinished || scenario === "broken")
    report.refusal = { kind: "unexpected-layout", detail: "its firmware area's directory doesn't parse" };
  let backups = structuredClone(BACKUPS[scenario] ?? []);
  let remembered: StockFile | null =
    scenario === "update" || scenario === "music-drift" ? { path: `/Users/you/Documents/${STOCK_NAME}`, name: STOCK_NAME, remembered: true } : null;
  let wrongOffered = false;
  // The offline scenario's first download finds no network, as the real one says it.
  let offline = scenario === "offline";
  const listeners = new Set<(r: PlayerReport | null) => void>();
  let attached = false;
  // A supported player is reported while it is read, as the real one is.
  let reading = report.refusal?.kind !== "unsupported-model";

  const now = () => (attached ? (reading ? { ...report, refusal: null, reading: true } : report) : null);
  const announce = () => listeners.forEach((l) => l(now()));
  const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
  async function walk(steps: string[], onProgress: (p: Progress) => void) {
    for (let done = 0; done <= steps.length; done++) {
      onProgress({ steps, done });
      if (done === steps.length) break;
      // The album art counts albums as it reads them, taking three steps' time over it.
      if (steps[done] === ART_STEP)
        for (let read = 0; read <= ALBUMS.total; read = read === ALBUMS.total ? read + 1 : Math.min(ALBUMS.total, read + 26)) {
          onProgress({ steps, done, count: { done: read, total: ALBUMS.total, unit: "albums" } });
          await wait(stepMs / 10);
        }
      else await wait(stepMs);
    }
  }

  setTimeout(() => {
    attached = true;
    announce();
    if (reading)
      setTimeout(() => {
        reading = false;
        announce();
      }, readMs);
  }, arriveMs);

  return {
    supportedModel: async () => MODEL,
    watchPlayer(onChange) {
      listeners.add(onChange);
      onChange(now());
      return () => listeners.delete(onChange);
    },
    async findStock() {
      if (remembered) return remembered;
      return scenario === "fresh-found" ? { path: `${DOWNLOADS}/${STOCK_NAME}`, name: STOCK_NAME, remembered: false } : null;
    },
    async chooseStockFile() {
      if (scenario === "wrong-file" && !wrongOffered) {
        wrongOffered = true;
        return `${DOWNLOADS}/iTunes6.dmg`;
      }
      return `${DOWNLOADS}/${STOCK_NAME}`;
    },
    async checkStock(path) {
      const name = path.split("/").pop() ?? path;
      if (name !== STOCK_NAME)
        return { ok: false, reason: `${name} isn't iPod software. Look for ${STOCK_NAME}, which Get it from Apple downloads.` };
      remembered = { path, name, remembered: true };
      return { ok: true, file: { path, name, remembered: false } };
    },
    async openLink(url) {
      if (typeof window !== "undefined") window.open(url, "_blank", "noreferrer");
    },
    // In a browser, a file dropped on the page stands for one dropped from Downloads; the page sees only its name.
    watchDrops(onDrop) {
      if (typeof window === "undefined") return () => {};
      const over = (e: DragEvent) => e.preventDefault();
      const drop = (e: DragEvent) => {
        e.preventDefault();
        const file = e.dataTransfer?.files[0];
        if (file) onDrop(`${DOWNLOADS}/${file.name}`);
      };
      window.addEventListener("dragover", over);
      window.addEventListener("drop", drop);
      return () => {
        window.removeEventListener("dragover", over);
        window.removeEventListener("drop", drop);
      };
    },
    async readRelease() {
      if (offline) {
        offline = false;
        throw new Error(`This ${HERE.computer} couldn't reach GitHub to get RainbOS. Check that it's online, then try again.`);
      }
      return structuredClone(RELEASE);
    },
    readInstalled: async () => structuredClone(onPlayer),
    checkMusic: async () => ({ ...music }),
    async checkUpdate() {
      if (scenario !== "app-update" && scenario !== "app-update-deb") return null;
      await wait(readMs);
      return {
        version: "9.9.0",
        notes: `See what's new in 9.9.0: ${APP_RELEASES}/tag/v9.9.0`,
        installs: scenario === "app-update",
        page: `${APP_RELEASES}/tag/v9.9.0-linux-windows-beta`,
      };
    },
    // Downloads nothing and, unlike the real one, can't restart the app.
    async installUpdate(onProgress) {
      const total = 24_000_000;
      for (let done = 0; done <= total; done += total / 12) {
        onProgress({ done, total });
        await wait(stepMs / 4);
      }
    },
    async repairMusic() {
      const fixed = music.wrongSizes;
      if (fixed) await wait(stepMs);
      music = { ...music, wrongSizes: 0 };
      return { ok: true, fixed };
    },
    coreIsCurrent: async () => report.player.rainbos === RELEASE.version,
    async install(request, onProgress) {
      const art = request.extensions.includes("album-art");
      const firmware = report.player.rainbos === RELEASE.version ? UPDATE_STEPS : INSTALL_STEPS;
      if (firmware === INSTALL_STEPS) {
        const { rainbos, rockbox } = report.player;
        backups = [saved(new Date().toISOString(), rockbox ? "rockbox" : rainbos ? "rainbos" : "apple"), ...backups];
      }
      const steps = [...firmware, addingStep(request.update)];
      await walk(art ? [...steps, ART_STEP] : steps, onProgress);
      const offered = [...new Set([...onPlayer.offered, ...RELEASE.extensions.map((e) => e.id)])];
      // Only added and updated extensions are copied; the rest keep the version they had.
      const version = (id: string) =>
        id in onPlayer.versions && !request.update.includes(id)
          ? onPlayer.versions[id]
          : (RELEASE.extensions.find((e) => e.id === id)?.version ?? null);
      const versions = Object.fromEntries(request.extensions.map((id) => [id, version(id)]));
      onPlayer = { extensions: [...request.extensions], versions, offered, notes: [], crashes: onPlayer.crashes };
      report = { ...report, player: { ...report.player, rainbos: RELEASE.version } };
      announce();
      return art ? { ok: true, art: { kind: "made", withArt: ALBUMS.withArt, withoutArt: ALBUMS.total - ALBUMS.withArt } } : { ok: true };
    },
    backupFolder: async (playerId) => `~/Library/Application Support/RainbOS iPod Installer/backups/${playerId}`,
    findUnfinished: async () => (unfinished ? { startedAt: "2026-12-05T21:14:00Z" } : null),
    findBackups: async () => structuredClone(backups),
    async restoreBackup({ backup: id, removeRainbos }, onProgress) {
      if (id === null) {
        await walk(RESTORE_STEPS, onProgress);
        unfinished = false;
        report = { ...report, refusal: null };
        announce();
        return { ok: true };
      }
      const backup = backups.find((b) => b.id === id);
      if (!backup?.holds)
        return {
          ok: false,
          message: backup
            ? `The saved copy of your iPod's software doesn't check out: the backup at ${id} no longer hashes to what was recorded when it was taken. Nothing was written to your iPod.`
            : `"${id}" isn't one of this iPod's saved copies. Nothing was written to your iPod.`,
        };
      await walk(removeRainbos ? [...RESTORE_STEPS.slice(0, 2), REMOVING] : RESTORE_STEPS, onProgress);
      if (removeRainbos) onPlayer = { extensions: [], versions: {}, offered: [], notes: [], crashes: [] };
      const rainbos = backup.holds === "rainbos" ? (removeRainbos ? "unknown" : "0.3") : null;
      report = { ...report, refusal: null, player: { ...report.player, rainbos, rockbox: backup.holds === "rockbox" } };
      announce();
      return { ok: true };
    },
  };
}
