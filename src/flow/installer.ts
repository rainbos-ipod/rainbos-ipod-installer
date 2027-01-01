// The installer's flow: which step the window is on and what it knows, moved along by the person's choices and
// by what the back end reports. It talks to the back end only through the seam, and knows nothing of React.
import type {
  Art,
  Backend,
  Backup,
  CrashReport,
  ExtensionNote,
  MusicCheck,
  OnPlayer,
  Outcome,
  Player,
  PlayerReport,
  Progress,
  Refusal,
  Release,
  RestoreRequest,
  StockFile,
  SupportedModel,
  Unfinished,
} from "../backend/seam";

export type Phase =
  | "waiting" // nothing plugged in
  | "reading" // a supported player is being read, while the system asks for permission
  | "fetching" // the newest RainbOS and its extensions are being downloaded and checked
  | "unavailable" // RainbOS couldn't be downloaded or wasn't right; nothing was written
  | "refused" // a player we can't install on
  | "rockbox" // Rockbox's loader is on the player; installing replaces it, so we ask first
  | "interrupted" // a backup from an unfinished install is waiting
  | "restore" // the person chooses a saved copy to put back
  | "firmware" // we need Apple's file
  | "features" // choose what to install
  | "confirm"
  | "installing"
  | "done"
  | "failed"; // an install or restore stopped; nothing more is written

export const STEPS: { label: string; phases: Phase[] }[] = [
  { label: "Connect", phases: ["waiting", "reading", "refused", "rockbox", "interrupted", "restore", "fetching", "unavailable"] },
  { label: "Apple's software", phases: ["firmware"] },
  { label: "Features", phases: ["features"] },
  { label: "Review", phases: ["confirm"] },
  { label: "Install", phases: ["installing", "failed"] },
  { label: "Done", phases: ["done"] },
];

export const stepOf = (phase: Phase) => Math.max(0, STEPS.findIndex((s) => s.phases.includes(phase)));

export type Stock =
  | { kind: "missing" }
  | { kind: "found"; file: StockFile } // in Downloads, not yet accepted
  | { kind: "wrong"; reason: string }
  | { kind: "ok"; file: StockFile };

export type State = {
  phase: Phase;
  /** Every model the installer has an entry for. */
  models: SupportedModel[];
  player: Player | null;
  refusal: Refusal | null;
  stock: Stock;
  release: Release | null;
  /** Extensions already on the player. */
  installed: string[];
  /** The version of each extension on the player, null for one built before versions. */
  versions: Record<string, string | null>;
  /** Installed extensions newer on the player than in the release, which the person chose to replace. */
  replace: string[];
  /** Extensions the player should have after the install. */
  chosen: string[];
  /** What the player wrote about its extensions at its last start. */
  notes: ExtensionNote[];
  crashes: CrashReport[];
  /**
   * On review of an update: the player already holds this release's firmware, so only its features change. Null
   * until the back end answers.
   */
  coreCurrent: boolean | null;
  /**
   * The person is shown what a write to the iPod's software changes, where its backup is kept and how to put it
   * back, and is asked to agree before anything is written.
   */
  warning: boolean;
  /** The folder on this computer that holds the player's backups, for the warning; null until the back end answers. */
  backupFolder: string | null;
  progress: Progress | null;
  /** What the album art came to, after an install with Album Art. */
  art: Art | null;
  /** The unfinished install the intent record remembers for this player. */
  unfinished: Unfinished | null;
  /** The person chose to put the saved copy back and is asked to confirm. */
  confirmingRestore: boolean;
  /** The saved copies of the player's software on this computer, newest first. */
  backups: Backup[];
  /** The saved copy the person chose to put back. */
  restoreChoice: string | null;
  /** The person chose to remove the RainbOS folder from the iPod when the copy goes back. */
  removeRainbos: boolean;
  /** Where the person chose Put back a saved copy, which Back returns to. */
  restoreFrom: Phase | null;
  restoring: boolean;
  /** True when the last thing done was putting a saved copy back. */
  restored: boolean;
  /** Something to know about the last write, which worked, such as a RainbOS folder a restore couldn't remove. */
  note: string | null;
  /** True when the player is currently connected (becomes false after an automatic eject on Done). */
  connected: boolean;
  /** True when the automatic eject after the last write failed and the volume is still mounted. */
  ejectFailed: boolean;
  /** True while retrying an eject from the Done screen. */
  ejecting: boolean;
  problem: string | null;
  /** What the music library check found, or null before it answers or when it couldn't. */
  music: MusicCheck | null;
  /** The music library's sizes are being repaired. */
  repairingMusic: boolean;
  /** How many sizes the last repair set, or null before one. */
  musicFixed: number | null;
  /** Why the last repair stopped. */
  musicProblem: string | null;
  /** The person closed the music library's notice. */
  musicDismissed: boolean;
};

/** The attached player's model entry, which the back end reports the player by, or null before it is known. */
export const modelOf = (s: State) => s.models.find((m) => m.name === s.player?.model) ?? null;

const initial: State = {
  phase: "waiting",
  models: [],
  player: null,
  refusal: null,
  stock: { kind: "missing" },
  release: null,
  installed: [],
  versions: {},
  replace: [],
  chosen: [],
  notes: [],
  crashes: [],
  coreCurrent: null,
  warning: false,
  backupFolder: null,
  progress: null,
  art: null,
  unfinished: null,
  confirmingRestore: false,
  backups: [],
  restoreChoice: null,
  removeRainbos: false,
  restoreFrom: null,
  restoring: false,
  restored: false,
  note: null,
  connected: false,
  ejectFailed: false,
  ejecting: false,
  problem: null,
  music: null,
  repairingMusic: false,
  musicFixed: null,
  musicProblem: null,
  musicDismissed: false,
};

export type Installer = ReturnType<typeof createInstaller>;

export function createInstaller(backend: Backend) {
  let state = initial;
  const listeners = new Set<() => void>();
  let current: PlayerReport | null = null;
  // Bumped whenever the player changes, so answers about an earlier player are dropped.
  let generation = 0;

  const set = (patch: Partial<State>) => {
    state = { ...state, ...patch };
    listeners.forEach((l) => l());
  };

  const message = (e: unknown) => (e instanceof Error ? e.message : String(e));
  const fail = (e: unknown) => set({ phase: "failed", problem: message(e), restoring: false });

  // Copies the back end can't list are not offered; looking for them never holds anything up.
  function findBackups(playerId: string, gen: number, keepExisting = false) {
    backend.findBackups(playerId).then((backups) => {
      if (gen !== generation) return;
      if (keepExisting && !backups.length) return;
      set({ backups });
    }, () => {});
  }

  async function arrived(report: PlayerReport, gen: number, replaceRockbox = false) {
    const { player, refusal } = report;
    const fresh = { ...initial, models: state.models, connected: true };
    if (report.reading) return set({ ...fresh, phase: "reading", player });
    // A half-written firmware area can read as a refusal, so an unfinished install is looked for first. Only a
    // model we don't support, or a player that couldn't be read, is refused without asking.
    if (refusal?.kind === "unsupported-model" || refusal?.kind === "unreadable")
      return set({ ...fresh, phase: "refused", player, refusal });
    const unfinished = await backend.findUnfinished(player.id);
    if (gen !== generation) return;
    if (unfinished) return set({ ...fresh, phase: "interrupted", player, unfinished });
    if (refusal) {
      set({ ...fresh, phase: "refused", player, refusal });
      return findBackups(player.id, gen);
    }
    if (player.rockbox && !replaceRockbox) {
      set({ ...fresh, phase: "rockbox", player });
      return findBackups(player.id, gen);
    }
    set({ ...fresh, phase: "fetching", player });
    findBackups(player.id, gen);
    // A check the back end can't make leaves no notice; it never holds up the install.
    backend.checkMusic(player.id).then((music) => gen === generation && set({ music }), () => {});
    const [stock, got, onPlayer] = await Promise.all([
      backend.findStock(),
      backend.readRelease().then(
        (release) => ({ release }),
        (e: unknown) => ({ problem: message(e) }),
      ),
      player.rainbos ? backend.readInstalled(player.id) : Promise.resolve(null),
    ]);
    if (gen !== generation) return;
    if ("problem" in got) return set({ phase: "unavailable", problem: got.problem });
    const { release } = got;
    const known = { release, installed: onPlayer?.extensions ?? [], versions: onPlayer?.versions ?? {}, chosen: choose(release, onPlayer), notes: onPlayer?.notes ?? [], crashes: onPlayer?.crashes ?? [] };
    // A file the person chose before is still there, so there is nothing to ask for.
    if (stock?.remembered) return set({ phase: "features", stock: { kind: "ok", file: stock }, ...known });
    set({ phase: "firmware", stock: stock ? { kind: "found", file: stock } : { kind: "missing" }, ...known });
  }

  // The player the person set aside with Try another iPod, ignored until it leaves.
  let dismissed: string | null = null;

  function onReport(report: PlayerReport | null) {
    const samePlayer = !!report && report.player.id === current?.player.id;
    current = report;
    // A write under way reports its own end, unplugged or not.
    if (state.phase === "installing" || state.restoring) return;
    // After a successful write, ejecting makes the player leave; keep the Done (or Restore) screen up until
    // Start again or another player arrives.
    if (!report && (state.phase === "done" || state.phase === "restore")) {
      if (state.connected) set({ connected: false });
      return;
    }
    // The same player again changes nothing on screen, unless it has just been read; Start again looks at it afresh.
    if (samePlayer && state.phase !== "waiting" && (state.phase !== "reading" || report.reading)) {
      if (!state.connected) set({ connected: true });
      return;
    }
    if (report && report.player.id === dismissed) return;
    dismissed = null;
    generation++;
    if (!report) return set({ ...initial, models: state.models });
    void arrived(report, generation).catch(fail);
  }

  async function accept(path: string) {
    const gen = generation;
    const check = await backend.checkStock(path);
    if (gen !== generation) return;
    set({ stock: check.ok ? { kind: "ok", file: check.file } : { kind: "wrong", reason: check.reason } });
    return check.ok;
  }

  const blockers = (id: string) => {
    const others = state.release?.extensions ?? [];
    const me = others.find((e) => e.id === id);
    return others.filter(
      (o) => o.id !== id && state.chosen.includes(o.id) && (me?.conflicts?.includes(o.id) || o.conflicts?.includes(id)),
    );
  };

  const canInstall = () => state.stock.kind === "ok" && installButton(state).enabled && !state.repairingMusic;

  function write() {
    const { player, stock, chosen } = state;
    if (!player || stock.kind !== "ok") return;
    set({ phase: "installing", warning: false, progress: null });
    const update = chosen.filter((id) => ["update", "replace"].includes(changeOf(state, id) ?? ""));
    const request = { playerId: player.id, stockPath: stock.file.path, extensions: chosen, update, removeRockbox: player.rockbox };
    const gen = generation;
    // An install that wrote the firmware saved a copy first, which can be put back from Done.
    // Keep any already-listed copies if the player has already left from the automatic eject.
    void run((p) => backend.install(request, p), { restored: false }).then(() => findBackups(player.id, gen, true));
  }

  async function run(work: (onProgress: (p: Progress) => void) => Promise<Outcome>, done: Partial<State>) {
    try {
      const outcome = await work((progress) => set({ progress }));
      if (outcome.ok)
        set({
          phase: "done",
          restoring: false,
          confirmingRestore: false,
          art: outcome.art ?? null,
          note: outcome.note ?? null,
          ejectFailed: !!outcome.ejectFailed,
          ejecting: false,
          connected: !!current,
          ...done,
        });
      else set({ phase: "failed", problem: outcome.message, restoring: false, confirmingRestore: false });
    } catch (e) {
      fail(e);
    }
  }

  return {
    getState: () => state,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },

    /** Starts listening for players and dropped files. Returns the function that stops it. */
    start() {
      backend.supportedModels().then((models) => set({ models }), () => {});
      const unwatchPlayer = backend.watchPlayer(onReport);
      // A file dropped on the window counts only while the window asks for Apple's software.
      const unwatchDrops = backend.watchDrops((path) => {
        if (state.phase === "firmware") void accept(path).catch(fail);
      });
      return () => {
        unwatchPlayer();
        unwatchDrops();
      };
    },

    useFoundStock() {
      if (state.stock.kind !== "found") return;
      void accept(state.stock.file.path)
        .then((ok) => ok && set({ phase: "features" }))
        .catch(fail);
    },
    chooseStockFile() {
      void backend
        .chooseStockFile()
        .then((path) => (path ? accept(path) : undefined))
        .catch(fail);
    },
    getFromApple() {
      const url = modelOf(state)?.downloads[0]?.url;
      if (url) void backend.openLink(url).catch(fail);
    },
    next() {
      if (state.phase === "firmware" && state.stock.kind === "ok") set({ phase: "features" });
    },
    back() {
      if (state.restoring) return;
      if (state.phase === "interrupted") set({ confirmingRestore: false });
      else if (state.phase === "restore") set({ phase: state.restoreFrom ?? "waiting", restoreFrom: null });
      else if (state.phase === "features") set({ phase: "firmware" });
      else if (state.phase === "confirm" && state.warning) set({ warning: false });
      else if (state.phase === "confirm") set({ phase: "features", coreCurrent: null });
    },
    toggle(id: string) {
      const ext = state.release?.extensions.find((e) => e.id === id);
      if (!ext?.ready) return;
      if (state.chosen.includes(id)) return set({ chosen: state.chosen.filter((c) => c !== id) });
      if (blockers(id).length) return;
      set({ chosen: [...state.chosen, id] });
    },
    /** For an extension newer on the player than in the release: replace it with the release's, or keep it. */
    toggleReplace(id: string) {
      const change = changeOf(state, id);
      if (change === "newer") set({ replace: [...state.replace, id] });
      else if (change === "replace") set({ replace: state.replace.filter((r) => r !== id) });
    },
    /** Why an extension can't be chosen now, or null when it can. */
    blockedReason(id: string) {
      if (state.chosen.includes(id)) return null;
      const names = blockers(id).map((b) => b.name);
      return names.length ? `Can't be used with ${names.join(" or ")}.` : null;
    },
    review() {
      const { phase, player, stock } = state;
      if (phase !== "features") return;
      set({ phase: "confirm", coreCurrent: null });
      if (!player?.rainbos || stock.kind !== "ok") return set({ coreCurrent: false });
      const gen = generation;
      const answer = (current: boolean) => gen === generation && state.phase === "confirm" && set({ coreCurrent: current });
      // Without an answer, the install decides for itself, so the review says the software may change.
      void backend.coreIsCurrent(player.id, stock.file.path).then(answer, () => answer(false));
    },
    /**
     * Installs, or first shows the warning when the install may write the iPod's software: on a first install, an
     * update to a different core, and while it isn't yet known which.
     */
    install() {
      const { player, phase } = state;
      if (phase !== "confirm" || !player || state.warning || !canInstall()) return;
      if (reviewSummary(state).software === "same") return write();
      set({ warning: true });
      const gen = generation;
      backend.backupFolder(player.id).then(
        (backupFolder) => gen === generation && set({ backupFolder }),
        () => {},
      );
    },
    /** From the warning: the person agrees, so the install goes ahead. */
    agree() {
      if (state.phase === "confirm" && state.warning && canInstall()) write();
    },
    /** Sets the music library's sizes to the files', then checks it again. Not while an install is under way. */
    repairMusic() {
      const { player, music, phase, repairingMusic } = state;
      if (!player || !music?.wrongSizes || repairingMusic || phase === "installing") return;
      const gen = generation;
      set({ repairingMusic: true, musicProblem: null });
      void (async () => {
        const repaired = await backend.repairMusic(player.id);
        if (gen !== generation) return;
        if (!repaired.ok) return set({ repairingMusic: false, musicProblem: repaired.message });
        const again = await backend.checkMusic(player.id).catch(() => null);
        if (gen !== generation) return;
        set({ repairingMusic: false, musicFixed: repaired.fixed, music: again ?? state.music });
      })().catch((e) => gen === generation && set({ repairingMusic: false, musicProblem: message(e) }));
    },
    dismissMusic() {
      if (!state.repairingMusic) set({ musicDismissed: true });
    },
    /** From the Unfinished screen: ask the person to confirm putting the saved copy back. */
    askRestore() {
      if (state.phase === "interrupted") set({ confirmingRestore: true });
    },
    /** Shows the saved copies to choose from, the newest from before RainbOS chosen. */
    chooseRestore() {
      if (!canRestore(state)) return;
      const usable = state.backups.filter((b) => !b.problem);
      const choice = usable.find((b) => b.holds !== "rainbos") ?? usable[0];
      set({ phase: "restore", restoreFrom: state.phase, restoreChoice: choice.id, removeRainbos: false });
    },
    /** Chooses which saved copy to put back; one that can't be written back can't be chosen. */
    pickBackup(id: string) {
      if (state.phase === "restore" && !state.restoring && state.backups.some((b) => b.id === id && !b.problem))
        set({ restoreChoice: id });
    },
    toggleRemoveRainbos() {
      if (state.phase === "restore" && !state.restoring) set({ removeRainbos: !state.removeRainbos });
    },
    /** Once confirmed: write the saved copy back, the unfinished install's or the one chosen. */
    restore() {
      const { player, phase } = state;
      if (!player || state.restoring || !state.connected) return;
      let request: RestoreRequest;
      if (phase === "interrupted" && state.confirmingRestore)
        request = { playerId: player.id, backup: null, removeRainbos: false };
      else if (phase === "restore" && state.restoreChoice)
        request = { playerId: player.id, backup: state.restoreChoice, removeRainbos: state.removeRainbos };
      else return;
      set({ restoring: true, progress: null });
      void run((p) => backend.restoreBackup(request, p), { restored: true });
    },
    /** From Done when the automatic eject failed: retry ejecting without writing anything. */
    retryEject() {
      const { player, phase, ejectFailed, ejecting } = state;
      if (phase !== "done" || !player || !ejectFailed || ejecting) return;
      const gen = generation;
      set({ ejecting: true });
      void backend
        .ejectPlayer(player.id)
        .then((outcome) => {
          if (gen !== generation || state.phase !== "done") return;
          if (outcome.ok && !outcome.ejectFailed) set({ ejectFailed: false, ejecting: false, note: null });
          else
            set({
              ejectFailed: true,
              ejecting: false,
              note: outcome.ok ? (outcome.note ?? state.note) : outcome.message,
            });
        })
        .catch((e) => {
          if (gen === generation && state.phase === "done") set({ ejecting: false, note: message(e) });
        });
    },
    /** From the Rockbox question: go on, replacing the loader when RainbOS is installed. */
    replaceRockbox() {
      if (state.phase !== "rockbox" || !current) return;
      generation++;
      void arrived(current, generation, true).catch(fail);
    },
    /** From a refusal or the Rockbox question: wait for a different player rather than judging this one again. */
    tryAnother() {
      dismissed = current?.player.id ?? null;
      generation++;
      set({ ...initial, models: state.models });
    },
    /** From done or a failure: look at the attached player afresh. */
    startAgain() {
      generation++;
      if (!current) return set({ ...initial, models: state.models });
      void arrived(current, generation).catch(fail);
    },
  };
}

/** The steps from which a recognised player's saved copies can be put back. */
const RESTORE_FROM: Phase[] = ["refused", "rockbox", "unavailable", "firmware", "features", "done"];

/** True when Put back a saved copy is offered: a saved copy can be written back, and nothing is under way. */
export function canRestore(state: State): boolean {
  return RESTORE_FROM.includes(state.phase) && state.backups.some((b) => !b.problem) && !state.repairingMusic;
}

/**
 * What a player should have after the install. A first install ticks every ready extension. An update ticks what is
 * installed and what is new in this release unless it conflicts with those, and leaves off an extension an earlier release offered that the person
 * removed. An installed extension the release no longer has can't be chosen, so the install removes it.
 */
function choose(release: Release, onPlayer: OnPlayer | null): string[] {
  const ready = release.extensions.filter((e) => e.ready).map((e) => e.id);
  if (!onPlayer) return ready;
  const kept = ready.filter((id) => onPlayer.extensions.includes(id));
  const chosen = [...kept];
  const clashes = (id: string) => {
    const conflicts = (x: string) => release.extensions.find((e) => e.id === x)?.conflicts ?? [];
    return chosen.some((c) => conflicts(id).includes(c) || conflicts(c).includes(id));
  };
  if (onPlayer.offered.length)
    for (const id of ready) if (!onPlayer.offered.includes(id) && !chosen.includes(id) && !clashes(id)) chosen.push(id);
  return chosen;
}

/** The extension whose data, the album art, is made again on every install that keeps it. */
const ALBUM_ART = "album-art";

/** The parts of a "major.minor" version, or null for none or one that isn't one. */
const parts = (v: string | null | undefined) => {
  const m = v ? /^(\d+)\.(\d+)$/.exec(v) : null;
  return m ? [Number(m[1]), Number(m[2])] : null;
};

/**
 * Compares two extension versions as numbers, major then minor: negative when `a` is older, positive when newer,
 * 0 when the same. No version, as in a file built before versions, is older than any.
 */
export function compareVersions(a: string | null | undefined, b: string | null | undefined): number {
  const [x, y] = [parts(a), parts(b)];
  if (!x || !y) return (x ? 1 : 0) - (y ? 1 : 0);
  return x[0] - y[0] || x[1] - y[1];
}

/**
 * Where an installed extension's newer version is: in the release, on the player (as after a developer copied a test
 * build), or neither. One the back end gave no version for at all is taken as the same.
 */
export function newerIn(state: State, id: string): "release" | "player" | null {
  if (!state.installed.includes(id) || !(id in state.versions)) return null;
  const released = state.release?.extensions.find((e) => e.id === id);
  if (!released) return null;
  const order = compareVersions(released.version, state.versions[id]);
  return order > 0 ? "release" : order < 0 ? "player" : null;
}

/**
 * How an update changes an extension. One on the player and ticked stays as it is ("installed"), is updated to the
 * release's newer version ("update"), or, when the player's is newer, is kept ("newer") or replaced with the
 * release's because the person chose that ("replace"). One on the player that the person unticked is removed
 * ("remove"), and one the player lacks that is ticked is added ("add"). Null for one that is neither on the player
 * nor ticked, and for every extension on a first install, where everything ticked is new.
 */
export type Change = "installed" | "update" | "newer" | "replace" | "remove" | "add" | null;

export function changeOf(state: State, id: string): Change {
  if (!state.player?.rainbos) return null;
  const on = state.installed.includes(id);
  const chosen = state.chosen.includes(id);
  if (!on) return chosen ? "add" : null;
  if (!chosen) return "remove";
  const newer = newerIn(state, id);
  if (newer === "release") return "update";
  if (newer === "player") return state.replace.includes(id) ? "replace" : "newer";
  return "installed";
}

/**
 * What the review step says will change, in feature names. `updating` is the installed features copied again from
 * the release, newer there or replacing a newer one on the player; `keeping` is the rest left as they are.
 * `software` is what happens to the iPod's software: RainbOS installed for the first time, updated to this release,
 * left as it is, or not yet known while the back end is asked. `artAgain` is true when Album Art stays and its art is made again from the music now on the player.
 */
export function reviewSummary(state: State) {
  const name = (id: string) => state.release?.extensions.find((e) => e.id === id)?.name ?? id;
  const software: "install" | "update" | "same" | "checking" = !state.player?.rainbos
    ? "install"
    : state.coreCurrent === null
      ? "checking"
      : state.coreCurrent
        ? "same"
        : "update";
  const copied = (id: string) => ["update", "replace"].includes(changeOf(state, id) ?? "");
  const kept = state.installed.filter((id) => state.chosen.includes(id));
  return {
    adding: state.chosen.filter((id) => !state.installed.includes(id)).map(name),
    updating: kept.filter(copied).map(name),
    removing: state.installed.filter((id) => !state.chosen.includes(id)).map(name),
    keeping: kept.filter((id) => !copied(id)).map(name),
    software,
    artAgain: state.installed.includes(ALBUM_ART) && state.chosen.includes(ALBUM_ART),
  };
}

/**
 * The main button on the review step. A first install says Install. An update says Update when anything is added
 * or updated or the software changes, names what it removes when removing is all it does, and is disabled with
 * "No changes" when nothing would.
 */
export function installButton(state: State): { label: string; enabled: boolean } {
  const player = state.player?.name ?? "your iPod";
  const { adding, updating, removing, software, artAgain } = reviewSummary(state);
  if (software === "install") return { label: `Install on ${player}`, enabled: true };
  if (adding.length || updating.length || software === "update") return { label: `Update ${player}`, enabled: true };
  if (removing.length) {
    const what = removing.length === 1 ? removing[0] : `${removing.length} features`;
    // While the back end is asked, the software may change too, so the button waits for the answer.
    return software === "checking" ? { label: "Checking your iPod…", enabled: false } : { label: `Remove ${what}`, enabled: true };
  }
  if (software === "checking") return { label: "Checking your iPod…", enabled: false };
  if (artAgain) return { label: "Make album art again", enabled: true };
  return { label: "No changes", enabled: false };
}
