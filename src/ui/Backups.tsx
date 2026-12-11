// "Saved copies on this Mac", or this computer: the player's backups, newest first, each with when it was taken and what it holds, one
// chosen to put back. A copy that can't be written back is greyed out with the reason. Under the list, the choice to
// remove the RainbOS folder from the iPod too, off until ticked.
import type { Installer, State } from "../flow/installer";
import { holdsLabel, takenOn } from "./screen";
import { HERE } from "./system";

export default function Backups({ state, installer }: { state: State; installer: Installer }) {
  const busy = state.restoring;
  return (
    <div className="flex w-80 flex-col">
      <h2 className="mb-3 text-sm tracking-wide text-zinc-400 uppercase">Saved copies on this {HERE.computer}</h2>
      <ul role="radiogroup" className="max-h-80 divide-y divide-white/5 overflow-y-auto rounded-xl bg-white/5 ring-1 ring-white/10">
        {state.backups.map((b) => {
          const on = state.restoreChoice === b.id;
          const off = !!b.problem || busy;
          return (
            <li key={b.id}>
              <button
                role="radio"
                aria-checked={on}
                aria-disabled={off}
                onClick={() => installer.pickBackup(b.id)}
                title={b.id}
                className={`flex w-full items-start gap-3 px-4 py-2 text-left ${off ? "cursor-default" : "hover:bg-white/10"}`}
              >
                <span className={`mt-1 h-4 w-4 shrink-0 rounded-full ring-1 ${on ? "bg-amber-400 ring-amber-300" : "ring-zinc-500"}`} />
                <span className="flex flex-col">
                  <span className={b.problem ? "text-zinc-500" : ""}>{takenOn(b)}</span>
                  <span className={`text-xs ${b.problem ? "text-amber-300/80" : "text-zinc-400"}`}>{holdsLabel(b)}</span>
                </span>
              </button>
            </li>
          );
        })}
      </ul>
      <button
        onClick={installer.toggleRemoveRainbos}
        aria-pressed={state.removeRainbos}
        aria-disabled={busy}
        className="mt-3 flex items-start gap-2 rounded-xl bg-white/5 px-4 py-3 text-left text-xs text-zinc-300 ring-1 ring-white/10 hover:text-white"
      >
        <span
          className={`mt-0.5 grid h-4 w-4 shrink-0 place-items-center rounded text-[10px] ring-1 ${state.removeRainbos ? "bg-amber-500 ring-amber-400" : "ring-zinc-500"}`}
        >
          {state.removeRainbos ? "✓" : ""}
        </span>
        Also remove the RainbOS folder from the iPod, with its features, their settings and the album art. Your music
        stays.
      </button>
    </div>
  );
}
