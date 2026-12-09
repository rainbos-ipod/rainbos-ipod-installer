# Rainbow iPod Installer

A Mac application that puts patched-stock firmware onto iPods through a per-model injector. The first target is
the iPod 4th-generation mono, and the firmware it installs there is [RainbOS 4G](../rainbos-4g/).

Written in Rust with a Tauri interface, deliberately in the shape of the RepriseOS installer, whose workflow we
copied and whose code we did not fork. See [docs/architecture-installer.md](docs/architecture-installer.md).

- **Installer spec, first target:** [docs/specs/4g-mono-installer.md](docs/specs/4g-mono-installer.md)
- **Firmware spec, RainbOS 4G:** [docs/specs/rainbos-4g-firmware.md](docs/specs/rainbos-4g-firmware.md)
- **Open work:** [the RainbOS 4G map](issues/initial-research/0030-map-rainbos-4g-from-first-boot-to-first-feature.md), from an
  emulator boot to Album Artists as an extension
- **Installer architecture, decided:** [docs/architecture-installer.md](docs/architecture-installer.md)
- **Earlier maps:** [issues/0001](issues/initial-research/0001-map-patched-stock-ipod-firmware-beyond-the-classic.md), the installer
  decisions, closed 2026-11-27; [issues/0029](issues/initial-research/0029-direction-for-the-ipod-4g-firmware-effort.md), the
  firmware direction, closed 2026-12-02
- **Domain terms:** [GLOSSARY.md](GLOSSARY.md)
- **Tracker convention:** [docs/agents/issue-tracker.md](docs/agents/issue-tracker.md)
- **Prior art, audited:** [the Reprise installer](docs/prior-art-reprise-installer.md) and
  [the 5.5G patcher](docs/prior-art-ipod55firm-backend.md). Prior art only; nothing here is built on either.
- **Device facts, read from hardware:** [docs/spike-4g-mono-device.md](docs/spike-4g-mono-device.md)
- **Read-only device probe:** [tools/probe_firmware_partition.swift](tools/probe_firmware_partition.swift)

## Layout

Paths marked *planned* do not exist yet; they are where the named work goes when it starts.

| Path | What lives there |
|---|---|
| `issues/` | Maps and tickets, grouped by directory: `initial-research/` and `features/`. Convention in `docs/agents/issue-tracker.md`. |
| `GLOSSARY.md` | Domain vocabulary. |
| `docs/architecture-installer.md` | The living overview of decided installer architecture. |
| `docs/research/` | Measurements from the device and the firmware. Findings, not design. |
| `docs/specs/` | Output of the spec-assembly ticket, one file per target. |
| `tools/` | The device probe and other one-off analysis. |
| `docs/adr/` | *Planned.* Starts when a decision must be dated and immutable rather than edited in place. |
| `src/` | The app's screens, in React and TypeScript. `backend/seam.ts` is the one seam of named commands they call, `flow/` moves the window from step to step, `ui/` draws it, with each model's iPod drawing in `ui/looks.ts`, and `dev/` holds the mock player and its scenario switch, which only development builds include. `package.json`, `vite.config.ts` and `index.html` at the top level build it. |
| `src-tauri/` | Rust workspace. `firmware-format` parses and assembles firmware areas, `injector` moves bytes (files, and raw disks through `authopen`), `installer-core` holds model entries, input checks, patch files, release folders and downloading a release from GitHub, the build, backups and the backup store, the intent record, finding and recognising an attached player, installing a release on one, firmware area and data volume, recovering an install that stopped part way and putting back any saved copy, and checking and repairing the music database's file sizes, `album-art` reads a player's `iTunesDB` and converts the pictures embedded in its music into the album-art extension's `covers.bin`, `rainbow-installer` is the command line, and `app` is the Tauri app, whose commands answer the seam in `src/backend/seam.ts`. Model entries are data files compiled in. |

Patch definitions are not kept here. They belong to [../rainbos-4g](../rainbos-4g), which owns the firmware
work, and reach the installer as files it reads, so this repository holds no catalogue that could disagree with
what ships. Firmware build work for the 4G mono lives there too. Captured firmware areas, dumps and stock Apple
images live outside both repositories, in `~/ipod-research/`, because they are Apple's copyrighted work and
contain one person's device data.

## The app

The app is being built in [installer-app tickets](issues/installer-app/), starting from
[0058](issues/installer-app/0058-the-app-shell-with-the-chosen-design-on-a-mock-player.md): every screen of the chosen
design, driven by a mock player until each command turns real.

```sh
npm install
npm run dev            # the Tauri window, with the mock player and its scenario switch
npm run web            # the same in a browser, at http://localhost:1420/?scenario=fresh-found
npm test               # the flow, driven through the seam by the mock's scenarios
npm run check-release  # builds the release front end and fails if the mock is in it
npx tauri build        # the release app, which calls only the real commands
```

The features step shows the newest RainbOS release on GitHub and the extensions catalog's features it supports,
downloaded, checked and kept in Application Support (ticket 0146, see
[the architecture](docs/architecture-installer.md#where-patches-come-from-and-what-the-user-is-shown)). The GitHub
owner is a placeholder until RainbOS is published; set `RAINBOS_GITHUB_OWNER` to try another. For development, a
local release folder still works: `python3 tools/release.py --stock Firmware-4.3.1.1` in `rainbos-4g` writes
`rainbos-4g/build/release`, which a development build finds by itself, and `RAINBOS_RELEASE` names another folder,
or `github` to download in a development build. In the Tauri window, choose "Real commands where built" in the
scenario switch to see it.

Finding the player is real. In the Tauri window, choose "Real commands where built" in the scenario switch and plug
in a 4G mono in disk mode: the app finds it, asks macOS once for read access, and shows its name, capacity and
version. Reading is read-only, and a player the app can't install on is refused with its reason.

Installing is real. Install on the review step asks macOS for write access, saves a backup of the firmware area in
the backup store and checks it, builds the image from Apple's file, the backup and the release's core, writes it
and rereads it, then mounts the music volume and copies the chosen extensions into `RainbOS/ext`, with
`RainbOS/version.txt` and, when Album Art is chosen, `RainbOS/art/covers.bin`. A step that fails stops there and
says what happened. The steps to try it on the development player are in
[ticket 0062](issues/installer-app/0062-install-for-real.md#resolution).

Updating is real. A player that already has RainbOS opens on Features with its extensions ticked, and those new
in the release; one the person removed stays off. Unticking an installed one marks it Remove and drops it from the
preview, the review lists what is added, removed and kept, and the button says Update, or No changes. Each shows the memory it took at the player's last start or why
it didn't load, and the player's crash reports follow the list. When only extensions change, the firmware area is
left alone: no backup, no write prompt, only `RainbOS/ext` and its records. The steps to try it are in
[ticket 0064](issues/installer-app/0064-update-a-player-that-already-has-rainbos.md#resolution).

Recovering an interrupted install is real. When the intent record names an unfinished write for the player that is
plugged in, the Connect step shows the Unfinished screen. Put it back as it was asks for confirmation, then macOS's
write prompt, writes back the backup the install started from, rereads it, clears the intent record and deletes the
temporary files an interrupted copy left under `RainbOS/`. The steps to try it on the development player are in
[ticket 0063](issues/installer-app/0063-recover-an-interrupted-install.md#resolution).

## The command line

`rainbow-installer` backs up, builds, writes and restores a firmware area, against a
player in disk mode (`--disk diskN`) or a file that holds a firmware area (`--file area.bin`). Run it with no
arguments for usage. When a 4G connects in disk mode, Finder says it needs to be restored: dismiss that dialog
without restoring before running a command, because the disk does not read reliably while it is open.

```sh
cd src-tauri && cargo build --release
B=target/release/rainbow-installer
$B identify --disk disk4 --stock iPod_4.3.1.1.ipsw
$B backup   --disk disk4 --out backup.bin
$B build    --stock iPod_4.3.1.1.ipsw --base backup.bin --patch core.json --out image.bin
$B write    --disk disk4 --image image.bin --backup backup.bin
$B restore  --disk disk4 --backup backup.bin
```

`iPod_4.3.1.1.ipsw` is Apple's stock 3.1.1 for the 4G mono, still downloadable from
[Apple](https://secure-appldnld.apple.com/iPod/SBML/osx/bundles/061-2691.20060912.ipDcw/iPod_4.3.1.1.ipsw)
(SHA-256 `576e05def7800e28cfd9a28ec36518964ab7a356f3b035e3fc223b0816be9ed9`). The Rev A link and the
fallback mirror are in [RetailOS build identity](docs/research/retailos-build-identity.md#obtaining-stock-images-b).

`cargo test` runs everything that needs no Apple files. Set `RAINBOW_STOCK` to `Firmware-4.3.1.1` and
`RAINBOW_AREA` to a captured firmware area to add the test that builds from them and rehearses a write and a
restore on a copy, and set `RAINBOS_RELEASE` as well to add the test that installs that release on a copy. `RAINBOW_STOCK` alone, set to `Firmware-4.3.1.1` or `iPod_4.3.1.1.ipsw`, adds the app's test
that finds Apple's file in a Downloads folder and accepts it. `RAINBOW_MUSIC_VOLUME`, set to a mounted player's
volume such as `/Volumes/PLAYLIST`, adds a test that checks its music database's sizes, reading only.

## Two rules

**No Apple firmware in this repository.** No stock image, no dump of a player, no image built from one.

**No code copied from GPL-3 prior art.** The workflow and the structure are ours to copy, and pasting from the
Reprise installer would carry its licence into this repository with it.
