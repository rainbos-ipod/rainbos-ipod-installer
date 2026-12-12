// The real back end: every command of the seam as a Tauri command of the same name in snake case, implemented
// in src-tauri/crates/app. Progress and player reports arrive over a Channel; dropped files over Tauri's drop event.
import { Channel, invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { releasePage } from "../flow/update";
import type { Backend, Command, PlayerReport, Progress } from "./seam";

/** The commands the Rust side implements so far. Each later ticket adds its own when it makes one real. */
export const BUILT: readonly Command[] = [
  "supportedModel",
  "watchPlayer",
  "findStock",
  "chooseStockFile",
  "checkStock",
  "openLink",
  "watchDrops",
  "readRelease",
  "readInstalled",
  "checkMusic",
  "repairMusic",
  "coreIsCurrent",
  "install",
  "findUnfinished",
  "restoreBackup",
  "backupFolder",
  "findBackups",
  "checkUpdate",
  "installUpdate",
];

/** The update the last check found, which `installUpdate` installs. */
let found: Update | null = null;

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
  // Tauri's own drop event rather than a command, since only it knows the dropped file's path.
  watchDrops(onDrop) {
    const listening = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === "drop" && payload.paths.length) onDrop(payload.paths[0]);
    });
    return () => void listening.then((stop) => stop());
  },
  readRelease: () => invoke("read_release"),
  readInstalled: (playerId) => invoke("read_installed", { playerId }),
  checkMusic: (playerId) => invoke("check_music", { playerId }),
  repairMusic: (playerId) => invoke("repair_music", { playerId }),
  coreIsCurrent: (playerId, stockPath) => invoke("core_is_current", { playerId, stockPath }),
  install(request, onProgress) {
    const channel = new Channel<Progress>();
    channel.onmessage = onProgress;
    return invoke("install", { request, onProgress: channel });
  },
  backupFolder: (playerId) => invoke("backup_folder", { playerId }),
  findUnfinished: (playerId) => invoke("find_unfinished", { playerId }),
  findBackups: (playerId) => invoke("find_backups", { playerId }),
  restoreBackup(request, onProgress) {
    const channel = new Channel<Progress>();
    channel.onmessage = onProgress;
    return invoke("restore_backup", { request, onProgress: channel });
  },
  // Tauri's updater plugin checks the manifest, downloads, checks the signature against the public key in
  // tauri.conf.json and installs. On Windows the .msi's installer closes the app and opens it again itself.
  async checkUpdate() {
    found = await check();
    if (!found) return null;
    const installs = await invoke<boolean>("self_updates");
    return { version: found.version, notes: found.body ?? "", installs, page: releasePage(found.rawJson) };
  },
  async installUpdate(onProgress) {
    if (!found) throw new Error("There is no update to install");
    let done = 0;
    let total: number | null = null;
    await found.downloadAndInstall((event) => {
      if (event.event === "Started") total = event.data.contentLength ?? null;
      else if (event.event === "Progress") done += event.data.chunkLength;
      onProgress({ done, total });
    });
    await relaunch();
  },
};
