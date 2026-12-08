// The warning in the review list's place before the iPod's software is written: what changes, where the copy is
// kept and how to put it back. Nothing is written until the person agrees below it.
import type { State } from "../flow/installer";
import { writeWarning } from "./screen";

export default function Warning({ state }: { state: State }) {
  return (
    <div className="flex w-96 flex-col" role="alertdialog" aria-labelledby="warning-title">
      <h2 id="warning-title" className="mb-3 text-sm tracking-wide text-amber-300 uppercase">
        Before we write to your iPod
      </h2>
      <div className="space-y-2 rounded-xl bg-amber-400/10 px-4 py-3 text-sm text-amber-50 ring-1 ring-amber-300/40">
        {writeWarning(state).map((line) => (
          <p key={line} className="select-text">
            {line}
          </p>
        ))}
      </div>
    </div>
  );
}
