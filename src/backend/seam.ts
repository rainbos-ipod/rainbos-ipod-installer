// The one seam between the screens and the back end. Screens call these commands and nothing else. A release
// build implements every command in Rust (tauri.ts); development builds put the mock (src/dev/mock.ts) behind
// any command the Rust side doesn't implement yet, so each later ticket swaps one command at a time.

/** The model the installer supports, from the model entry compiled into the app. */
export type SupportedModel = {
  name: string;
  build: string;
  /** Apple's restore images that hold the stock binary, for people who don't have one. */
  downloads: { label: string; url: string }[];
};

export type Player = {
  /** The device id the installer generates on first contact; backups and the intent record are keyed by it. */
  id: string;
  name: string;
  model: string;
  capacity: string;
  /** Apple's software version, as the player reports it. */
  software: string;
  /** The RainbOS version on the player, or null when it runs Apple's software as Apple made it. */
  rainbos: string | null;
  /** Rockbox's loader is on the player. Installing removes it, so the person is asked first. */
  rockbox: boolean;
};

/** Why the installer won't write to a player. Each has its own words on screen. */
export type Refusal =
  | { kind: "unsupported-model" }
  | { kind: "earlier-build" }
  | { kind: "unexpected-layout"; detail: string }
  /** Read access was declined, or the disk failed a read, as it does while Finder or iTunes offers to restore it. */
  | { kind: "unreadable"; detail: string };

/**
 * What the back end reports when a player arrives: the player, and a refusal when it can't be installed on. A
 * supported player is first reported with `reading` while its software is read, which is when the system asks for
 * permission, and then again with what was found.
 */
export type PlayerReport = { player: Player; refusal: Refusal | null; reading?: boolean };

/** An unfinished install or restore that the intent record remembers for this player. */
export type Unfinished = {
  /** When the write began, in ISO 8601. */
  startedAt: string;
};

/** A saved copy of a player's software on this computer, from an install that wrote its firmware. */
export type Backup = {
  /** Its file name in the player's backups folder, which names it to `restoreBackup`. */
  id: string;
  /** When it was taken, in ISO 8601. */
  takenAt: string;
  /**
   * What it holds: Apple's software as Apple made it, Apple's with Rockbox's loader, or RainbOS. Null when it can't
   * be written back.
   */
  holds: "apple" | "rockbox" | "rainbos" | null;
  /** Why it can't be written back, as when it has changed since it was saved; null when it can. */
  problem: string | null;
};

export type RestoreRequest = {
  playerId: string;
  /** The saved copy to write back, by id, or null for the one this player's unfinished install started from. */
  backup: string | null;
  /** Also delete the RainbOS folder from the music volume, its features and their settings. The music stays. */
  removeRainbos: boolean;
};

export type StockFile = {
  path: string;
  name: string;
  /** True when this is the file the person chose on an earlier run, rather than one found in Downloads. */
  remembered: boolean;
};

export type StockCheck = { ok: true; file: StockFile } | { ok: false; reason: string };

export type MenuItem = { menu: string; after: string; label: string };

export type Extension = {
  id: string;
  name: string;
  description: string;
  /** Where on the iPod the person finds it, such as "Music › Album Artists". */
  where: string;
  /** False for an extension listed as coming soon, which can't be chosen. */
  ready: boolean;
  /** The menu item it adds, so the preview can draw it. */
  menuItem?: MenuItem;
  /** Extensions that can't be chosen alongside this one, declared or found by overlapping writes. */
  conflicts?: string[];
  /** Its version, "major.minor", as its container carries it; absent for one built before versions. Never shown. */
  version?: string;
};

/** A RainbOS release: the core, always included, and the extensions a person can choose. */
export type Release = {
  version: string;
  core: { name: string; description: string };
  extensions: Extension[];
};

/**
 * Progress through an install or a restore: `done` of `steps.length` steps finished. A step that counts what it
 * does, as making album art counts the albums it has read, adds `count` while it is under way.
 */
export type Progress = { steps: string[]; done: number; count?: { done: number; total: number; unit: string } };

/** What making the album art came to: albums with a picture in their music files and those without, or why not. */
export type Art = { kind: "made"; withArt: number; withoutArt: number } | { kind: "failed"; problem: string };

/** How an install or restore ended; an install with Album Art says what the art came to. */
/** `note`: something the person should know about a write that otherwise worked. */
export type Outcome = { ok: true; art?: Art; note?: string } | { ok: false; message: string };

/** What the player wrote about one extension file at its last start. */
export type ExtensionNote = {
  /** The extension, or null when the file's name, a FAT short name such as ALBUM-~1.RBX, doesn't say which. */
  id: string | null;
  file: string;
  /** Why the loader left it out, as it wrote it, such as "api: built for API 1.6, the core has 1.5". */
  refused: string | null;
  /** The loader's block, its code, data and hooks, and the most heap it held, in bytes. */
  memory: { block: number; heapMost: number } | null;
};

/** A crash report the player saved: its file name and first line. */
export type CrashReport = { name: string; summary: string };

/** What RainbOS left on a player's music volume. */
export type OnPlayer = {
  /** The extensions in RainbOS/ext. */
  extensions: string[];
  /** Each one's version as its file carries it, or null for a file built before versions, older than any. */
  versions: Record<string, string | null>;
  /** Every extension a release offered at earlier installs; empty when none was recorded. */
  offered: string[];
  notes: ExtensionNote[];
  /** The newest crash reports, newest first. */
  crashes: CrashReport[];
};

/**
 * The music library on the player against its music files. 3.1.1 plays a song only as far as the size the library
 * records, so a song whose file grew after the library was written stops early or is skipped.
 */
export type MusicCheck = {
  /** The songs the library lists. */
  tracks: number;
  /** Songs whose recorded size isn't their file's; the repair sets these. */
  wrongSizes: number;
  /** Songs whose file isn't on the player. Reported, never changed. */
  missing: number;
  /** Music files on the player no song points to. Reported, never changed. */
  unlisted: number;
  /** Apple's sync (Finder) wrote the library after RainbOS was installed. */
  appleSync: boolean;
};

/** How a repair of the library's sizes ended: how many it set, or why it stopped. */
export type MusicRepair = { ok: true; fixed: number } | { ok: false; message: string };

export type InstallRequest = {
  playerId: string;
  stockPath: string;
  /** Every extension the player should have afterwards; installed ones missing here are removed. */
  extensions: string[];
  /**
   * Installed extensions to copy again from the release: newer there, or newer on the player when the person chose
   * the release's. Ones the player lacks are copied anyway; any other installed one is left as it is.
   */
  update: string[];
  /** The person agreed to replace Rockbox's loader on this player. */
  removeRockbox: boolean;
};

/** A newer version of this app, from the update manifest its newest release publishes. */
export type AppUpdate = {
  version: string;
  /** What's new, as the manifest says it, in plain text that may hold links. */
  notes: string;
  /** The updater installs it here. False for the .deb, which the package manager owns. */
  installs: boolean;
  /** The release page that holds this computer's new files, for a build that doesn't install them itself. */
  page: string;
};

/** How far an update's download has got, in bytes; `total` is null when the server didn't say. */
export type Download = { done: number; total: number | null };

export type Unsubscribe = () => void;

export interface Backend {
  /** The model entry's name, build and Apple's links. */
  supportedModel(): Promise<SupportedModel>;
  /** Reports the player now and every time one arrives or leaves; null while none is attached. Ticket 0059. */
  watchPlayer(onChange: (report: PlayerReport | null) => void): Unsubscribe;
  /** Apple's file, remembered from an earlier run or found in Downloads, or null. Ticket 0060. */
  findStock(): Promise<StockFile | null>;
  /** Shows the open dialog; the chosen path, or null when the person cancels. Ticket 0060. */
  chooseStockFile(): Promise<string | null>;
  /** Judges a chosen or dropped file and remembers it when it is right. Ticket 0060. */
  checkStock(path: string): Promise<StockCheck>;
  /** Opens a link in the person's browser. Ticket 0060. */
  openLink(url: string): Promise<void>;
  /** Reports the path of each file dropped on the window. Ticket 0060. */
  watchDrops(onDrop: (path: string) => void): Unsubscribe;
  /**
   * The release to install from: the newest on GitHub with the catalog's extensions its core supports, every file
   * downloaded and checked, or a local folder in development. Rejects with words for the person when there is no
   * network, a file isn't the one listed, the manifest or catalog can't be read, or the release needs a newer app.
   * Tickets 0061 and 0146.
   */
  readRelease(): Promise<Release>;
  /** The extensions already on the player, those offered before, and what it wrote at its last start. Ticket 0064. */
  readInstalled(playerId: string): Promise<OnPlayer>;
  /**
   * True when the player already holds the firmware the release builds from Apple's file, so installing changes
   * only its features and never opens the firmware area. Ticket 0064.
   */
  coreIsCurrent(playerId: string, stockPath: string): Promise<boolean>;
  /**
   * Backs up, builds, writes and copies the extensions, asking for write access first. Ticket 0062. Before it
   * resolves ok, `watchPlayer` reports the player again with RainbOS at the release's version.
   */
  install(request: InstallRequest, onProgress: (p: Progress) => void): Promise<Outcome>;
  /** Compares the player's music library with its music files. Only reads. Ticket 0139. */
  checkMusic(playerId: string): Promise<MusicCheck>;
  /**
   * Sets each song's size in the player's music library to its file's, after backing up the library to the player's
   * backups folder. Writes nothing when every size matches. Ticket 0139.
   */
  repairMusic(playerId: string): Promise<MusicRepair>;
  /**
   * The folder on this computer that holds this player's backups, with the home folder written as ~ except on
   * Windows, for the warning before a write. Ticket 0147.
   */
  backupFolder(playerId: string): Promise<string>;
  /** The intent record's unfinished install for this player, or null; another player's is never offered. Ticket 0063. */
  findUnfinished(playerId: string): Promise<Unfinished | null>;
  /** The saved copies of this player's software on this computer, newest first. Ticket 0152. */
  findBackups(playerId: string): Promise<Backup[]>;
  /**
   * Writes a saved copy back over the player, asking for write access first: the one the request names, or the one
   * its unfinished install started from. Refuses a copy that isn't this player's or no longer hashes to what was
   * recorded when it was taken, before anything is written. Then deletes the temporary files an interrupted copy
   * left on the music volume, or the whole RainbOS folder when the request asks. Tickets 0063 and 0152. Before it
   * resolves ok, `watchPlayer` reports the player again as the copy has it.
   */
  restoreBackup(request: RestoreRequest, onProgress: (p: Progress) => void): Promise<Outcome>;
  /**
   * Asks GitHub for a newer version of this app: the update, or null when this one is the newest. Rejects when
   * GitHub can't be reached or the manifest can't be read. Ticket 0171.
   */
  checkUpdate(): Promise<AppUpdate | null>;
  /**
   * Downloads the update `checkUpdate` found, checks its signature, installs it and restarts the app, so it resolves
   * only in development. Rejects, with nothing installed, when the download or its signature fails. Ticket 0171.
   */
  installUpdate(onProgress: (d: Download) => void): Promise<void>;
}

export type Command = keyof Backend;

/** Uses `real` for the commands listed and `fallback` for the rest. */
export function compose(real: Backend, fallback: Backend, commands: readonly Command[]): Backend {
  const out = { ...fallback };
  for (const c of commands) (out as Record<Command, unknown>)[c] = real[c];
  return out;
}
