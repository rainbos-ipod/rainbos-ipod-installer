// A drawing of the 4G: its screen in the mono LCD's green-grey, a title bar and menu rows, and the click wheel.
import type { Row } from "./screen";

const LCD = "#c9d3c1";

type Props = { title: string; rows: Row[]; dim: boolean; scale?: number; bar?: number };

export default function Ipod({ title, rows, dim, scale = 1, bar }: Props) {
  const px = (n: number) => n * scale;
  return (
    <div
      className={`flex flex-col items-center rounded-[28px] bg-gradient-to-b from-zinc-50 to-zinc-200 shadow-xl ring-1 ring-zinc-300 transition-opacity ${dim ? "opacity-40" : ""}`}
      style={{ width: px(200), height: px(330), padding: px(16) }}
    >
      <div
        className="w-full overflow-hidden rounded-md font-[Chicago,Geneva,sans-serif] text-zinc-900 ring-2 ring-zinc-400"
        style={{ height: px(130), fontSize: px(11), lineHeight: 1.35, background: LCD }}
        role="img"
        aria-label={[title, ...rows.map((r) => r.label)].filter(Boolean).join(", ") || "iPod screen"}
      >
        {title && (
          <div className="border-b border-zinc-700/60 text-center font-bold" style={{ padding: px(2) }}>
            {title}
          </div>
        )}
        {rows.map((r) => (
          <div
            key={r.label}
            className={`flex justify-between ${r.isNew ? "font-bold" : ""}`}
            style={{ padding: `${px(1)}px ${px(4)}px`, ...(r.highlight ? { background: "#18181b", color: LCD } : {}) }}
          >
            <span>{r.label}</span>
            {!r.plain && <span>›</span>}
          </div>
        ))}
        {bar !== undefined && (
          <div
            className="border border-zinc-900"
            style={{ margin: `${px(4)}px ${px(6)}px`, height: px(7) }}
            role="progressbar"
            aria-valuenow={Math.round(bar * 100)}
          >
            <div className="h-full bg-zinc-900" style={{ width: `${bar * 100}%` }} />
          </div>
        )}
      </div>
      <div
        className="mt-auto grid place-items-center rounded-full bg-white shadow-inner ring-1 ring-zinc-300"
        style={{ width: px(150), height: px(150) }}
      >
        <div className="rounded-full bg-zinc-100 ring-1 ring-zinc-300" style={{ width: px(52), height: px(52) }} />
      </div>
    </div>
  );
}
