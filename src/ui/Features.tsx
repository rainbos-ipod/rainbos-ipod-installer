// "Add to your iPod": the RainbOS card, always included, then the extensions, ready ones first. On an update, each
// extension shows what the player wrote about it at its last start, its memory or that it didn't load, and the
// player's crash reports follow the list. On an update, each extension is also marked by what the update does to
// it: kept ("Installed"), updated to a newer version in the release, removed, or added. One newer on the player than
// in the release is kept unless the person chooses, under the list, to replace it with the release's.
import { changeOf, type Change, type Installer, type State } from "../flow/installer";
import { changeHint } from "./screen";

const kb = (bytes: number) => `${Math.max(1, Math.round(bytes / 1000))} KB`;

const TAGS: Record<Exclude<Change, null>, { label: string; className: string }> = {
  installed: { label: "Installed", className: "bg-white/10 text-zinc-300" },
  update: { label: "Update", className: "bg-sky-500/20 text-sky-200 ring-1 ring-sky-400/50" },
  newer: { label: "Newer", className: "bg-white/10 text-zinc-300" },
  replace: { label: "Replace", className: "bg-sky-500/20 text-sky-200 ring-1 ring-sky-400/50" },
  remove: { label: "Remove", className: "bg-rose-500/20 text-rose-200 ring-1 ring-rose-400/50" },
  add: { label: "Add", className: "bg-emerald-500/20 text-emerald-200 ring-1 ring-emerald-400/50" },
};

/** What an update does to an extension, as a small tag at the end of its row. */
export function ChangeTag({ change }: { change: Change }) {
  if (!change) return null;
  const tag = TAGS[change];
  return <span className={`rounded-full px-2 py-0.5 text-[11px] font-medium ${tag.className}`}>{tag.label}</span>;
}

type Props = { state: State; installer: Installer; onPeek: (id: string | null) => void };

export default function Features({ state, installer, onPeek }: Props) {
  const release = state.release;
  if (!release) return null;
  const extensions = [...release.extensions].sort((a, b) => Number(!a.ready) - Number(!b.ready));
  return (
    <div className="flex w-80 flex-col">
      <h2 className="mb-3 text-sm tracking-wide text-zinc-400 uppercase">Add to your iPod</h2>
      <div className="rounded-xl bg-indigo-500/20 px-4 py-3 ring-1 ring-indigo-400/60">
        <div className="flex items-center justify-between">
          <span className="font-semibold">{release.core.name}</span>
          <span className="text-xs text-indigo-200">Included</span>
        </div>
        <p className="mt-0.5 text-xs text-zinc-400">{release.core.description}</p>
      </div>
      <ul className="mt-3 max-h-80 divide-y divide-white/5 overflow-y-auto rounded-xl bg-white/5 ring-1 ring-white/10">
        {extensions.map((e) => {
          const on = state.chosen.includes(e.id);
          const blocked = installer.blockedReason(e.id);
          const off = !e.ready || !!blocked;
          const note = state.notes.find((n) => n.id === e.id);
          const change = changeOf(state, e.id);
          const aside = !e.ready
            ? "Soon"
            : note?.refused
              ? "Didn't load"
              : note?.memory
                ? kb(note.memory.block + note.memory.heapMost)
                : "";
          return (
            <li key={e.id}>
              <button
                onMouseEnter={() => onPeek(e.id)}
                onMouseLeave={() => onPeek(null)}
                onFocus={() => onPeek(e.id)}
                onBlur={() => onPeek(null)}
                onClick={() => installer.toggle(e.id)}
                aria-disabled={off}
                aria-pressed={on}
                title={
                  changeHint(change, e.name) ??
                  blocked ??
                  (note?.refused ? `Didn't load when your iPod last started: ${note.refused}` : e.description)
                }
                className={`flex w-full items-center gap-3 px-4 py-2 text-left ${off ? "cursor-default text-zinc-500" : "hover:bg-white/10"}`}
              >
                <span
                  className={`grid h-5 w-5 shrink-0 place-items-center rounded-md text-xs ring-1 ${on ? "bg-indigo-500 ring-indigo-400" : "ring-zinc-500"}`}
                >
                  {on ? "✓" : ""}
                </span>
                <span className={`flex-1 ${change === "remove" ? "text-zinc-500 line-through decoration-rose-400/70" : ""}`}>{e.name}</span>
                <span
                  className={`text-xs ${note?.refused ? "text-amber-300" : "text-zinc-500"}`}
                  title={note?.memory && !note.refused ? "Memory it took when your iPod last started" : undefined}
                >
                  {aside}
                </span>
                <ChangeTag change={change} />
              </button>
            </li>
          );
        })}
      </ul>
      <NewerOnPlayer state={state} installer={installer} />
      <PlayerNotes state={state} />
    </div>
  );
}

/** Each extension newer on the player than in the release, with the choice to replace it, off until ticked. */
function NewerOnPlayer({ state, installer }: { state: State; installer: Installer }) {
  const newer = (state.release?.extensions ?? []).filter((e) => ["newer", "replace"].includes(changeOf(state, e.id) ?? ""));
  if (!newer.length) return null;
  return (
    <div className="mt-3 space-y-2 rounded-xl bg-sky-500/10 px-4 py-3 text-xs text-sky-100 ring-1 ring-sky-400/40">
      {newer.map((e) => {
        const on = state.replace.includes(e.id);
        return (
          <div key={e.id}>
            <p>Your iPod has a newer {e.name} than this release, perhaps a test build.</p>
            <button onClick={() => installer.toggleReplace(e.id)} aria-pressed={on} className="mt-1 flex items-center gap-2 hover:text-white">
              <span className={`grid h-4 w-4 place-items-center rounded text-[10px] ring-1 ${on ? "bg-sky-500 ring-sky-400" : "ring-sky-300/60"}`}>
                {on ? "✓" : ""}
              </span>
              Replace it with this release's
            </button>
          </div>
        );
      })}
    </div>
  );
}

/** Refusals of files the app can't name, and the player's newest crash reports. */
function PlayerNotes({ state }: { state: State }) {
  const unnamed = state.notes.filter((n) => !n.id && n.refused);
  if (!unnamed.length && !state.crashes.length) return null;
  return (
    <div className="mt-3 space-y-1 rounded-xl bg-amber-500/10 px-4 py-3 text-xs text-amber-200 ring-1 ring-amber-400/40">
      {unnamed.map((n) => (
        <p key={n.file}>
          {n.file} didn't load when your iPod last started: {n.refused}.
        </p>
      ))}
      {state.crashes.length > 0 && (
        <p>
          Your iPod saved {state.crashes.length === 1 ? "a crash report" : `${state.crashes.length} crash reports`} in RainbOS/crashes:
        </p>
      )}
      {state.crashes.map((c) => (
        <p key={c.name} className="text-amber-100/80">
          {c.name}: {c.summary}
        </p>
      ))}
    </div>
  );
}
