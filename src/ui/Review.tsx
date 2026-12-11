// The review step's list of what the install changes, beside the iPod in the features column's place: the iPod's
// software, then each feature added, updated, removed and kept, so nothing changes without being named before Install.
import { changeOf, reviewSummary, type State } from "../flow/installer";
import { ChangeTag } from "./Features";
import { HERE } from "./system";

export default function Review({ state }: { state: State }) {
  const release = state.release;
  if (!release) return null;
  const { adding, updating, removing, keeping, software, artAgain } = reviewSummary(state);
  const version = `RainbOS ${release.version}`;
  const softwareLine = {
    install: `${version} is installed. We keep a copy of your iPod's software on this ${HERE.computer} first.`,
    update: `Updates to ${version}. We keep a copy of your iPod's software on this ${HERE.computer} first.`,
    same: "Stays as it is.",
    checking: "Checking whether it changes…",
  }[software];
  const nothing = software === "same" && !adding.length && !updating.length && !removing.length && !artAgain;
  // On a first install every chosen feature is added, so the tags would say nothing; the list alone does.
  const update = software !== "install";
  return (
    <div className="flex w-80 flex-col">
      <h2 className="mb-3 text-sm tracking-wide text-zinc-400 uppercase">{update ? "What changes" : "What is installed"}</h2>
      <div className="rounded-xl bg-indigo-500/20 px-4 py-3 ring-1 ring-indigo-400/60">
        <span className="font-semibold">Your iPod's software</span>
        <p className="mt-0.5 text-xs text-zinc-300">{softwareLine}</p>
      </div>
      <ul className="mt-3 max-h-80 divide-y divide-white/5 overflow-y-auto rounded-xl bg-white/5 ring-1 ring-white/10" aria-label="Features">
        {adding.map((name) => (
          <li key={`add-${name}`} className="flex items-center gap-3 px-4 py-2">
            <span className="flex-1">{name}</span>
            {update && <ChangeTag change="add" />}
          </li>
        ))}
        {updating.map((name) => {
          const id = release.extensions.find((e) => e.name === name)?.id ?? name;
          return (
            <li key={`update-${name}`} className="flex items-center gap-3 px-4 py-2">
              <span className="flex-1">{name}</span>
              <ChangeTag change={changeOf(state, id) === "replace" ? "replace" : "update"} />
            </li>
          );
        })}
        {removing.map((name) => (
          <li key={`remove-${name}`} className="flex items-center gap-3 px-4 py-2">
            <span className="flex-1">
              <span className="text-zinc-500 line-through decoration-rose-400/70">{name}</span>
              <span className="block text-xs text-zinc-500">Its settings are kept, in case you add it back.</span>
            </span>
            <ChangeTag change="remove" />
          </li>
        ))}
        {keeping.map((name) => (
          <li key={`keep-${name}`} className="flex items-center gap-3 px-4 py-2 text-zinc-400">
            <span className="flex-1">{name}</span>
            <ChangeTag change="installed" />
          </li>
        ))}
        {artAgain && (
          <li className="px-4 py-2 text-xs text-zinc-400">Album art is made again from the music on your iPod now.</li>
        )}
        {nothing && <li className="px-4 py-2 text-zinc-400">No feature is added, updated or removed.</li>}
        {!update && !adding.length && <li className="px-4 py-2 text-zinc-400">RainbOS alone, with no features.</li>}
      </ul>
    </div>
  );
}
