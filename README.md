# RainbOS iPod Installer

A Mac app that installs [RainbOS](https://github.com/rainbos-ipod/rainbos-4g), patched-stock firmware for the iPod 4th generation with a
monochrome screen (the 4G mono), and the extensions a person picks. It keeps a backup of the iPod's firmware before
it writes and can put it back, updates a player that already has RainbOS, and recovers an install that stopped part
way. It is written in Rust with a Tauri and React interface, and includes `rainbow-installer`, a command line for the
same steps.

## Where it fits

RainbOS is four repositories, each GPL-3.0:

- [`rainbos-4g`](https://github.com/rainbos-ipod/rainbos-4g): the firmware, its releases, and the research notes, specs and developer docs.
- [`rainbos-extensions`](https://github.com/rainbos-ipod/rainbos-extensions): the extensions and their catalog.
- `rainbos-ipod-installer`, this one: the app.
- [`rainbow-emu`](https://github.com/rainbos-ipod/rainbow-emu): the iPod 4G emulator the firmware's tests run in.

The app downloads the newest firmware release from `rainbos-4g`'s GitHub Releases and the extensions from the
extensions catalog. It never ships Apple's firmware: the person downloads `iPod_4.3.1.1.ipsw` from Apple, and the app
finds it in Downloads.

## How RainbOS differs from RepriseOS

[RepriseOS](https://github.com/RepriseOS) patches Apple's stock firmware on the iPod Classic (6G, 6.5G and 7G) and
installs it with a Tauri app. RainbOS does the same for the 4G mono, on Apple's RetailOS 3.1.1. This app follows the
RepriseOS installer's workflow and shape, with its own code: nothing here is forked or copied from it.

## Building and testing

You need Node.js, a stable Rust toolchain and Xcode's command line tools.

```sh
npm install
npm test               # the flow, driven through the seam by the mock's scenarios
npm run typecheck
npm run check-release  # builds the release front end and fails if the mock is in it
cd src-tauri && cargo test --workspace
npm run build:mac      # the checks, then the release app, which calls only the real commands
```

`npm run build:mac` runs `scripts/build-mac.sh`: the checks above, then `tauri build` for this Mac, leaving the
`.dmg` and the zipped `.app` in `build/mac/`. `scripts/build-mac.sh universal-apple-darwin` builds for Apple
silicon and Intel at once (it needs the `aarch64-apple-darwin` and `x86_64-apple-darwin` Rust targets), and
`--no-checks` skips the tests. A release build downloads the firmware release from GitHub and holds no mock.

## Releasing the app

The app releases on its own, apart from the firmware. Its version is `version` in `src-tauri/Cargo.toml`'s
`[workspace.package]`, which the bundle uses too. To release, set that version, commit, and push a tag `v` and the
version, such as `v0.2.0`; a suffix such as `v0.3.0-beta.1` makes a prerelease. The release workflow
(`.github/workflows/release.yml`) checks the tag matches the version, runs `scripts/build-mac.sh
universal-apple-darwin`, and attaches the `.dmg` and the zipped `.app` to a draft GitHub Release with the notes in
`.github/release-notes.md`, which say how to open the app. Review the draft and publish it. Running the workflow by
hand builds the same files as the run's artifact without releasing.

The app is unsigned for now: the bundle is ad-hoc signed (`signingIdentity` `-` in `tauri.conf.json`), which Apple
silicon needs to run it, and is not notarised, so macOS asks the person to allow it once in System Settings.
Signing and notarising come later.

## The app

Every screen can run on a mock player, whose scenario switch shows each state, or on the real commands.

```sh
npm run dev            # the Tauri window, with the mock player and its scenario switch
npm run web            # the same in a browser, at http://localhost:1420/?scenario=fresh-found
```

To use it, download `iPod_4.3.1.1.ipsw` from Apple (below), plug in the iPod in disk mode, open the app and follow
its steps: it finds the player and Apple's file, shows the features, and asks before it writes.

The features step shows the newest RainbOS release on GitHub and the extensions catalog's features it supports,
downloaded, checked and kept in Application Support (see
[the architecture](docs/architecture-installer.md#where-patches-come-from-and-what-the-user-is-shown)). The
repositories live in the `rainbos-ipod` GitHub organisation; set `RAINBOS_GITHUB_OWNER` to try another owner. For development, a
local release folder still works: `python3 tools/release.py --stock Firmware-4.3.1.1` in
[rainbos-4g](https://github.com/rainbos-ipod/rainbos-4g) writes `rainbos-4g/build/release`, which a development build finds by itself, and
`RAINBOS_RELEASE` names another folder, or `github` to download in a development build. In the Tauri window, choose "Real commands where built" in the
scenario switch to see it.

Finding the player is real. In the Tauri window, choose "Real commands where built" in the scenario switch and plug
in a 4G mono in disk mode: the app finds it, asks macOS once for read access, and shows its name, capacity and
version. Reading is read-only, and a player the app can't install on is refused with its reason.

Installing is real. Install on the review step asks macOS for write access, saves a backup of the firmware area in
the backup store and checks it, builds the image from Apple's file, the backup and the release's core, writes it
and rereads it, then mounts the music volume and copies the chosen extensions into `RainbOS/ext`, with
`RainbOS/version.txt` and, when Album Art is chosen, `RainbOS/art/covers.bin`. A step that fails stops there and
says what happened.

Updating is real. A player that already has RainbOS opens on Features with its extensions ticked, and those new
in the release; one the person removed stays off. Unticking an installed one marks it Remove and drops it from the
preview, the review lists what is added, removed and kept, and the button says Update, or No changes. Each shows the memory it took at the player's last start or why
it didn't load, and the player's crash reports follow the list. When only extensions change, the firmware area is
left alone: no backup, no write prompt, only `RainbOS/ext` and its records.

Recovering an interrupted install is real. When the intent record names an unfinished write for the player that is
plugged in, the Connect step shows the Unfinished screen. Put it back as it was asks for confirmation, then macOS's
write prompt, writes back the backup the install started from, rereads it, clears the intent record and deletes the
temporary files an interrupted copy left under `RainbOS/`.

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
fallback mirror are in [RetailOS build identity](https://github.com/rainbos-ipod/rainbos-4g/blob/main/docs/research/retailos-build-identity.md#obtaining-stock-images-b).

`cargo test` runs everything that needs no Apple files. Set `RAINBOW_STOCK` to `Firmware-4.3.1.1` and
`RAINBOW_AREA` to a captured firmware area to add the test that builds from them and rehearses a write and a
restore on a copy, and set `RAINBOS_RELEASE` as well to add the test that installs that release on a copy. `RAINBOW_STOCK` alone, set to `Firmware-4.3.1.1` or `iPod_4.3.1.1.ipsw`, adds the app's test
that finds Apple's file in a Downloads folder and accepts it. `RAINBOW_MUSIC_VOLUME`, set to a mounted player's
volume such as `/Volumes/PLAYLIST`, adds a test that checks its music database's sizes, reading only.

## Documentation

- [docs/architecture-installer.md](docs/architecture-installer.md): the installer's architecture, as decided.
- [docs/specs/4g-mono-installer.md](docs/specs/4g-mono-installer.md): the spec the installer was built from.
- [GLOSSARY.md](GLOSSARY.md): the domain terms.
- Prior art, audited: [the RepriseOS installer](docs/prior-art-reprise-installer.md) and
  [the 5.5G patcher](docs/prior-art-ipod55firm-backend.md). Nothing here is built on either.
- The firmware spec, the research notes on the device and Apple's firmware, and the release manifest's format are in
  [rainbos-4g](https://github.com/rainbos-ipod/rainbos-4g/tree/main/docs).

## Layout

| Path | What lives there |
|---|---|
| `src/` | The app's screens, in React and TypeScript. `backend/seam.ts` is the one seam of named commands they call, `flow/` moves the window from step to step, `ui/` draws it, with each model's iPod drawing in `ui/looks.ts`, and `dev/` holds the mock player and its scenario switch, which only development builds include. `package.json`, `vite.config.ts` and `index.html` at the top level build it. |
| `src-tauri/` | Rust workspace. `firmware-format` parses and assembles firmware areas, `injector` moves bytes (files, and raw disks through `authopen`), `installer-core` holds model entries, input checks, patch files, release folders and downloading a release from GitHub, the build, backups and the backup store, the intent record, finding and recognising an attached player, installing a release on one, firmware area and data volume, recovering an install that stopped part way and putting back any saved copy, and checking and repairing the music database's file sizes, `album-art` reads a player's `iTunesDB` and converts the pictures embedded in its music into the album-art extension's `covers.bin`, `rainbow-installer` is the command line, and `app` is the Tauri app, whose commands answer the seam in `src/backend/seam.ts`. Model entries are data files compiled in. |
| `docs/` | The installer's architecture, its spec and the prior-art audits. |
| `scripts/` | `build-mac.sh` builds the Mac release, and `release.mjs` checks an app tag and fills in the release notes. |
| `.github/` | The release workflow and the release notes' template. |

Patch definitions are not kept here. They come from [rainbos-4g](https://github.com/rainbos-ipod/rainbos-4g)'s releases, which the installer
reads as files, so this repository holds no catalogue that could disagree with what ships.

## Two rules

**No Apple firmware in this repository.** No stock image, no dump of a player, no image built from one.

**No code copied from GPL-3.0 prior art.** The RepriseOS installer's workflow and structure are ours to follow; its
code is not pasted here.

## Licence

RainbOS iPod Installer is free software under the GNU General Public License, version 3 only; see
[LICENSE](LICENSE).
