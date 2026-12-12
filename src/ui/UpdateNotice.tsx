// The notice under the header when a newer version of the app is out, and the panel over the window while it updates.
import type { Backend } from "../backend/seam";
import type { State } from "../flow/installer";
import { updateNotice, type Updater, type UpdateState } from "../flow/update";

const button = "rounded-full px-4 py-1.5";

export default function UpdateNotice({
  update,
  updater,
  state,
  backend,
}: {
  update: UpdateState;
  updater: Updater;
  state: State;
  backend: Pick<Backend, "openLink">;
}) {
  const notice = updateNotice(update, state);
  if (!notice) return null;
  const name = `RainbOS iPod Installer ${notice.version}`;

  if (notice.updating)
    return (
      <div className="fixed inset-0 z-40 flex items-center justify-center bg-zinc-950/70" role="status" aria-live="polite">
        <div className="w-96 rounded-2xl bg-zinc-800 px-6 py-5 text-center ring-1 ring-indigo-300/30">
          <p className="font-semibold">Updating to {name}…</p>
          <p className="mt-2 text-sm text-zinc-300">
            {notice.percent === 100 ? "Installing. The app opens again when it's done." : `Downloading${notice.percent === null ? "" : `: ${notice.percent}%`}`}
          </p>
          <div className="mt-4 h-1.5 overflow-hidden rounded-full bg-white/10">
            <div className="h-full bg-indigo-400 transition-all" style={{ width: `${notice.percent ?? 0}%` }} />
          </div>
        </div>
      </div>
    );

  return (
    <div className="mx-auto -mt-4 mb-4 flex w-full max-w-3xl items-start gap-4 rounded-2xl bg-indigo-400/10 px-5 py-2.5 text-sm text-indigo-100 ring-1 ring-indigo-300/30" role="status">
      <div className="flex-1 space-y-0.5">
        <p>{name} is out.</p>
        {notice.notes && <Notes text={notice.notes} open={backend.openLink} />}
        {!notice.installs && <p>You installed this app from the .deb, so get the new .deb from its release page and install it the same way.</p>}
        {notice.problem && <p>The update stopped: {notice.problem}. This version still works.</p>}
      </div>
      <div className="flex shrink-0 gap-2">
        <button className={`${button} bg-white/10 hover:bg-white/15`} onClick={updater.later}>
          Later
        </button>
        {notice.installs ? (
          <button className={`${button} bg-indigo-500 font-semibold hover:bg-indigo-400`} onClick={() => updater.update(state)}>
            {notice.problem ? "Try again" : "Update"}
          </button>
        ) : (
          <button className={`${button} bg-indigo-500 font-semibold hover:bg-indigo-400`} onClick={() => void backend.openLink(notice.page)}>
            Open the release page
          </button>
        )}
      </div>
    </div>
  );
}

/** The update's notes, each web address in them a link that opens in the browser. */
function Notes({ text, open }: { text: string; open: (url: string) => Promise<void> }) {
  return (
    <p className="whitespace-pre-line">
      {text.split(/(https:\/\/\S+)/).map((part, i) =>
        i % 2 ? (
          <button key={i} className="underline underline-offset-2 hover:text-white" onClick={() => void open(part)}>
            {part.replace(/^https:\/\//, "")}
          </button>
        ) : (
          part
        ),
      )}
    </p>
  );
}
