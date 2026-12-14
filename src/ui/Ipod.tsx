// A drawing of the player, in its model's look: the body, its screen in the mono LCD's green-grey with a title bar
// and menu rows, and the click wheel with its printed labels, or a model's row of buttons above a plain wheel.
import { FOURTH_GEN_MONO, type IpodLook } from "./looks";
import type { Row } from "./screen";

type Props = { title: string; rows: Row[]; dim: boolean; scale?: number; bar?: number; look?: IpodLook };

/** The drawing's size, the same for every look, so nothing around it moves. */
const BODY = { width: 200, height: 330 };

export default function Ipod({ title, rows, dim, scale = 1, bar, look = FOURTH_GEN_MONO }: Props) {
  const px = (n: number) => n * scale;
  const { body, screen, wheel } = look;
  return (
    <div
      className={`relative flex flex-col items-center rounded-[26px] shadow-xl transition-opacity ${dim ? "opacity-40" : ""}`}
      style={{
        width: px(BODY.width),
        height: px(BODY.height),
        background: `linear-gradient(to bottom, ${body.from}, ${body.to})`,
        boxShadow: `inset 0 0 0 1px ${body.edge}, inset 0 ${px(2)}px ${px(6)}px rgba(255,255,255,0.9), inset 0 -${px(4)}px ${px(10)}px rgba(0,0,0,0.06), 0 20px 25px -5px rgba(0,0,0,0.3)`,
      }}
    >
      <div
        className="rounded-[4px] bg-zinc-300"
        style={{ marginTop: px(screen.top), padding: px(screen.frame), boxShadow: "inset 0 1px 2px rgba(0,0,0,0.25)" }}
      >
        <div
          className="flex flex-col overflow-hidden font-[Chicago,Geneva,sans-serif]"
          style={{ width: px(screen.width), height: px(screen.height), fontSize: px(screen.fontSize), lineHeight: 1.3, background: screen.lcd, color: screen.ink }}
          role="img"
          aria-label={[title, ...rows.map((r) => r.label)].filter(Boolean).join(", ") || "iPod screen"}
        >
          {title && (
            <div className="truncate border-b border-zinc-700/60 text-center font-bold" style={{ padding: `${px(1.5)}px ${px(2)}px` }}>
              {title}
            </div>
          )}
          {rows.map((r) => (
            <div
              key={r.label}
              className={`flex justify-between gap-1 ${r.isNew ? "font-bold" : ""}`}
              style={{ padding: `${px(0.5)}px ${px(3)}px`, ...(r.highlight ? { background: screen.highlight ?? screen.ink, color: screen.lcd } : {}) }}
            >
              <span className="truncate">{r.label}</span>
              {!r.plain && <span>›</span>}
            </div>
          ))}
          {bar !== undefined && (
            <div
              className="border"
              style={{ margin: `${px(3)}px ${px(5)}px`, height: px(6), borderColor: screen.ink }}
              role="progressbar"
              aria-valuenow={Math.round(bar * 100)}
            >
              <div className="h-full" style={{ width: `${bar * 100}%`, background: screen.ink }} />
            </div>
          )}
        </div>
      </div>
      {look.buttons && <Buttons look={look.buttons} px={px} />}
      <Wheel look={wheel} px={px} printed={!look.buttons} />
    </div>
  );
}

/** The 3G's four buttons in a row: back, MENU, play and pause, forward. */
function Buttons({ look, px }: { look: NonNullable<IpodLook["buttons"]>; px: (n: number) => number }) {
  return (
    <div className="absolute left-1/2 flex -translate-x-1/2" style={{ top: px(look.top), gap: px(look.size * 0.3) }} aria-hidden>
      {["◀◀", "MENU", "▶❙❙", "▶▶"].map((label) => (
        <span
          key={label}
          className="flex items-center justify-center rounded-full font-sans font-semibold leading-none"
          style={{
            width: px(look.size),
            height: px(look.size),
            background: look.face,
            boxShadow: `inset 0 0 0 1px ${look.edge}`,
            color: look.light,
            fontSize: px(label === "MENU" ? 6 : 7),
          }}
        >
          {label}
        </span>
      ))}
    </div>
  );
}

/** The click wheel: MENU at the top, back and forward skip at the sides, play and pause at the bottom, when
 * `printed`, and otherwise a plain wheel. */
function Wheel({ look, px, printed }: { look: IpodLook["wheel"]; px: (n: number) => number; printed: boolean }) {
  const label = "absolute font-sans font-semibold leading-none";
  const inset = px(look.size * 0.07);
  return (
    <div
      className="absolute left-1/2 -translate-x-1/2 rounded-full"
      style={{
        bottom: px(look.bottom),
        width: px(look.size),
        height: px(look.size),
        background: look.face,
        boxShadow: `inset 0 0 0 1px ${look.edge}, inset 0 -${px(3)}px ${px(8)}px rgba(0,0,0,0.06)`,
        color: look.labels,
      }}
      aria-hidden
    >
      {printed && (
        <>
          <span className={`${label} left-1/2 -translate-x-1/2`} style={{ top: inset, fontSize: px(9), letterSpacing: px(0.6) }}>
            MENU
          </span>
          <span className={`${label} top-1/2 -translate-y-1/2`} style={{ left: inset, fontSize: px(9) }}>
            ◀◀
          </span>
          <span className={`${label} top-1/2 -translate-y-1/2`} style={{ right: inset, fontSize: px(9) }}>
            ▶▶
          </span>
          <span className={`${label} left-1/2 -translate-x-1/2`} style={{ bottom: inset, fontSize: px(9) }}>
            ▶❙❙
          </span>
        </>
      )}
      <div
        className="absolute top-1/2 left-1/2 -translate-x-1/2 -translate-y-1/2 rounded-full"
        style={{ width: px(look.centre), height: px(look.centre), background: look.button, boxShadow: `inset 0 0 0 1px ${look.edge}, 0 1px 2px rgba(0,0,0,0.08)` }}
      />
    </div>
  );
}
