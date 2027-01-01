// What the big iPod's own screen shows, and the caption under it, for each moment of the flow.
import type { Art, Backup, Extension } from "../backend/seam";
import { canRestore, changeOf, modelOf, reviewSummary, type Change, type State } from "../flow/installer";
import { HERE, type Words } from "./system";

/** A line on the iPod's screen; `plain` for a line that leads nowhere, which has no arrow. */
export type Row = { label: string; highlight?: boolean; isNew?: boolean; plain?: boolean };
/** `bar`, from 0 to 1, draws a progress bar on the iPod's screen under the rows. */
export type Screen = { title: string; rows: Row[]; caption: string; bar?: number };

/** What pointing at an extension says about what an update does to it, or null when it does nothing to say. */
export function changeHint(change: Change, name: string): string | null {
  switch (change) {
    case "update":
      return `A newer ${name} is in this release.`;
    case "newer":
      return `Your iPod has a newer ${name} than this release. It stays as it is.`;
    case "replace":
      return `Your iPod's newer ${name} is replaced with this release's.`;
    case "remove":
      return `${name} will be removed from your iPod. Its settings are kept.`;
    default:
      return null;
  }
}

const MAIN_MENU = ["Music", "Extras", "Settings", "Shuffle Songs"];
// Apple's menus in 3.1.1, as rainbos-4g's docs/research/menus-strings-settings.md and settings-items.md read them.
const MENUS: Record<string, string[]> = {
  Music: ["Playlists", "Artists", "Albums", "Songs", "Podcasts", "Genres", "Composers", "Audiobooks"],
  Settings: [
    "About",
    "Main Menu",
    "Shuffle",
    "Repeat",
    "Backlight Timer",
    "Audiobooks",
    "EQ",
    "Sound Check",
    "Contrast",
    "Clicker",
    "Date & Time",
    "Contacts",
    "Language",
    "Legal",
    "Reset All Settings",
  ],
};
/** How many menu rows the drawing's screen holds under the title. */
export const SCREEN_ROWS = 6;

/** Apple's menu with the menu items of the given extensions added, the peeked one highlighted. */
export function menu(name: string, extensions: Extension[], peek: string | null): Row[] {
  const rows: Row[] = (MENUS[name] ?? []).map((label) => ({ label }));
  const added = extensions.filter((e) => e.menuItem?.menu === name);
  for (const e of added) {
    const at = rows.findIndex((r) => r.label === e.menuItem!.after);
    rows.splice(at < 0 ? rows.length : at + 1, 0, { label: e.menuItem!.label, isNew: true });
  }
  const lit = added.find((e) => e.id === peek) ?? (peek ? undefined : added[0]);
  return rows.map((r) => (lit && r.label === lit.menuItem!.label ? { ...r, highlight: true } : r));
}

/** The rows that fit on the screen: the top of the menu, scrolled as the iPod scrolls to show the highlighted row. */
export function onScreen(rows: Row[], fit = SCREEN_ROWS): Row[] {
  const lit = rows.findIndex((r) => r.highlight);
  const top = Math.max(0, lit - fit + 1);
  return rows.slice(top, top + fit);
}

const list = (names: string[]) =>
  names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;

/** "5 December at 21:14" in this computer's time zone, with the year when asked, or null for a time that isn't one. */
function dateTime(iso: string | undefined, year = false): string | null {
  const at = iso ? new Date(iso) : null;
  if (!at || isNaN(at.getTime())) return null;
  const day = at.toLocaleDateString("en-GB", { day: "numeric", month: "long", ...(year ? { year: "numeric" } : {}) });
  return `${day} at ${at.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" })}`;
}

const on = (iso: string | undefined, year = false) => {
  const when = dateTime(iso, year);
  return when ? ` on ${when}` : "";
};

function unfinishedCaption(s: State): string {
  return `The install you began${on(s.unfinished?.startedAt)} stopped part way. We saved your iPod's software just before it, and can put it back as it was.`;
}

/** What a saved copy holds, in words. */
export function holdsLabel(b: Backup): string {
  switch (b.holds) {
    case "apple":
      return "Apple's software";
    case "rockbox":
      return "Apple's software with Rockbox's loader";
    case "rainbos":
      return "RainbOS";
    case null:
      return b.problem ?? "Can't be written back.";
  }
}

/** When a saved copy was taken, such as "30 November 2026 at 19:02". */
export const takenOn = (b: Backup) => dateTime(b.takenAt, true) ?? "At a time not recorded";

function restoreCaption(s: State, w: Words): string {
  if (!s.connected) return "Plug in your iPod to put a saved copy back.";
  const b = s.backups.find((x) => x.id === s.restoreChoice);
  const what = b ? `the copy of your iPod's software saved${on(b.takenAt, true)}, which holds ${holdsLabel(b)}` : "a saved copy of your iPod's software";
  const folder = s.removeRainbos ? " The RainbOS folder on it is removed too." : "";
  return `This puts back ${what}, writing it over what your iPod has now and checking it.${folder} Your music stays. ${w.asksPermission}; keep the iPod connected until it's done.`;
}

function refusalCaption(s: State, w: Words): string {
  const r = s.refusal!;
  switch (r.kind) {
    case "unsupported-model": {
      const supported = s.models.length ? ` RainbOS runs on ${list(s.models.map((m) => `the ${m.name}`))}.` : "";
      return `This ${s.player?.model ?? "iPod"} can't run RainbOS yet.${supported}`;
    }
    case "earlier-build":
      return `This iPod has older Apple software. Update it to ${modelOf(s)?.build ?? "the latest version"} in ${w.appleApp} first, then plug it in again.`;
    case "unexpected-layout":
      return `This iPod's software isn't laid out the way we expect (${r.detail}), so we won't change it.`;
    case "unreadable":
      return `We couldn't read this iPod (${r.detail}).${w.offersRestore ? ` If ${w.appleApp} offers to restore it, choose Cancel.` : ""} Then unplug it and plug it in again.`;
  }
}

function reviewCaption(s: State): string {
  const { adding, updating, removing, software, artAgain } = reviewSummary(s);
  const version = s.release ? `RainbOS ${s.release.version}` : "RainbOS";
  if (software === "install") return adding.length ? `Installs ${version} with ${list(adding)}.` : `Installs ${version}.`;
  if (software === "same" && !adding.length && !updating.length && !removing.length)
    return artAgain
      ? "Your iPod's software and features stay as they are. Its album art is made again from the music on it now."
      : `Nothing changes: your iPod already has ${version} with these features.`;
  const parts = [
    software === "checking"
      ? "Checking whether your iPod's software changes."
      : software === "same"
        ? "Your iPod's software stays as it is; only its features change."
        : `Updates to ${version}.`,
  ];
  if (adding.length) parts.push(`Adds ${list(adding)}.`);
  if (updating.length) parts.push(`Updates ${list(updating)}.`);
  if (removing.length) parts.push(`Removes ${list(removing)}, keeping ${removing.length === 1 ? "its" : "their"} settings.`);
  return parts.join(" ");
}

/**
 * The warning before the iPod's software is written: what changes, where the copy taken first is kept, how to put it
 * back from this app (tickets 0063 and 0152), and Apple's restore as the last resort.
 */
export function writeWarning(s: State, w: Words = HERE): string[] {
  const name = s.player?.name ?? "your iPod";
  const version = s.release ? `RainbOS ${s.release.version}` : "RainbOS";
  const where = s.backupFolder ? `in ${s.backupFolder}` : w.stateFolder;
  return [
    `${s.player?.rainbos ? `This rewrites the software on ${name} as` : `This replaces Apple's software on ${name} with`} ${version}. Your music stays.`,
    `First we save a copy of its software on this ${w.computer}, ${where}. We keep it there.`,
    "If the install stops part way, for example because the cable comes out, your iPod won't start until that copy is put back.",
    `To put it back at any time, plug the iPod into this ${w.computer}, open this app and choose Put back a saved copy. If the iPod won't start, first hold Menu + centre until the Apple logo, then centre + Play. After an install that stopped part way, the app offers Put it back as it was instead.`,
    w.lastResort,
  ];
}

function artCaption(art: Art | null): string[] {
  if (!art) return [];
  if (art.kind === "failed") return [`Album art wasn't made: ${art.problem}.`];
  const albums = art.withArt + art.withoutArt;
  const made = `${art.withArt} of ${albums} ${albums === 1 ? "album" : "albums"} got art.`;
  return art.withoutArt ? [made, `The other ${art.withoutArt} have no picture in their music files.`] : [made];
}

function doneCaption(s: State, chosen: Extension[]): string {
  const done = s.ejectFailed
    ? "Done. RainbOS is installed, but your iPod couldn't be ejected."
    : "Done. Your iPod is ejected and safe to unplug; it restarts with RainbOS.";
  const updated = (e: Extension) => ["update", "replace"].includes(changeOf(s, e.id) ?? "");
  // Where values read as places ("Settings › Gapless") or as scopes ("Everywhere"), so each follows its name.
  const lines = chosen.map((e) => `${e.name}${updated(e) ? ", updated" : ""}: ${e.where}.`);
  const body = [done, ...lines, ...artCaption(s.art)].join(" ");
  return s.note ? `${body}\n\n${s.note}` : body;
}

const stepLabel = (s: State) => {
  const p = s.progress;
  return p ? p.steps[Math.min(p.done, p.steps.length - 1)] : "Starting…";
};

/** The step under way, and on the iPod its count, while a step that counts is under way. */
function progressScreen(s: State): Screen {
  const count = s.progress?.count;
  if (!count) return { title: "Do not disconnect", rows: [], caption: stepLabel(s) };
  const counted = `${count.done} of ${count.total} ${count.unit}`;
  return {
    title: "Do not disconnect",
    rows: [stepLabel(s), counted].map((label) => ({ label, plain: true })),
    caption: `${stepLabel(s)}: ${counted}.`,
    bar: count.total ? count.done / count.total : 1,
  };
}

export function screenFor(s: State, peek: string | null, w: Words = HERE): Screen {
  const extensions = s.release?.extensions ?? [];
  const chosen = extensions.filter((e) => s.chosen.includes(e.id));
  switch (s.phase) {
    case "waiting":
      return { title: "", rows: [], caption: "Plug in your iPod. If nothing happens, hold Menu + centre until the Apple logo, then centre + Play." };
    case "reading":
      return {
        title: "About",
        rows: s.player ? [s.player.name, s.player.capacity, `Version ${s.player.software}`].map((label) => ({ label, plain: true })) : [],
        caption: `Reading your iPod's software. ${w.asksPermission}.${w.offersRestore ? ` If ${w.appleApp} offers to restore the iPod, choose Cancel.` : ""}`,
      };
    case "fetching":
      return { title: "RainbOS", rows: [], caption: "Getting the newest RainbOS and its features from GitHub, and checking every file." };
    case "unavailable":
      return { title: "RainbOS", rows: [], caption: `${s.problem ?? "RainbOS couldn't be downloaded."} Nothing was written to your iPod.` };
    case "refused":
      return {
        title: "Not supported",
        rows: [],
        caption: refusalCaption(s, w) + (canRestore(s) ? ` A copy of its software is saved on this ${w.computer}, and we can put it back.` : ""),
      };
    case "rockbox":
      return {
        title: "Rockbox",
        rows: [],
        caption: "Rockbox's loader is on this iPod. Installing RainbOS replaces it, so Rockbox won't start until you install its loader again. Your music stays.",
      };
    case "interrupted":
      if (s.restoring) return progressScreen(s);
      if (s.confirmingRestore)
        return {
          title: "Unfinished",
          rows: [],
          caption: `This writes the saved copy back over your iPod's software and checks it. Your music stays. ${w.asksPermission}; keep the iPod connected until it's done.`,
        };
      return { title: "Unfinished", rows: [], caption: unfinishedCaption(s) };
    case "restore":
      if (s.restoring) return progressScreen(s);
      return { title: "Saved copies", rows: [], caption: restoreCaption(s, w) };
    case "firmware":
      return {
        title: "iPod",
        rows: MAIN_MENU.map((label) => ({ label })),
        caption: "This is your iPod as Apple made it. RainbOS builds on Apple's own software, so we need that file first.",
      };
    case "features":
    case "confirm": {
      const f = extensions.find((e) => e.id === peek);
      if (f && !f.ready) return { title: "Soon", rows: [], caption: `${f.name} isn't ready yet.` };
      const change = f ? changeOf(s, f.id) : null;
      const removed = change === "remove";
      // A feature pointed at shows its item, unless it is to be removed: the preview shows the iPod as it will be.
      const shown = f && !chosen.includes(f) && !removed ? [...chosen, f] : chosen;
      // The menu the pointed-at feature adds to, or Music.
      const title = f?.menuItem && MENUS[f.menuItem.menu] ? f.menuItem.menu : "Music";
      const refused = f && s.notes.find((n) => n.id === f.id)?.refused;
      const hint = f && changeHint(change, f.name);
      const caption = hint
        ? hint
        : f
          ? `${f.description} (${f.where})${refused ? ` It didn't load when your iPod last started: ${refused}.` : ""}`
          : s.phase === "confirm"
            ? reviewCaption(s)
            : "Point at a feature to see what it does and where it shows up.";
      return { title, rows: onScreen(menu(title, shown, peek)), caption };
    }
    case "installing":
      return progressScreen(s);
    case "failed":
      return { title: "Stopped", rows: [], caption: s.problem ?? "Something went wrong." };
    case "done":
      return s.restored
        ? {
            title: "iPod",
            rows: MAIN_MENU.slice(0, 3).map((label) => ({ label })),
            caption: `${s.ejectFailed ? "Back as it was, but your iPod couldn't be ejected." : "Back as it was. Your iPod is ejected and safe to unplug."}${s.note ? `\n\n${s.note}` : ""}`,
          }
        : { title: "Music", rows: onScreen(menu("Music", chosen, null)), caption: doneCaption(s, chosen) };
  }
}

/** What the notice about the music library says, and whether it offers the repair; null when there's nothing to say. */
export type MusicNotice = { lines: string[]; repair: boolean; busy: boolean };

const songs = (n: number) => `${n} ${n === 1 ? "song" : "songs"}`;

/**
 * The notice about the music library, shown after the iPod is recognised only when its library is out of step with
 * its music files. Missing and unlisted files are reported and left alone; only the sizes are repaired.
 */
export function musicNotice(s: State, w: Words = HERE): MusicNotice | null {
  const m = s.music;
  if (!m || s.musicDismissed || !["firmware", "features", "confirm", "done"].includes(s.phase)) return null;
  if (s.repairingMusic) return { lines: ["Repairing your iPod's music library…"], repair: false, busy: true };
  const lines: string[] = [];
  if (s.musicFixed !== null)
    lines.push(`Repaired ${songs(s.musicFixed)}: they play to the end now. We kept a copy of the old music library on this ${w.computer}.`);
  if (m.wrongSizes)
    lines.push(
      `${m.wrongSizes} of ${songs(m.tracks)} may stop early or be skipped: your iPod's music library lists them as smaller than their files.`,
    );
  if (s.musicProblem) lines.push(`The repair stopped: ${s.musicProblem}. Your music library is as it was.`);
  const left: string[] = [];
  if (m.missing) left.push(`${songs(m.missing)} in the library ${m.missing === 1 ? "has" : "have"} no music file on your iPod`);
  if (m.unlisted)
    left.push(`${m.unlisted} music ${m.unlisted === 1 ? "file" : "files"} on your iPod ${m.unlisted === 1 ? "isn't" : "aren't"} in the library`);
  if (left.length) lines.push(`${left.join(", and ")}. We leave these as they are.`);
  if (!lines.length) return null;
  if (m.appleSync && (m.wrongSizes || s.musicFixed))
    lines.push(w.syncNotice);
  return { lines, repair: m.wrongSizes > 0, busy: false };
}
