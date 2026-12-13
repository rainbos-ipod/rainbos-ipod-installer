// The installer's window: header, the notices about a newer app and the music library, the big iPod with its
// caption, the feature list beside it on the features and review steps or the saved copies when one is put back, and
// the main button.
import { useEffect, useMemo, useState, useSyncExternalStore } from "react";
import type { Backend, Player } from "../backend/seam";
import { canRestore, createInstaller } from "../flow/installer";
import { createUpdater } from "../flow/update";
import Action from "./Action";
import Backups from "./Backups";
import { CornerStripes, Steps, Wordmark } from "./Chrome";
import Features from "./Features";
import Ipod from "./Ipod";
import MusicNotice from "./MusicNotice";
import { lookFor } from "./looks";
import Review from "./Review";
import { screenFor } from "./screen";
import UpdateNotice from "./UpdateNotice";
import Warning from "./Warning";

export default function App({ backend }: { backend: Backend }) {
  const installer = useMemo(() => createInstaller(backend), [backend]);
  useEffect(() => installer.start(), [installer]);
  const state = useSyncExternalStore(installer.subscribe, installer.getState);
  const updater = useMemo(() => createUpdater(backend), [backend]);
  useEffect(() => updater.start(), [updater]);
  const update = useSyncExternalStore(updater.subscribe, updater.getState);
  const [peek, setPeek] = useState<string | null>(null);
  const screen = screenFor(state, peek);

  return (
    <div className="relative flex min-h-full flex-col overflow-hidden bg-gradient-to-br from-zinc-900 via-zinc-800 to-indigo-950 pb-12 text-zinc-100 select-none">
      <CornerStripes />
      <header className="grid grid-cols-3 items-center px-8 pt-3 pb-8 text-sm text-zinc-400">
        <Wordmark />
        <Steps phase={state.phase} />
        <PlayerLabel player={state.player} />
      </header>

      <UpdateNotice update={update} updater={updater} state={state} backend={backend} />
      <MusicNotice state={state} installer={installer} />

      <main className="flex flex-1 items-start justify-center gap-16 px-8">
        <div className="flex flex-col items-center">
          <Ipod
            scale={1.3}
            look={lookFor(state.player?.model ?? state.models[0]?.name)}
            title={screen.title}
            rows={screen.rows}
            bar={screen.bar}
            dim={state.phase === "waiting"}
          />
          <p className="mt-6 min-h-24 w-96 whitespace-pre-line text-center text-zinc-300" aria-live="polite">
            {screen.caption}
          </p>
          {canRestore(state) && (
            <button className="mt-2 text-sm text-amber-300 underline-offset-4 hover:underline" onClick={installer.chooseRestore}>
              Put back a saved copy
            </button>
          )}
        </div>
        {state.phase === "features" && <Features state={state} installer={installer} onPeek={setPeek} />}
        {state.phase === "confirm" && (state.warning ? <Warning state={state} /> : <Review state={state} />)}
        {state.phase === "restore" && <Backups state={state} installer={installer} />}
      </main>

      <footer className="flex justify-center px-8 pt-4">
        <Action state={state} installer={installer} />
      </footer>
    </div>
  );
}

/** The attached player as it really is: its name and model, then its capacity and Apple's software version. */
function PlayerLabel({ player }: { player: Player | null }) {
  if (!player) return <span className="text-right">No iPod connected</span>;
  return (
    <span className="flex flex-col items-end">
      <span>
        {player.name} · {player.model}
      </span>
      <span className="text-xs text-zinc-500">
        {player.capacity} · Apple software {player.software}
      </span>
    </span>
  );
}
