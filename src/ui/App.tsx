// The installer's window: header, the big iPod with its caption, the feature list beside it on the features and
// review steps, and the main button.
import { useEffect, useMemo, useState, useSyncExternalStore } from "react";
import type { Backend } from "../backend/seam";
import { createInstaller } from "../flow/installer";
import Action from "./Action";
import { CornerStripes, Steps, Wordmark } from "./Chrome";
import Features from "./Features";
import Ipod from "./Ipod";
import { screenFor } from "./screen";

export default function App({ backend }: { backend: Backend }) {
  const installer = useMemo(() => createInstaller(backend), [backend]);
  useEffect(() => installer.start(), [installer]);
  const state = useSyncExternalStore(installer.subscribe, installer.getState);
  const [peek, setPeek] = useState<string | null>(null);
  const screen = screenFor(state, peek);
  const choosing = state.phase === "features" || state.phase === "confirm";

  return (
    <div className="relative flex min-h-full flex-col overflow-hidden bg-gradient-to-br from-zinc-900 via-zinc-800 to-indigo-950 pb-12 text-zinc-100 select-none">
      <CornerStripes />
      <header className="grid grid-cols-3 items-center px-8 pt-3 pb-8 text-sm text-zinc-400">
        <Wordmark />
        <Steps phase={state.phase} />
        <span className="text-right">{state.player ? `${state.player.name} · ${state.player.model}` : "No iPod connected"}</span>
      </header>

      <main className="flex flex-1 items-start justify-center gap-16 px-8">
        <div className="flex flex-col items-center">
          <Ipod scale={1.3} title={screen.title} rows={screen.rows} dim={state.phase === "waiting"} />
          <p className="mt-6 min-h-24 max-w-sm text-center text-zinc-300" aria-live="polite">
            {screen.caption}
          </p>
        </div>
        {choosing && <Features state={state} installer={installer} onPeek={setPeek} />}
      </main>

      <footer className="flex justify-center px-8 pt-4">
        <Action state={state} installer={installer} />
      </footer>
    </div>
  );
}
