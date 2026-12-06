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
  /** Read access was declined, or the disk failed a read, as it does while Finder offers to restore it. */
  | { kind: "unreadable"; detail: string };

/**
 * What the back end reports when a player arrives: the player, and a refusal when it can't be installed on. A
 * supported player is first reported with `reading` while its software is read, which is when macOS asks for
 * permission, and then again with what was found.
 */
export type PlayerReport = { player: Player; refusal: Refusal | null; reading?: boolean };

/** An unfinished install or restore that the intent record remembers for this player. */
export type Unfinished = {
  /** When the write began, in ISO 8601. */
  startedAt: string;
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
};

/** A RainbOS release: the core, always included, and the extensions a person can choose. */
export type Release = {
  version: string;
  core: { name: string; description: string };
  extensions: Extension[];
};

/** Progress through an install or a restore: `done` of `steps.length` steps finished. */
export type Progress = { steps: string[]; done: number };

export type Outcome = { ok: true } | { ok: false; message: string };

export type InstallRequest = {
  playerId: string;
  stockPath: string;
  /** Every extension the player should have afterwards; installed ones missing here are removed. */
  extensions: string[];
  /** The person agreed to replace Rockbox's loader on this player. */
  removeRockbox: boolean;
};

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
  /** The release to install from. Ticket 0061. */
  readRelease(): Promise<Release>;
  /** The extensions already on the player. Ticket 0064. */
  readInstalled(playerId: string): Promise<string[]>;
  /**
   * Backs up, builds, writes and copies the extensions, asking for write access first. Ticket 0062. Before it
   * resolves ok, `watchPlayer` reports the player again with RainbOS at the release's version.
   */
  install(request: InstallRequest, onProgress: (p: Progress) => void): Promise<Outcome>;
  /** The intent record's unfinished install for this player, or null; another player's is never offered. Ticket 0063. */
  findUnfinished(playerId: string): Promise<Unfinished | null>;
  /**
   * Writes back the backup this player's unfinished install started from, asking for write access first, and
   * deletes the temporary files an interrupted copy left on the music volume. Ticket 0063. Before it resolves ok,
   * `watchPlayer` reports the player again as the backup has it.
   */
  restoreBackup(playerId: string, onProgress: (p: Progress) => void): Promise<Outcome>;
}

export type Command = keyof Backend;

/** Uses `real` for the commands listed and `fallback` for the rest. */
export function compose(real: Backend, fallback: Backend, commands: readonly Command[]): Backend {
  const out = { ...fallback };
  for (const c of commands) (out as Record<Command, unknown>)[c] = real[c];
  return out;
}
