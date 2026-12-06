// The real back end: every command of the seam as a Tauri command of the same name in snake case, implemented
// in src-tauri/crates/app. Progress and player reports arrive over a Channel.
import { Channel, invoke } from "@tauri-apps/api/core";
import type { Backend, Command, PlayerReport, Progress } from "./seam";

/** The commands the Rust side implements so far. Each later ticket adds its own when it makes one real. */
export const BUILT: readonly Command[] = ["supportedModel", "watchPlayer"];

export const tauriBackend: Backend = {
  supportedModel: () => invoke("supported_model"),
  watchPlayer(onChange) {
    const channel = new Channel<PlayerReport | null>();
    channel.onmessage = onChange;
    const watch = invoke<number>("watch_player", { onChange: channel });
    return () => void watch.then((id) => invoke("unwatch_player", { id }));
  },
  findStock: () => invoke("find_stock"),
  chooseStockFile: () => invoke("choose_stock_file"),
  checkStock: (path) => invoke("check_stock", { path }),
  openLink: (url) => invoke("open_link", { url }),
  readRelease: () => invoke("read_release"),
  readInstalled: (playerId) => invoke("read_installed", { playerId }),
  install(request, onProgress) {
    const channel = new Channel<Progress>();
    channel.onmessage = onProgress;
    return invoke("install", { request, onProgress: channel });
  },
  findUnfinished: (playerId) => invoke("find_unfinished", { playerId }),
  restoreBackup(playerId, onProgress) {
    const channel = new Channel<Progress>();
    channel.onmessage = onProgress;
    return invoke("restore_backup", { playerId, onProgress: channel });
  },
};
