// The parts of the window around the iPod: the wordmark, the step dashes and the rainbow corner.
import { STEPS, stepOf, type Phase } from "../flow/installer";

// The six colours of Apple's classic logo, top to bottom.
const APPLE_RAINBOW = ["#61BB46", "#FDB827", "#F5821F", "#E03A3E", "#963D97", "#009DDC"];

export function Wordmark() {
  return (
    <span className="text-2xl font-bold tracking-tight" aria-label="RainbOS">
      {["R", "a", "i", "n", "b", "OS"].map((t, i) => (
        <span key={t} style={{ color: APPLE_RAINBOW[i] }}>
          {t}
        </span>
      ))}
    </span>
  );
}

export function Steps({ phase }: { phase: Phase }) {
  const at = stepOf(phase);
  return (
    <div className="relative flex justify-center">
      <div className="flex gap-2" aria-hidden>
        {STEPS.map((s, i) => (
          <span key={s.label} className={`h-1.5 w-7 rounded-full ${i <= at ? "bg-indigo-400" : "bg-white/15"}`} />
        ))}
      </div>
      <span className="absolute top-full mt-2 text-xs whitespace-nowrap text-zinc-300">
        Step {at + 1} of {STEPS.length}: {STEPS[at].label}
      </span>
    </div>
  );
}

/** Six stripes, 9px each, cut diagonally across the lower-right corner, green first from the top. */
export function CornerStripes() {
  const stops = APPLE_RAINBOW.map((c, i) => `${c} calc(100% - ${(6 - i) * 9}px) calc(100% - ${(5 - i) * 9}px)`);
  return (
    <div
      className="pointer-events-none absolute right-0 bottom-0 h-48 w-48"
      style={{ background: `linear-gradient(135deg, transparent calc(100% - 54px), ${stops.join(", ")})` }}
      aria-hidden
    />
  );
}
