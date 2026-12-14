# RainbOS iPod Installer

Install [RainbOS](https://github.com/rainbos-ipod/rainbos-4g) on an iPod 4th generation with a black-and-white screen
(the 4G mono). RainbOS keeps Apple's own iPod software, fixes some of its bugs, and adds the features you pick, such
as album art on Now Playing, gapless playback, lyrics and an Up Next queue. The installer saves a copy of your iPod's
software before it changes anything, so you can put it back at any time.

## What you need

- An iPod 4th generation with a black-and-white screen, on Apple's software 3.1.1. The app checks this and tells you
  if the iPod needs Apple's update first.
- A Mac with macOS 10.13 or later, Apple silicon or Intel, or an x86_64 PC with Linux or Windows 10 or later.

## Install RainbOS

1. Download the file for your computer. The Mac and Linux apps are in the
   [latest release](https://github.com/rainbos-ipod/rainbos-ipod-installer/releases/latest). The Windows app is a
   beta, in the [releases](https://github.com/rainbos-ipod/rainbos-ipod-installer/releases) list as a prerelease
   whose name ends in "for Windows (beta)". We haven't tested it on many machines yet, so if something goes wrong,
   please tell us in a [GitHub issue](https://github.com/rainbos-ipod/rainbos-ipod-installer/issues).
   - Mac: the `.dmg`. Open it and drag the app to Applications. The `.app.zip` holds the same app.
   - Linux: the `.AppImage`. Run `chmod +x RainbOS-iPod-Installer-*.AppImage` to make it runnable, then open it.
   - Windows: the `.msi`. Open it to install the app.
2. Open the app. On Windows, the `.msi` isn't signed yet, so SmartScreen stops it the first time.
   Click More info, then Run anyway.
3. Put the iPod in disk mode and plug it in. Hold Menu and the centre button until the Apple logo shows, then hold
   the centre button and Play until the disk mode screen shows. The app asks for permission before it reads or writes
   the iPod: macOS and Linux ask for your password, and Windows asks for administrator permission. An iPod last
   restored on a Mac installs from a Mac or Linux as it is. On Linux, if the app says its music volume would mount
   read-only, eject it from a Mac first, as it says. On Windows it needs restoring formatted for Windows first, in
   iTunes or Apple Devices, which erases it.
4. The app asks for Apple's iPod software, `iPod_4.3.1.1.ipsw`. Click Get it from Apple, then come back to the app.
   It finds the file in Downloads.
5. Tick the features you want, check the summary and click Install. The app saves a copy of your iPod's software,
   writes RainbOS, and tells you when to eject.

The app tells you when a new version of it is out, and installs it when you click Update.

## Change features or update

Open the app and plug the iPod in again. It shows the features you have, ticked, and marks any that have an update.
Tick or untick features and click Update. When only features change, the app copies their files and leaves the
iPod's software alone.

## Album art

The 4G mono has a small grey screen and a slow processor, so RainbOS doesn't open your covers while a song plays.
Instead, when you install or update with Album Art ticked, the app reads the cover of every album on the iPod,
shrinks it to a 48 by 48 pixel picture in the screen's four shades of grey, and saves all of them in one small file
on the iPod. Now Playing shows the picture from that file, so songs start as quickly as before. Each album gets one
picture.

### Where the covers come from

- The cover saved inside the song files. Music, iTunes and most tag editors put it there.
- The covers iOpenPod keeps on the iPod. iOpenPod removes the cover from songs it converts, such as FLAC files, and
  saves its own copy instead. RainbOS uses that copy first, so a cover you changed in iOpenPod shows too.

RainbOS can't see a cover that only lives in your music app's library on the computer, or an image file such as
`cover.jpg` in the album's folder, unless iOpenPod copied it to the iPod. If an album shows no art, add the cover to
its song files and sync again. An album with no cover shows Now Playing as normal.

iOpenPod has an option to remove album art from songs on iPods without a colour screen, to save space. With it on,
neither the song files nor iOpenPod's thumbnails hold a cover, so RainbOS has nothing to make a picture from. Turn it
off and sync again for the albums you want art on.

ZenPod refuses to sync an iPod that iOpenPod has already synced. Pick one of the two for each iPod. Both work with
Album Art, as do Music and Finder.

### After you add music

An album you sync after the art was made shows a grey square with a note and a circular arrow on Now Playing. It
means the picture for that album isn't made yet. There are two ways to make it:

- Plug the iPod in and open the app. With Album Art ticked, click Make album art again, or Update if you're also
  changing features. This is the quickest way, and it remakes the art for every album.
- On the iPod, choose Settings, then Update Album Art. It makes pictures only for albums it hasn't seen yet, a batch
  at a time, and tells you when to run it again. It's much slower than the app and uses battery, so use the app for a
  lot of new music.

### When a cover changes

Update Album Art on the iPod never redoes an album that already has a picture. To pick up a changed cover, use the
app, which makes every picture again.

## Go back

To put your iPod back as Apple made it, plug it in, open the app and choose Put back a saved copy. Your music
stays. To start RainbOS without any features, for example if a feature misbehaves, hold Menu and Play while the
iPod starts.

If an install stops part way, for example because the cable came out, the iPod may not start. Put it in disk mode as
in step 3, plug it in and open the app, which offers to put it back as it was.

# For developers

## Repositories

RainbOS has four repositories:

- [`rainbos-4g`](https://github.com/rainbos-ipod/rainbos-4g): the firmware, its releases, and the research notes, specs and developer docs.
- [`rainbos-extensions`](https://github.com/rainbos-ipod/rainbos-extensions): the extensions and their catalog.
- `rainbos-ipod-installer`, this one: the app, and `rainbow-installer`, a command line for the same steps.
- [`rainbow-emu`](https://github.com/rainbos-ipod/rainbow-emu): the iPod 4G emulator the firmware's tests run in.

The app downloads the newest firmware release from `rainbos-4g`'s GitHub Releases and the extensions from the
extensions catalog. It never ships Apple's firmware.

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
local release folder still works: `python3 ../rainbos-tools/release.py --firmware . --tag v0.0.0 --stock Firmware-4.3.1.1`
in [rainbos-4g](https://github.com/rainbos-ipod/rainbos-4g), with
[rainbos-tools](https://github.com/rainbos-ipod/rainbos-tools) checked out beside it, writes `rainbos-4g/build/release`, which a development build finds by itself, and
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
player in disk mode (`--disk disk4` on a Mac, `--disk sdb` on Linux, `--disk PhysicalDrive2` on Windows) or a
file that holds a firmware area (`--file area.bin`). Run it with no arguments for usage. On Linux, run it with sudo,
or allow access when Linux asks for your password. On Windows a disk opens only with administrator rights, so it
asks for them through User Account Control unless the terminal already has them. When a 4G connects in disk mode,
Finder says it needs to be restored: dismiss that dialog without restoring before running a command, because the
disk does not read reliably while it is open.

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
that finds Apple's file in a Downloads folder and accepts it. `RAINBOW_VIDEO_5G_STOCK`, set to `iPod_13.1.3.ipsw`,
`iPod_20.1.3.ipsw` or `Firmware-13.6.3`, and `RAINBOW_VIDEO_5_5G_STOCK`, set to `iPod_25.1.3.ipsw` or `Firmware-25.6.3`,
add the tests that build a Video's disk image from that file, formatted for Windows and for a Mac, and install,
update and restore on it; on a Mac they also attach the Mac-formatted image in the model's block size with
`hdiutil` and install, update and restore on it through the Mac's own unmount and mount. `RAINBOW_MUSIC_VOLUME`, set to a mounted player's
volume such as `/Volumes/PLAYLIST`, adds a test that checks its music database's sizes, reading only. On a Mac,
`RAINBOW_SCRATCH_MAC_DIR`, set to a folder outside the repository, adds a test that builds a Mac-formatted disk
image there with `hdiutil`, attaches it, and installs, updates, recovers and restores on it.
`RAINBOW_SCRATCH_HFS_DIR`, set the same way, adds the HFS+ writer's test against Apple's tools: journaled and
non-journaled volumes made with `hdiutil`, the installer's kind of work cut at writes spread through it
(`RAINBOW_HFS_CUTS`, 24 by default), and `fsck_hfs` and a macOS mount afterwards.

## Documentation

- [docs/architecture-installer.md](docs/architecture-installer.md): the installer's architecture, as decided.
- [docs/specs/4g-mono-installer.md](docs/specs/4g-mono-installer.md): the spec the installer was built from.
- [GLOSSARY.md](GLOSSARY.md): the domain terms.
- The firmware spec, the research notes on the device and Apple's firmware, and the release manifest's format are in
  [rainbos-4g](https://github.com/rainbos-ipod/rainbos-4g/tree/main/docs).

## Layout

| Path | What lives there |
|---|---|
| `src/` | The app's screens, in React and TypeScript. `backend/seam.ts` is the one seam of named commands they call, `flow/` moves the window from step to step, `ui/` draws it, with each model's iPod drawing in `ui/looks.ts`, and `dev/` holds the mock player and its scenario switch, which only development builds include. `package.json`, `vite.config.ts` and `index.html` at the top level build it. |
| `src-tauri/` | Rust workspace. `firmware-format` parses and assembles firmware areas, `injector` moves bytes (files, and raw disks through `authopen`), `installer-core` holds model entries, input checks, patch files, release folders and downloading a release from GitHub, the build, backups and the backup store, the intent record, finding and recognising an attached player, installing a release on one, firmware area and data volume, recovering an install that stopped part way and putting back any saved copy, and checking and repairing the music database's file sizes, `album-art` reads a player's `iTunesDB` and converts iOpenPod's thumbnails, or else the pictures embedded in its music, into the album-art extension's `covers.bin`, `player-volume` is the music volume as a mounted folder or an HFS+ partition the installer writes itself, crash-safe through the volume's journal or a redo file, `rainbow-installer` is the command line, and `app` is the Tauri app, whose commands answer the seam in `src/backend/seam.ts`. Model entries are data files compiled in. |
| `docs/` | The installer's architecture and its spec. |
| `scripts/` | `build-mac.sh`, `build-linux.sh` and `build-windows.sh` build the releases, and `release.mjs` checks an app tag, names the files and fills in the release notes. |
| `.github/` | The release workflow and the release notes' template. |

Patch definitions are not kept here. They come from [rainbos-4g](https://github.com/rainbos-ipod/rainbos-4g)'s releases, which the installer
reads as files, so this repository holds no catalogue that could disagree with what ships.

## No Apple firmware

This repository holds no stock image, no dump of a player and no image built from one.

## Thanks

RainbOS is inspired by [RepriseOS](https://github.com/RepriseOS), which brings patched firmware and extensions to the
iPod Classic 6th generation. We wanted the same for the 4th generation mono. Thanks to the RepriseOS developers.

## Licence

GPL-3.0. See [LICENSE](LICENSE).
