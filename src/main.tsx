import { createRoot } from "react-dom/client";
import "./index.css";
import { tauriBackend } from "./backend/tauri";
import App from "./ui/App";

const root = createRoot(document.getElementById("root")!);

// import.meta.env.DEV is false in a release build, so the bundler drops this branch and the mock with it.
if (import.meta.env.DEV) {
  void import("./dev/DevApp").then(({ default: DevApp }) => root.render(<DevApp />));
} else {
  root.render(<App backend={tauriBackend} />);
}
