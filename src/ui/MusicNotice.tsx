// The notice about the iPod's music library, under the header, when its library is out of step with its music files
// or the features on it couldn't be read.
import type { Installer, State } from "../flow/installer";
import { musicNotice } from "./screen";

export default function MusicNotice({ state, installer }: { state: State; installer: Installer }) {
  const notice = musicNotice(state);
  if (!notice) return null;
  return (
    <div className="mx-auto -mt-4 mb-4 flex w-full max-w-3xl items-start gap-4 rounded-2xl bg-amber-400/10 px-5 py-2.5 text-sm text-amber-100 ring-1 ring-amber-300/30" role="status">
      <div className={`flex-1 space-y-0.5 ${notice.busy ? "animate-pulse" : ""}`}>
        {notice.lines.map((line) => (
          <p key={line}>{line}</p>
        ))}
      </div>
      {!notice.busy && (
        <div className="flex shrink-0 gap-2">
          <button className="rounded-full bg-white/10 px-4 py-1.5 hover:bg-white/15" onClick={installer.dismissMusic}>
            {notice.repair ? "Not now" : "OK"}
          </button>
          {notice.repair && (
            <button className="rounded-full bg-amber-400 px-4 py-1.5 font-semibold text-zinc-900 hover:bg-amber-300" onClick={installer.repairMusic}>
              Repair
            </button>
          )}
        </div>
      )}
    </div>
  );
}
