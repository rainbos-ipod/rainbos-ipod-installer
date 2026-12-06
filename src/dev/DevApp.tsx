// Development only: the app behind the mock, with a switch to pick a scenario and replay it. main.tsx imports
// this only in development builds, so a release build holds neither the mock nor the switch.
import { useMemo, useState } from "react";
import { compose } from "../backend/seam";
import { BUILT, tauriBackend } from "../backend/tauri";
import App from "../ui/App";
import { createMockBackend } from "./mock";
import { isScenario, SCENARIOS, type Scenario } from "./scenarios";

type Choice = Scenario | "real";

// Inline styles, because the release CSS is built without this directory.
const bar: React.CSSProperties = {
  position: "fixed",
  bottom: 12,
  left: 12,
  zIndex: 50,
  display: "flex",
  alignItems: "center",
  gap: 8,
  padding: "4px 10px",
  borderRadius: 9999,
  background: "#a21caf",
  color: "white",
  font: "12px ui-monospace, monospace",
  boxShadow: "0 0 0 2px rgb(255 255 255 / 0.4)",
};
const control: React.CSSProperties = { background: "#701a75", color: "white", border: 0, borderRadius: 4, padding: "3px 8px", font: "inherit" };

// Inside the Tauri window, the commands built in Rust can run for real, with the mock behind the rest.
const inTauri = "__TAURI_INTERNALS__" in window;

function initial(): Choice {
  const s = new URLSearchParams(location.search).get("scenario");
  return isScenario(s) || (s === "real" && inTauri) ? s : "fresh-found";
}

export default function DevApp() {
  const [choice, setChoice] = useState<Choice>(initial);
  const [run, setRun] = useState(0);
  const backend = useMemo(
    () => (choice === "real" ? compose(tauriBackend, createMockBackend("fresh-found"), BUILT) : createMockBackend(choice)),
    // A new run gets a new pretend player.
    [choice, run],
  );

  const pick = (c: Choice) => {
    const u = new URL(location.href);
    u.searchParams.set("scenario", c);
    history.replaceState(null, "", u);
    setChoice(c);
  };

  return (
    <>
      <App key={`${choice}-${run}`} backend={backend} />
      <div style={bar}>
        <span style={{ opacity: 0.7 }}>mock</span>
        <select style={control} value={choice} onChange={(e) => pick(e.target.value as Choice)} aria-label="Scenario">
          {SCENARIOS.map((s) => (
            <option key={s.id} value={s.id}>
              {s.label}
            </option>
          ))}
          {inTauri && <option value="real">Real commands where built</option>}
        </select>
        <button style={control} onClick={() => setRun((r) => r + 1)}>
          Replay
        </button>
      </div>
    </>
  );
}
