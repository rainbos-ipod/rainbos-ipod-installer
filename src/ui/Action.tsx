// The one main button at the bottom, with Back beside it on the features and review steps, under the warning, and when a restore is confirmed or a saved copy chosen.
import { useEffect, useState } from "react";
import { installButton, type Installer, type State } from "../flow/installer";

const pill = "rounded-full px-[1.6rem] py-[0.6rem] text-lg font-semibold shadow-lg disabled:opacity-60";
const quiet = `${pill} bg-white/10 hover:bg-white/15`;
const main = `${pill} bg-indigo-500 hover:bg-indigo-400`;
const restore = `${pill} bg-amber-500 text-zinc-900`;

export default function Action({ state, installer }: { state: State; installer: Installer }) {
  switch (state.phase) {
    case "waiting":
      return <span className="animate-pulse text-zinc-400">Waiting for your iPod…</span>;
    case "reading":
      return <span className="animate-pulse text-zinc-400">Reading your iPod…</span>;
    case "fetching":
      return <span className="animate-pulse text-zinc-400">Getting RainbOS…</span>;
    case "unavailable":
      return (
        <button className={main} onClick={installer.startAgain}>
          Try again
        </button>
      );
    case "rockbox":
      return (
        <div className="flex gap-3">
          <button className={quiet} onClick={installer.tryAnother}>
            Try another iPod
          </button>
          <button className={main} onClick={installer.replaceRockbox}>
            Replace Rockbox's loader
          </button>
        </div>
      );
    case "refused":
      return (
        <button className={quiet} onClick={installer.tryAnother}>
          Try another iPod
        </button>
      );
    case "interrupted":
      if (state.restoring)
        return (
          <button className={restore} disabled>
            Putting it back…
          </button>
        );
      if (state.confirmingRestore)
        return (
          <div className="flex gap-3">
            <button className={quiet} onClick={installer.back}>
              Back
            </button>
            <button className={restore} onClick={installer.restore}>
              Write it back
            </button>
          </div>
        );
      return (
        <button className={restore} onClick={installer.askRestore}>
          Put it back as it was
        </button>
      );
    case "restore":
      if (state.restoring)
        return (
          <button className={restore} disabled>
            Putting it back…
          </button>
        );
      return (
        <div className="flex gap-3">
          <button className={quiet} onClick={installer.back}>
            Back
          </button>
          <button className={restore} onClick={installer.restore} disabled={!state.restoreChoice || !state.connected}>
            Write it back
          </button>
        </div>
      );
    case "firmware": {
      const { stock } = state;
      if (stock.kind === "found")
        return (
          <button className={main} onClick={installer.useFoundStock}>
            Use {stock.file.name} from Downloads
          </button>
        );
      if (stock.kind === "ok")
        return (
          <button className={main} onClick={installer.next}>
            Next
          </button>
        );
      return (
        <div className="flex flex-col items-center gap-3">
          {stock.kind === "wrong" && <span className="max-w-md text-center text-amber-300">{stock.reason}</span>}
          <div className="flex gap-3">
            <button className={main} onClick={installer.getFromApple}>
              Get it from Apple
            </button>
            <button className={quiet} onClick={installer.chooseStockFile}>
              Choose file…
            </button>
          </div>
          <span className="text-sm text-zinc-400">Or drop the file on this window.</span>
        </div>
      );
    }
    case "features":
      return (
        <div className="flex items-center gap-3">
          <button className={quiet} onClick={installer.back}>
            Back
          </button>
          <button className={main} onClick={installer.review}>
            Review
          </button>
        </div>
      );
    case "confirm": {
      const button = installButton(state);
      if (state.warning) return <Agree state={state} installer={installer} />;
      return (
        <div className="flex items-center gap-4">
          <button className={quiet} onClick={installer.back}>
            Back
          </button>
          <span className="max-w-xs text-sm text-zinc-400">
            {!button.enabled
              ? ""
              : state.coreCurrent
                ? "Music stays put. Only RainbOS's folder on your iPod changes."
                : "Music stays put. We keep a copy of your iPod's software first."}
          </span>
          <button
            className={`${pill} bg-emerald-500 text-zinc-900 enabled:hover:bg-emerald-400 disabled:bg-white/10 disabled:text-zinc-400`}
            onClick={installer.install}
            disabled={!button.enabled || state.repairingMusic}
          >
            {button.label}
          </button>
        </div>
      );
    }
    case "installing": {
      const p = state.progress;
      // A step that counts moves the bar through its own share as it goes.
      const within = p?.count?.total ? p.count.done / p.count.total : 0;
      const share = p ? Math.min(1, (p.done + within) / p.steps.length) : 0;
      return (
        <div className="h-2 w-96 overflow-hidden rounded-full bg-white/10" role="progressbar" aria-valuenow={Math.round(share * 100)}>
          <div className="h-full bg-indigo-400 transition-all duration-700" style={{ width: `${share * 100}%` }} />
        </div>
      );
    }
    case "failed":
      return (
        <button className={quiet} onClick={installer.startAgain}>
          Start again
        </button>
      );
    case "done":
      return state.ejectFailed ? (
        <div className="flex gap-3">
          <button className={quiet} onClick={installer.startAgain}>
            Start again
          </button>
          <button className={main} onClick={installer.retryEject} disabled={state.ejecting}>
            {state.ejecting ? "Ejecting…" : "Try eject again"}
          </button>
        </div>
      ) : (
        <button className={quiet} onClick={installer.startAgain}>
          Start again
        </button>
      );
  }
}

/**
 * Back and Agree under the warning. Agree is a new button, so the focus and a second click meant for Install don't
 * land on it, and it waits a moment before it answers.
 */
function Agree({ state, installer }: { state: State; installer: Installer }) {
  const [ready, setReady] = useState(false);
  useEffect(() => {
    const t = setTimeout(() => setReady(true), 800);
    return () => clearTimeout(t);
  }, []);
  return (
    <div className="flex items-center gap-4">
      <button className={quiet} onClick={installer.back}>
        Back
      </button>
      <span className="max-w-xs text-sm text-zinc-400">Nothing is written to your iPod until you agree.</span>
      <button className={restore} onClick={installer.agree} disabled={!ready || state.repairingMusic}>
        Agree and {state.player?.rainbos ? "update" : "install"}
      </button>
    </div>
  );
}
