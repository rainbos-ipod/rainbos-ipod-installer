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

1. Download the file for your computer. The Mac app is in the
   [latest release](https://github.com/rainbos-ipod/rainbos-ipod-installer/releases/latest). The Linux and Windows
   apps are a beta, in the [releases](https://github.com/rainbos-ipod/rainbos-ipod-installer/releases) list as a
   prerelease whose name ends in "for Linux and Windows (beta)". We haven't tested them on many machines yet, so if
   something goes wrong, please tell us in a
   [GitHub issue](https://github.com/rainbos-ipod/rainbos-ipod-installer/issues).
   - Mac: the `.dmg`. Open it and drag the app to Applications. The `.app.zip` holds the same app.
   - Linux: the `.AppImage` or the `.deb`. Run `chmod +x RainbOS-iPod-Installer-*.AppImage` to make the AppImage
     runnable, then open it. On Debian or Ubuntu, install the `.deb` with
     `sudo apt install ./RainbOS-iPod-Installer-*.deb`.
   - Windows: the `.msi`. Open it to install the app.
2. Open the app.
   - Mac: a release signed and notarised by Apple opens like any other app. If the release notes say how to open
     an unsigned app, macOS warns you the first time: on macOS 15 or later, open System Settings, go to Privacy &
     Security and click Open Anyway. On macOS 14 or earlier, right-click the app and choose Open.
   - Windows: the `.msi` isn't signed yet, so SmartScreen stops it. Click More info, then Run anyway.
3. Put the iPod in disk mode and plug it in. Hold Menu and the centre button until the Apple logo shows, then hold
   the centre button and Play until the disk mode screen shows. The app asks for permission before it reads or writes
   the iPod: macOS and Linux ask for your password, and Windows asks for administrator permission. On Windows, an
   iPod last restored on a Mac needs restoring in iTunes or Apple Devices first, which erases it.
4. The app asks for Apple's iPod software, `iPod_4.3.1.1.ipsw`. Click Get it from Apple, then come back to the app.
   It finds the file in Downloads.
5. Tick the features you want, check the summary and click Install. The app saves a copy of your iPod's software,
   writes RainbOS, and tells you when to eject.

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

## Releasing the app

The app releases on its own, apart from the firmware. Its version is `version` in `src-tauri/Cargo.toml`'s
`[workspace.package]`, which the bundle uses too. To release, set that version, commit, and push a tag `v` and the
version, such as `v0.2.0`; a suffix such as `v0.3.0-beta.1` makes a prerelease. The release workflow
(`.github/workflows/release.yml`) checks the tag matches the version, and runs `scripts/build-mac.sh
universal-apple-darwin`, `scripts/build-linux.sh` and `scripts/build-windows.sh`. They build the Mac `.dmg` and
zipped `.app`, the Linux AppImage and `.deb`, and the Windows `.msi`, all x86_64 apart from the universal Mac app.
For a prerelease tag, the workflow attaches every file to one draft prerelease. For a regular tag such as `v0.6.0`,
it attaches the Mac files to a draft release on that tag, and the Linux and Windows files to a draft beta
prerelease on a new tag, `v0.6.0-linux-windows-beta`, at the same commit. On a regular version the Linux and
Windows files' names say beta, such as `RainbOS-iPod-Installer-0.6.0-beta-linux-x86_64.AppImage`. GitHub makes the
beta's tag when you publish the beta, and the workflow neither runs for that tag nor accepts it as an app tag. The
notes come from `.github/release-notes.md`, which keeps each part's lines between markers such as `{{#mac}}` and
`{{/mac}}`. They say how to open an unsigned Mac app, and the beta's notes ask for reports in GitHub issues. Review the drafts
and publish them. Running the workflow by hand builds the same files as the run's artifacts without releasing.

### Signing the Mac app

The workflow signs and notarises the Mac app when the repository has all six signing secrets in GitHub Actions:

- `APPLE_CERTIFICATE`: the Developer ID Application certificate and its private key, as a base64 `.p12`.
- `APPLE_CERTIFICATE_PASSWORD`: the `.p12`'s password.
- `APPLE_SIGNING_IDENTITY`: the certificate's name, such as `Developer ID Application: Your Name (TEAMID)`.
- `APPLE_API_ISSUER`: the issuer ID of the App Store Connect API key.
- `APPLE_API_KEY`: the key's ID.
- `APPLE_API_KEY_P8`: the contents of the key's `AuthKey_<key ID>.p8` file.

With them, Tauri signs the app with Developer ID and the hardened runtime, notarises it with Apple's notary service
and staples the ticket to it. `scripts/build-mac.sh` then notarises the `.dmg`, which Tauri signs but does not
notarise, with `xcrun notarytool submit --wait` and staples it with `xcrun stapler staple`, and zips the stapled app.
The workflow writes the `.p8` to the runner's temporary folder for Tauri, and deletes it after the build. It then
checks the unzipped app with `codesign --verify --deep --strict` and `spctl --assess --type execute`, and the
`.dmg` with `spctl` and `xcrun stapler validate`. The release notes leave out the steps for opening an unsigned app.

Without the secrets, as in a fork or a local build, the app is ad-hoc signed (`signingIdentity` `-` in
`tauri.conf.json`), which Apple silicon needs to run it, and is not notarised, so macOS asks the person to allow it
once in System Settings, and the release notes say how. If some secrets are set but not all, the workflow stops
rather than release an unsigned app by mistake. The app needs no entitlements: it reaches the raw disk through
`/usr/libexec/authopen`, a separate system program that asks for permission and hands back an open file, which the
hardened runtime allows. The Windows `.msi` is unsigned, so SmartScreen warns before it installs.

To sign locally, build with `APPLE_SIGNING_IDENTITY` set to an identity in your keychain, and with
`APPLE_API_ISSUER`, `APPLE_API_KEY` and `APPLE_API_KEY_PATH` (the path of the `.p8`) set as well to notarise.

### Setting up signing

You need a paid Apple Developer account. On your Mac:

1. Create a Developer ID Application certificate in the Apple Developer site's Certificates, IDs & Profiles page,
   and install it in your keychain.
2. In Keychain Access, export the certificate with its private key as `cert.p12`, and choose a password.
3. In App Store Connect, under Users and Access, Integrations, create an API key with Developer access. Note the
   issuer ID and the key ID, and download `AuthKey_<key ID>.p8`.
4. Find the identity's exact name with `security find-identity -v -p codesigning`.

Then set the secrets from the files, in this repository's folder, so no value appears on the command line or in
your shell history. Each `gh secret set` without a value asks for it, and does not show what you type:

```sh
base64 -i cert.p12 | gh secret set APPLE_CERTIFICATE
gh secret set APPLE_CERTIFICATE_PASSWORD
gh secret set APPLE_SIGNING_IDENTITY
gh secret set APPLE_API_ISSUER
gh secret set APPLE_API_KEY
gh secret set APPLE_API_KEY_P8 < AuthKey_ABC123.p8
```

Replace `ABC123` with your key ID. Delete `cert.p12` afterwards, and keep the `.p8` somewhere safe, since Apple
lets you download it only once. The next release tag builds a signed and notarised app. To go back to ad-hoc
builds, remove all six with `gh secret delete`.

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
that finds Apple's file in a Downloads folder and accepts it. `RAINBOW_MUSIC_VOLUME`, set to a mounted player's
volume such as `/Volumes/PLAYLIST`, adds a test that checks its music database's sizes, reading only.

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
| `src-tauri/` | Rust workspace. `firmware-format` parses and assembles firmware areas, `injector` moves bytes (files, and raw disks through `authopen`), `installer-core` holds model entries, input checks, patch files, release folders and downloading a release from GitHub, the build, backups and the backup store, the intent record, finding and recognising an attached player, installing a release on one, firmware area and data volume, recovering an install that stopped part way and putting back any saved copy, and checking and repairing the music database's file sizes, `album-art` reads a player's `iTunesDB` and converts iOpenPod's thumbnails, or else the pictures embedded in its music, into the album-art extension's `covers.bin`, `rainbow-installer` is the command line, and `app` is the Tauri app, whose commands answer the seam in `src/backend/seam.ts`. Model entries are data files compiled in. |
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
