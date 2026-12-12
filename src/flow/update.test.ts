import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AppUpdate, Backend, Download } from "../backend/seam";
import { createInstaller, type State } from "./installer";
import { createUpdater, releasePage, updateNotice, type Updater } from "./update";

const idle: State = createInstaller({} as Backend).getState();
const offer: AppUpdate = {
  version: "0.7.0",
  notes: "See what's new in 0.7.0: https://github.com/rainbos-ipod/rainbos-ipod-installer/releases/tag/v0.7.0",
  installs: true,
  page: "https://github.com/rainbos-ipod/rainbos-ipod-installer/releases/tag/v0.7.0",
};

let updater: Updater;
let stop: () => void;
let install: ReturnType<typeof vi.fn<(onProgress: (d: Download) => void) => Promise<void>>>;

function start(check: () => Promise<AppUpdate | null>) {
  install = vi.fn<(onProgress: (d: Download) => void) => Promise<void>>(() => new Promise(() => {}));
  updater = createUpdater({ checkUpdate: check, installUpdate: install });
  stop = updater.start();
}

const notice = (installer: State = idle) => updateNotice(updater.getState(), installer);

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  stop?.();
  vi.useRealTimers();
});

describe("the check at startup", () => {
  it("says nothing when this version is the newest", async () => {
    start(async () => null);
    await vi.runAllTimersAsync();
    expect(notice()).toBeNull();
  });

  it("says nothing when GitHub can't be reached or the manifest can't be read", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    start(() => Promise.reject(new Error("error sending request")));
    await vi.runAllTimersAsync();
    expect(notice()).toBeNull();
    expect(warn).toHaveBeenCalled();
  });

  it("offers a newer version with its notes", async () => {
    start(async () => offer);
    await vi.runAllTimersAsync();
    expect(notice()).toMatchObject({ version: "0.7.0", notes: offer.notes, installs: true, updating: false });
  });
});

describe("an offered update", () => {
  beforeEach(async () => {
    start(async () => offer);
    await vi.runAllTimersAsync();
  });

  it("isn't offered or installed while an install, a restore or a music repair runs, and comes back after", () => {
    const busy: State[] = [
      { ...idle, phase: "installing" },
      { ...idle, phase: "interrupted", restoring: true },
      { ...idle, phase: "features", repairingMusic: true },
    ];
    for (const installer of busy) {
      expect(notice(installer)).toBeNull();
      updater.update(installer);
      expect(install).not.toHaveBeenCalled();
    }
    expect(notice({ ...idle, phase: "done" })).not.toBeNull();
  });

  it("goes away on Later", () => {
    updater.later();
    expect(notice()).toBeNull();
  });

  it("downloads and installs on Update, showing how far it has got", async () => {
    updater.update(idle);
    expect(install).toHaveBeenCalledOnce();
    expect(notice()).toMatchObject({ updating: true, percent: null });
    install.mock.calls[0][0]({ done: 25, total: 100 });
    expect(notice()).toMatchObject({ updating: true, percent: 25 });
    updater.update(idle);
    expect(install).toHaveBeenCalledOnce();
  });

  it("tells the notice only when the whole percent changes, not on every chunk", () => {
    updater.update(idle);
    const changed = vi.fn();
    updater.subscribe(changed);
    const report = install.mock.calls[0][0];
    report({ done: 0, total: 80_000_000 });
    for (let done = 4096; done <= 1_200_000; done += 4096) report({ done, total: 80_000_000 });
    expect(notice()).toMatchObject({ percent: 1 });
    expect(changed).toHaveBeenCalledTimes(2);
  });

  it("says why an update stopped and offers it again", async () => {
    install.mockImplementationOnce(() => Promise.reject(new Error("the signature doesn't match")));
    updater.update(idle);
    await vi.runAllTimersAsync();
    expect(notice()).toMatchObject({ updating: false, problem: "the signature doesn't match" });
    updater.update(idle);
    expect(install).toHaveBeenCalledTimes(2);
  });
});

describe("the .deb", () => {
  it("points to the release page instead of installing", async () => {
    start(async () => ({ ...offer, installs: false, page: "https://example.test/beta" }));
    await vi.runAllTimersAsync();
    expect(notice()).toMatchObject({ installs: false, page: "https://example.test/beta" });
    updater.update(idle);
    expect(install).not.toHaveBeenCalled();
  });
});

describe("the release page", () => {
  it("is the release that holds the Linux build, from the manifest", () => {
    const manifest = {
      platforms: {
        "linux-x86_64": {
          url: "https://github.com/rainbos-ipod/rainbos-ipod-installer/releases/download/v0.7.0-linux-windows-beta/RainbOS-iPod-Installer-0.7.0-beta-linux-x86_64.AppImage",
        },
      },
    };
    expect(releasePage(manifest)).toBe("https://github.com/rainbos-ipod/rainbos-ipod-installer/releases/tag/v0.7.0-linux-windows-beta");
  });

  it("is the releases page when the manifest doesn't say", () => {
    expect(releasePage({})).toBe("https://github.com/rainbos-ipod/rainbos-ipod-installer/releases");
    expect(releasePage({ platforms: { "linux-x86_64": { url: "https://example.test/x.AppImage" } } })).toBe(
      "https://github.com/rainbos-ipod/rainbos-ipod-installer/releases",
    );
  });
});
