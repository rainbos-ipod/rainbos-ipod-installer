// Updates to the app itself: a quiet check at startup, and the notice that offers a newer version and installs it
// on the person's OK. Never while an install, a restore or a music repair runs. Like the installer's flow it talks
// to the back end only through the seam, and knows nothing of React.
import type { AppUpdate, Backend, Download } from "../backend/seam";
import type { State } from "./installer";

export type UpdateState = {
  /** The newer version, or null while none is known. */
  offer: AppUpdate | null;
  /** The person chose Later. */
  later: boolean;
  /** The update is downloading or installing; the app restarts when it's done. */
  updating: boolean;
  download: Download | null;
  /** Why the last update stopped. */
  problem: string | null;
};

export type Updater = ReturnType<typeof createUpdater>;

const RELEASES = "https://github.com/rainbos-ipod/rainbos-ipod-installer/releases";

/** True while the installer writes to the iPod or its music library. */
export function busy(s: State): boolean {
  return s.phase === "installing" || s.restoring || s.repairingMusic;
}

export function createUpdater(backend: Pick<Backend, "checkUpdate" | "installUpdate">) {
  let state: UpdateState = { offer: null, later: false, updating: false, download: null, problem: null };
  const listeners = new Set<() => void>();
  const set = (patch: Partial<UpdateState>) => {
    state = { ...state, ...patch };
    listeners.forEach((l) => l());
  };

  return {
    getState: () => state,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },

    /** Checks once for a newer version. A check that fails is only logged: the app carries on as it is. */
    start() {
      let stopped = false;
      backend
        .checkUpdate()
        .then((offer) => !stopped && offer && set({ offer }))
        .catch((e) => console.warn("The check for a newer version of the app failed:", e));
      return () => {
        stopped = true;
      };
    },

    later() {
      if (!state.updating) set({ later: true });
    },

    /** Downloads, checks and installs the update, then restarts the app. Not while `installer` is busy. */
    update(installer: State) {
      if (!state.offer?.installs || state.updating || busy(installer)) return;
      set({ updating: true, download: null, problem: null });
      backend
        // The updater reports every chunk, thousands of them; the notice only changes with the whole percent.
        .installUpdate((download) => {
          if (!state.download || percentOf(download) !== percentOf(state.download)) set({ download });
        })
        // The real one restarts the app instead; the mock gets here.
        .then(() => set({ updating: false, offer: null }))
        .catch((e) => set({ updating: false, problem: e instanceof Error ? e.message : String(e) }));
    },
  };
}

export type UpdateNotice = AppUpdate & {
  updating: boolean;
  /** How much of the download has arrived, 0 to 100, or null when the size isn't known yet. */
  percent: number | null;
  problem: string | null;
};

/** What the update notice shows, or null when there is none: no newer version, Later, or the installer is busy. */
export function updateNotice(u: UpdateState, installer: State): UpdateNotice | null {
  if (!u.offer) return null;
  if (!u.updating && (u.later || busy(installer))) return null;
  return { ...u.offer, updating: u.updating, percent: percentOf(u.download), problem: u.problem };
}

function percentOf(d: Download | null): number | null {
  return d?.total ? Math.min(100, Math.floor((d.done / d.total) * 100)) : null;
}

/**
 * The release that holds the Linux and Windows files, from the update manifest's Linux entry, for a build that
 * sends the person there; the releases page when the manifest doesn't say.
 */
export function releasePage(manifest: unknown): string {
  const url = (manifest as { platforms?: Record<string, { url?: unknown }> })?.platforms?.["linux-x86_64"]?.url;
  const tag = typeof url === "string" ? url.match(/^https:\/\/github\.com\/rainbos-ipod\/rainbos-ipod-installer\/releases\/download\/([^/]+)\//)?.[1] : undefined;
  return tag ? `${RELEASES}/tag/${tag}` : RELEASES;
}
