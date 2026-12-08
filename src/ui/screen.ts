// What the big iPod's own screen shows, and the caption under it, for each moment of the flow.
import type { Art, Extension } from "../backend/seam";
import { changeOf, reviewSummary, type Change, type State } from "../flow/installer";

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
// Apple's menus in 3.1.1, as docs/research/menus-strings-settings.md and settings-items.md read them.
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

function unfinishedCaption(s: State): string {
  const at = s.unfinished && new Date(s.unfinished.startedAt);
  const when =
    at && !isNaN(at.getTime())
      ? ` on ${at.toLocaleDateString("en-GB", { day: "numeric", month: "long" })} at ${at.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" })}`
      : "";
  return `The install you began${when} stopped part way. We saved your iPod's software just before it, and can put it back as it was.`;
}

function refusalCaption(s: State): string {
  const r = s.refusal!;
  switch (r.kind) {
    case "unsupported-model":
      return `This ${s.player?.model ?? "iPod"} can't run RainbOS yet. It needs an iPod 4th generation with a black-and-white screen.`;
    case "earlier-build":
      return `This iPod has older Apple software. Update it to ${s.model?.build ?? "the latest version"} in Finder first, then plug it in again.`;
    case "unexpected-layout":
      return `This iPod's software isn't laid out the way we expect (${r.detail}), so we won't change it.`;
    case "unreadable":
      return `We couldn't read this iPod (${r.detail}). If Finder offers to restore it, choose Cancel. Then unplug it and plug it in again.`;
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
 * back, and Apple's restore as the last resort. The app puts its copy back only for an install that stopped part
 * way (ticket 0063), so that is the way back it names.
 */
export function writeWarning(s: State): string[] {
  const name = s.player?.name ?? "your iPod";
  const version = s.release ? `RainbOS ${s.release.version}` : "RainbOS";
  const where = s.backupFolder ? `in ${s.backupFolder}` : "in Application Support on this Mac";
  return [
    `${s.player?.rainbos ? `This rewrites the software on ${name} as` : `This replaces Apple's software on ${name} with`} ${version}. Your music stays.`,
    `First we save a copy of its software on this Mac, ${where}. We keep it there.`,
    "If the install stops part way, for example because the cable comes out, your iPod won't start until that copy is put back.",
    "To put it back, hold Menu + centre until the Apple logo, then centre + Play. Plug the iPod into this Mac, open this app and choose Put it back as it was.",
    "Apple's restore in Finder is the last resort. It erases your music, and it may not work for this iPod on a current Mac.",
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
  const done = "Done. Eject it in Finder and unplug it; it restarts with RainbOS.";
  const updated = (e: Extension) => ["update", "replace"].includes(changeOf(s, e.id) ?? "");
  // Where values read as places ("Settings › Gapless") or as scopes ("Everywhere"), so each follows its name.
  const lines = chosen.map((e) => `${e.name}${updated(e) ? ", updated" : ""}: ${e.where}.`);
  return [done, ...lines, ...artCaption(s.art)].join(" ");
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

export function screenFor(s: State, peek: string | null): Screen {
  const extensions = s.release?.extensions ?? [];
  const chosen = extensions.filter((e) => s.chosen.includes(e.id));
  switch (s.phase) {
    case "waiting":
      return { title: "", rows: [], caption: "Plug in your iPod. If nothing happens, hold Menu + centre until the Apple logo, then centre + Play." };
    case "reading":
      return {
        title: "About",
        rows: s.player ? [s.player.name, s.player.capacity, `Version ${s.player.software}`].map((label) => ({ label, plain: true })) : [],
        caption: "Reading your iPod's software. macOS asks for your password first. If Finder offers to restore the iPod, choose Cancel.",
      };
    case "fetching":
      return { title: "RainbOS", rows: [], caption: "Getting the newest RainbOS and its features from GitHub, and checking every file." };
    case "unavailable":
      return { title: "RainbOS", rows: [], caption: `${s.problem ?? "RainbOS couldn't be downloaded."} Nothing was written to your iPod.` };
    case "refused":
      return { title: "Not supported", rows: [], caption: refusalCaption(s) };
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
          caption:
            "This writes the saved copy back over your iPod's software and checks it. Your music stays. macOS asks for your password first; keep the iPod connected until it's done.",
        };
      return { title: "Unfinished", rows: [], caption: unfinishedCaption(s) };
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
        ? { title: "iPod", rows: MAIN_MENU.slice(0, 3).map((label) => ({ label })), caption: "Back as it was. Eject it in Finder and unplug it." }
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
export function musicNotice(s: State): MusicNotice | null {
  const m = s.music;
  if (!m || s.musicDismissed || !["firmware", "features", "confirm", "done"].includes(s.phase)) return null;
  if (s.repairingMusic) return { lines: ["Repairing your iPod's music library…"], repair: false, busy: true };
  const lines: string[] = [];
  if (s.musicFixed !== null)
    lines.push(`Repaired ${songs(s.musicFixed)}: they play to the end now. We kept a copy of the old music library on this Mac.`);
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
    lines.push(
      "Finder's sync wrote this library after RainbOS was installed. To stop it happening again, turn off \"Automatically sync when this iPod is connected\" in Finder.",
    );
  return { lines, repair: m.wrongSizes > 0, busy: false };
}
