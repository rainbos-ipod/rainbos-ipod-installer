# Installer architecture

Decided with the product owner on 2026-11-27 across the grilling of
ticket 0012 (target profile) and
ticket 0016 (backup, refusal and
restore). This is the shape the injector contract, the shell workflow and the bundle format all have to fit.
Vocabulary is in [the glossary](../GLOSSARY.md).

Revised on 2026-12-01 after a review against the research: restoring a backup moved into v1, the write is
described as non-atomic, a player must already be on the supported build, a firmware-format layer joined the
split, the builder detects overlapping writes, and identity no longer rests on `SysInfo`. Each change is marked
where it lands, and the affected tickets carry an amendment.

## Stack, repositories and layout

Ruled with the product owner on 2026-11-27 in
ticket 0020.

The application and the repository are both **RainbOS iPod Installer**. The patched firmware for the first
target is **RainbOS 4G**, which is the naming basis for later models rather than a name that has to be retired
when a second model arrives.

The stack is **Rust with a Tauri interface**, in the shape of the RepriseOS installer, so a future comparison or
merge is directory to directory rather than a rewrite. The reason is the
development loop it comes with: one `Backend.invoke(command, args)` seam in front of the device, with a mock
backend and a scenario file standing in for attached players and their failure states, which is how a screen
gets built and tested with no hardware on the desk. Our own rule, that nothing which lacks a player may require
one, is the same requirement in other words.

**Firmware work has its own repository now**, `rainbos-4g` beside this one, created empty apart from the ARMv4T
spike. Firmware build work, patch tooling and analysis scripts go there; the installer, the decision map, the
glossary and the measurements from the device stay here. Neither repository ever holds Apple firmware, a dump of
a player, or an image built from one, which is why dumps and stock images live in `~/ipod-research/`.

**The seam, as built.** Added 2026-12-06 in
ticket 0058. The screens call
the back end only through the `Backend` interface in `src/backend/seam.ts`, one typed function per command:
`supportedModels` (`supportedModel` until 0182), `watchPlayer`, `findStock`, `chooseStockFile`, `checkStock`, `openLink`, `readRelease`,
`readInstalled`, `checkMusic` and `repairMusic` (added in 0139), `coreIsCurrent` (added in 0064), `install`, `findUnfinished`, `findBackups` (added in 0152), `restoreBackup`, `backupFolder` (added in 0147), `checkUpdate` and `installUpdate` (added in 0171) and `watchDrops`. Each is a Tauri command of the same
name in snake case in the `app` crate, and `watchPlayer`, `install` and `restoreBackup` stream over a Tauri channel.
`watchDrops`, added in ticket 0060, is an exception: it
listens to Tauri's own drop event, the only place a dropped file's path is known. `checkUpdate` and `installUpdate`
are the others: they call Tauri's updater and process plugins from the front end. The flow in
`src/flow/installer.ts` holds no React and is tested through the seam with the mock's scenarios. Development builds
put the mock in `src/dev/` behind every command, and inside the Tauri window a "real commands where built" choice
uses the Rust command for each one listed in `BUILT` in `src/backend/tauri.ts` and the mock for the rest. That list
is how a ticket swaps one command from mock to real. A release build calls only the Rust commands, and holds neither
the mock nor its switch, which `npm run check-release` checks.

Layout is in [the README](../README.md). The parts that matter to the architecture: the injector and the firmware
format are Rust crates inside `src-tauri/`, model entries are data files compiled in, and patch definitions are owned by
[`rainbos-4g`](https://github.com/rainbos-ipod/rainbos-4g), where the firmware work happens, and reach this application as files it reads
rather than data baked into the binary. This repository holds no separate catalogue of features, so nothing here
can disagree with what ships. Ticket 0018
settled that, and left two things open on purpose: how a downloaded patch set is verified, and where a release
comes from.

**The app releases on its own**, settled in 0130 and built in 0150. A tag `vX.Y.Z` matching the workspace's
version builds the universal Mac app in `.github/workflows/release.yml`, through the same `scripts/build-mac.sh` a
developer runs, and attaches its `.dmg` and zipped `.app` to a draft GitHub Release. The same workflow builds the
x86_64 Linux AppImage, which goes on the same release, and the Windows `.msi`, which is in beta. For a
regular tag the `.msi` goes to a separate draft beta prerelease on the tag `vX.Y.Z-windows-beta` at the same commit,
and its name says beta. For a prerelease tag such as `v0.7.0-beta.1`, one draft prerelease holds every file. Built in 0170, the Mac app is
signed with Developer ID and the hardened runtime, notarised and stapled, with the `.dmg` notarised and stapled
too, when the repository has the six signing secrets: `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`,
`APPLE_SIGNING_IDENTITY`, `APPLE_API_ISSUER`, `APPLE_API_KEY` and `APPLE_API_KEY_P8`. Tauri signs and notarises
the app from them, and `scripts/build-mac.sh` notarises the `.dmg`; the workflow then checks both with `codesign`,
`spctl` and `stapler`. Without the secrets, as in a fork or a local build, the app is ad-hoc signed and not
notarised, and the release notes say how to open it. The app needs no entitlements, since `authopen` is a separate
system program that opens the raw disk and hands back the descriptor. To set the secrets, export the certificate
with its key as a `.p12` and run `base64 -i cert.p12 | gh secret set APPLE_CERTIFICATE`, then `gh secret set` for
the password, the identity's name, the API key's issuer and ID, and `gh secret set APPLE_API_KEY_P8 < AuthKey_<ID>.p8`. A release build downloads the firmware release from
GitHub: the local release folder a development build falls back to is behind `debug_assertions`, and only an
explicit `RAINBOS_RELEASE` points a release build elsewhere.

**The app updates itself**, built in 0171 with Tauri's updater plugin. At startup `src/flow/update.ts` asks for
`https://github.com/rainbos-ipod/rainbos-ipod-installer/releases/latest/download/latest.json`. GitHub serves that
from the Latest release, which is always the regular release, since betas are prereleases. When it names a newer
version, a notice under the header shows the version and its notes with Update and Later. Update downloads the
file, checks its signature against the public key in `tauri.conf.json` (`plugins.updater.pubkey`), installs it and
restarts the app; on Windows the `.msi` installs in passive mode and restarts the app itself. A failed check, with
no network, no manifest or GitHub unreachable, is only logged, and the app carries on. The notice never shows, and
Update does nothing, while an install, a restore or a music repair runs; it comes back when that finishes. `requireSignedVersion` is on, so an update's signature must name the version the
manifest announces, which stops a replayed older release.

The release workflow makes the update files when the repository has the `TAURI_SIGNING_PRIVATE_KEY` secret and its
password, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: each build script then turns on `bundle.createUpdaterArtifacts`,
and Tauri signs the Mac's `.app.tar.gz`, the AppImage and the `.msi`. For a regular tag, `node scripts/release.mjs
manifest` writes `latest.json` from their `.sig` files and the workflow attaches it to the release. Its
`platforms` are `darwin-aarch64` and `darwin-x86_64`, both the universal `.app.tar.gz`, and `linux-x86_64`, the
AppImage, all on the release, and `windows-x86_64`, the `.msi` on the Windows beta prerelease, so only Windows gets
a beta. Publish the beta prerelease along with the release: its files are private while it is a draft, and Windows
updates fail until it is published. A prerelease tag
publishes no manifest. Without the secret, as in a fork or a local build, there are no update files and no
manifest, and the app builds and runs the same.

The private key lives only in that secret and in the owner's safe keeping, never in the repository. Make a key pair
with `npx tauri signer generate -w ~/.tauri/rainbos-updater.key`, put the contents of the `.key.pub` file in
`plugins.updater.pubkey`, and run `gh secret set TAURI_SIGNING_PRIVATE_KEY < ~/.tauri/rainbos-updater.key` and
`gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. The build scripts refuse to sign while `pubkey` is not a real
public key. Every installed copy trusts only the public key it was built with. If the private key is lost, no
release can be signed for that key, and existing installs can no longer update: their owners must download the
next version by hand. To rotate the key, make a new pair, ship a release signed with the old key whose
`tauri.conf.json` holds the new public key, then change the secrets to the new key. Copies that skip that release
also have to update by hand.

## The one decision everything else follows from

The installer never edits what is on the player. It builds a complete patched firmware image on the Mac and
writes that over the player's firmware area.

That came from the product owner's observation that flashing the whole thing makes the previous contents
irrelevant. It is what removed three problems at once: no need to verify the layout of whatever the player
holds, no refusal over which `osos` the player runs, and no in-place surgery on a 21-year-old device while
growing an image and repairing its pointers. A build check came back on 2026-12-01 in a narrower form, keyed on
`aupd` rather than `osos`, for the reason given below.

Consequences worth stating out loud:

- Patch addresses belong to the copy we build, never to the player's copy, so nothing about the player's `osos`
  needs to be verified before it is replaced.
- The player must already be on the supported build, judged by its `aupd` being byte-identical to the stock
  binary's. `aupd` is not replaced like `osos` is: it is the only writer of the boot flash, and putting a
  different build's `aupd` on a player is untested. This was a "no wrong-build refusal" until 2026-12-01; see
  *What stops a write*.
- Installing an update whose image differs from the player's is the same operation as installing for the first
  time: rebuild from the stock binary, flash. A new core is never patched onto a patched image, and there is no
  migration. When the image the app would build is the one the player holds, which is the case when only
  extensions change, the firmware area is not touched: no backup, no build-write-reread and no write prompt, only
  the music volume step (decided by the product owner on 2026-12-06, ticket 0064). Restoring a backup is the same
  operation as an install, with the backup as the image.
- Anything in that firmware area that is not ours is destroyed, including the Rockbox chain loader found on the
  development device. That is a consent screen, not a mystery.
- The player's music is unaffected, because the music lives in other partitions. The 4G mono's firmware area is
  MBR entry 0, partition-relative offset 0, 80,262 sectors, about 39.2 MiB, and it holds no user content. On a
  player a Mac formatted, the same firmware is the `Apple_MDFW` partition of an Apple partition map.
- Building the image off the device removes patching from the write, not risk from it. The new `osos` overwrites
  the old one in place, so a write that stops part way leaves a player that will not boot. See *The write*.

## Who knows what

Four parts, and the boundary between them is the decision, not an implementation detail.

**The model entry** ships inside the app on the Mac and holds facts about the player: how to recognise this
model from the device, which firmware format its firmware area uses, where that area sits, the growth limit, the
screen, and a measured memory allowance. It holds no feature addresses. It holds no chip family. Each entry is a
TOML file in `src-tauri/crates/installer-core/models/`, and `model::all()` is the list of them compiled into the
app (ticket 0182). An entry also lists `map_block_sizes`, the block sizes of an Apple partition map its firmware
reads: 512 on the 4G mono, since 3.1.1 mounts nothing from a map of 2048-byte blocks (ticket 0195), and 512 on the
mini 2G, whose 1.4.1 does the same in rainbow-emu (ticket 0189). The Videos list their disk's own block size, 512 on
the 5G and 2048 on the 5.5G (ticket 0190). The 4G mono, the mini 2G (`ipod-mini-2g.toml`, ticket 0184), the 4G
Color (`ipod-4g-color.toml`, ticket 0186) the 3G (`ipod-3g.toml`, ticket 0187) and the two Videos
(`ipod-video-5g.toml` and `ipod-video-5-5g.toml`, ticket 0185) have entries. No code outside that list names an entry: the watcher, the app's commands, the command-line tool and the Windows
helper all work from the list, as *Identifying the player* describes.

An entry whose firmware repository has no release yet sets `unreleased = true`, as the mini 2G's does until
`rainbos-mini` publishes one, the 4G Color's until `rainbos-color` does, the 3G's
until `rainbos-3g` does, and the Videos' until `rainbos-video` does. `model::offered()` is the list less
those entries, and the app's commands, its watcher and the command-line tool use it, so a released app neither recognises nor lists such a model: its player
gets the same "can't run RainbOS yet" refusal as any other iPod. Setting `RAINBOS_UNRELEASED_MODELS` to anything
puts them back, for a developer trying a model with a local release (`RAINBOS_RELEASE`) or a test build. The Windows
helper's USB check and the tests use `model::all()`. Offering the model is then one line: delete `unreleased`.

**A feature** is written for exactly one model and carries its own addresses and its own code. Album Artists on
the 4G mono is one feature. If another model gets the same behaviour, that is a second feature with its own
addresses, which is the product owner's ruling and the reason nothing here is generalised across models. The
sixteen verified Album Artists sites live with the feature, so a feature we cannot locate is refused on its own
instead of corrupting a shared file.

**The firmware format** is code that understands one kind of firmware area: it parses the directory, places
images, recomputes lengths and checksums, and moves `aupd` when the layout requires it. It is what turns a stock
binary plus features into the intended image, and it knows nothing about features or devices. The 4G mono's
format, a `!ATA` directory at partition offset `0x4200` with 512-byte blocks and a 32-bit byte sum per image, is
shared by the PortalPlayer-era disk-mode models, which is how Rockbox's `ipodpatcher` serves all of them. Added
2026-12-01: the earlier three-part split left this code with no owner, because it is not data, it is not
byte-moving, and it is not a feature. The header's format version at `0x10a` places each image's data: version 3, the 4G mono's, 512
bytes after the image's directory offset behind a leading block, and version 2, the 3G's, at the offset itself, the
rule ipodpatcher's `fwoffset` follows (ticket 0187). The model entry doesn't repeat it.

**The injector** moves bytes: read, verify, write, reread. It knows neither models nor features.

A second PortalPlayer-era model is therefore expected to cost a model entry and its own features, with the
format and the injector unchanged. That is a design position until the second model measures it, which is
ticket 0019.

The raw disk access on macOS goes through `/usr/libexec/authopen`, which is already proven read-only in
[`tools/probe_firmware_partition.swift`](https://github.com/rainbos-ipod/rainbos-4g/blob/main/tools/probe_firmware_partition.swift) and needs no root and no
chmod.

On Linux the app finds the iPod in sysfs, as a whole disk under `/sys/block` whose USB device has Apple's vendor id,
and reads the music volume's mount point from `/proc/self/mountinfo`. It opens the raw disk directly when the
person may, as root or in the `disk` group, and otherwise through udisks' `OpenDevice`, which asks polkit and passes
back an open descriptor, so nothing runs as root. Unmounting and mounting the music volume around a write also go
through udisks. For tests, `RAINBOW_INSTALLER_SYSFS` names a tree read in place of `/sys`,
as `RAINBOW_INSTALLER_STATE` names the state folder, so a loop device can stand in for an iPod on a USB port. The
tree is believed only about loop devices, major number 7 in the real `/sys`, so it can't make a real disk pass for an
iPod.

On Windows, `\\.\PhysicalDriveN` opens only with administrator rights, and the installer runs without them. When
an open is refused, the installer starts a copy of itself through User Account Control with the paths to open;
the copy opens them as administrator, duplicates the handles into the installer with `DuplicateHandle`, writes
their values to a pipe it takes from the installer the same way, and exits. That is one prompt per open, as
`authopen` is on the Mac, and declining it leaves nothing open. The copy serves only a process running the same
program file, and opens only a disk whose USB identity belongs to a listed model or a volume on one, so another
program can't borrow its prompt to reach the system disk, and it writes no file by name. When the person approves
with another account's password, the copy runs as that account and can't reach the installer's process, so it
says to run the installer as administrator, which opens the disk directly. Before a write the music volume is opened the same way, locked with `FSCTL_LOCK_VOLUME` and
dismounted with `FSCTL_DISMOUNT_VOLUME`, and unlocked afterwards, so Windows mounts it again.

## Inputs

The person running the installer supplies the firmware for the supported build, and the installer checks its
content hash before doing anything else. Two forms are accepted: the plain firmware binary, and an Apple restore
image with that binary inside it, which the installer opens and reads without asking the person to dig anything
out. Anything else is refused with an explanation: an updater application, or a binary for another model.

This supersedes the position in ticket 0013,
which refused a restore image. Making someone unpack an archive on the path where a wrong choice damages a
player is friction the tool should absorb rather than hand over.

The installer doesn't distribute firmware or store it, but it tells a person who has no copy where to get one.
Apple still serves the restore images for these players at fixed links (checked 2026-12-05, see
[build identity](https://github.com/rainbos-ipod/rainbos-4g/blob/main/docs/research/retailos-build-identity.md#obtaining-stock-images-b)). Each model entry lists them under
`stock_downloads`, with a label naming the players each image is for and the SHA-256 of the image itself. The
screen that asks for the stock firmware shows those links, and a refusal of the wrong file repeats them. The person
downloads the image from Apple and chooses it. The installer then checks the firmware inside it against
`stock_sha256` as for any other file, so a link that someday serves something else is refused like any wrong
file. Nothing from Apple goes into a repository.

**The app asks for as little as it can.** Added 2026-12-06 in
ticket 0060. It looks in Downloads for a file named as one
of the attached player's model entry's restore images, allowing for the " (1)" a browser adds, and offers the first that passes the
check with one button. Otherwise it offers to open Apple's link, a file dialog, and dropping the file on the window.
A refusal names the file, says what it was, and names the restore images to look for. The file is judged against the
attached player's entry, which the watcher picked. The app remembers only the accepted file's path, one for each model, in `stock.json` for the 4G mono, as before
there were other models, and `stock-<model id>.json` for each other model, in its configuration folder, and checks the file again on every run; a moved
or changed file is asked for again. A file over 64 MiB is refused without being read, and the app opens only the
model entries' own links.

For the 4G mono the supported build is RetailOS 3.1.1, the last one Apple released, `BuildID 0x03118000`, and
the 4G mono's own update releases reached capacities through different updater files while shipping identical
firmware, so there is one build to support and not several.

## What the screens say

Ruled with the product owner on 2026-11-27 in
ticket 0017.

**How it looks was chosen by prototype on 2026-12-05.** A large 4G sits in the middle of a dark window, and its own
screen shows each step, a preview of each feature's menu item, and the progress of the write. Step dashes sit in
the header and features are a compact checklist beside the iPod. The product owner chose it over a wizard, a
one-page checklist and a conversation; the prototype is on branch `prototype/installer-ui`, and
ticket 0058 describes it.
The iPod is drawn in its model's look, from `src/ui/looks.ts` by the model entry's name: the 4G mono's white
front, 160 by 128 screen and labelled white click wheel is the default for any model without its own look
(ticket 0121). The 4G Color's look has a white front, a 220 by 176 colour screen drawn white with black text and
a blue highlight, and a white click wheel with grey labels (ticket 0186).
The 3G's look has a plain touch wheel and its four backlit buttons in a row above it (ticket 0187).

**A player we cannot make sense of gets named, not shrugged at.** The screen says what the player reported about
itself and lists every model with an entry, and offers to save what the installer found. A layout we have not seen on the
one player we have measured is the only way the second model ever gets supported, and the person holding the
player cannot help without being given something to hand over.

**Elevated access is asked for where it is needed.** Read access when a supported player is recognised, before
any backup. Write access on the confirmation screen, next to the description of what is about to change. Two
prompts is the cost of never holding a standing grant, and asking for both up front would separate consent from
the thing consented to.

**A feature set that does not fit is refused before anything is written**, naming the feature that could not go
in and saying that deselecting something is the remedy. Offering to show remaining space while choosing is the
better experience and cannot be honest until somebody measures what a feature costs, which is firmware work.

**The empty start explains itself.** With nothing attached the app says which players it supports, which
firmware build, and where the patches come from. `supportedModels` gives the name, build and Apple's links of
every model the app offers. Someone deciding whether to trust this reads it before plugging
anything in, and the supported models and their builds are answers worth giving early.

**A player with a backup on this Mac can be restored.** Added 2026-12-01. A recognised player, or one whose
interrupted write the intent record remembers, is offered its saved backup, with its own confirmation and its own
write prompt. A player on an earlier build is refused with the advice to update it with Apple's tools first.

## Identifying the player

Ask the player, using what is always there. The USB identity it enumerates with and the firmware area's own
directory, whose version field reads `0x500b` on 3.1.1, decide which model entry applies; `aupd` in that area
decides whether the player is on the supported build. The plain `SysInfo` file on the data volume states the
family number, model number, board name and build, and is read as supporting evidence when it is present. It is
not relied on, because a freshly restored or rebuilt drive may not have it. No family taxonomy sits in front of
any of this: the 4G mono's single build carries drivers for two PortalPlayer chips, so chip family predicts
nothing useful, and no decision here keys on it.

**How the app does it**, built in
ticket 0059. The app looks at the I/O Registry
once a second for an iPod in disk mode, Apple's vendor id with a product id in the iPods' `0x12xx` range and a
disk under it, so no one types a disk name. The watcher then looks the player up in the list of model entries
(ticket 0182): first the entries whose USB identity it has, in `recognise::by_usb`. A player whose USB identity no
entry has is refused there, without opening its disk, and named by `recognise::ipod_model` from its product id.
Otherwise the app opens the whole disk read-only through `authopen`, which is the one password prompt, and reads
its first 32 KiB, the partition table, then the firmware area where each of those entries places it, until one
matches. `recognise::by_firmware`
then picks the first of them whose directory version and `aupd` hash the area holds, which tells apart entries
that share a USB identity; when none does, the player is refused with the first entry's refusal and keeps that
entry, so a saved copy can still go back. The player is reported by its entry's name, and the app's commands
look the entry up from the report by that name (`watch::Report::entry`). The command-line tool picks the same
way: by USB identity for `--disk`, every entry for `--file`, then by the firmware directory of the area, backup
or image it works on. The partition table must hold the
firmware area in the entry's MBR entry, and the FAT32 music volume is found wherever the table starts it, as long
as it lies after the firmware area, rather than assumed at the stock offset.

**A Mac-formatted player** (ticket 0195) has an Apple partition map in place of the MBR: sector 0 starts `ER` and
gives the map's block size, and each block after it holds one `PM` entry with a partition's type, first block and
length in blocks, big-endian. `injector::disk::apple_map` reads it, and `recognise::disk_layout` takes the firmware
area from its one `Apple_MDFW` partition and the music volume from its one `Apple_HFS` partition, which must lie
after the firmware area. It refuses, with the reason, a block size the entry's `map_block_sizes` doesn't list, a map
with no `Apple_MDFW` or `Apple_HFS` partition or more than one, and a map holding any type but those two,
`Apple_partition_map` and `Apple_Free`. The watcher then reads the volume's header, 1,024 bytes into it, through
whole blocks of the entry's sector size, since a raw disk of 2048-byte blocks refuses a read that starts mid-block, and
refuses an HFSX volume, which tells names apart by case, and anything that isn't HFS+. Inside `Apple_MDFW` the
firmware is the same as under an MBR, so recognition goes on as above. The watcher, the command line and each
system's `open_firmware` use the same parser (`recognise::firmware_partition` for the opens). A refusal of the map or
the volume keeps its reason and says it is formatted for a Mac, with what to do on this system: restore it in
Finder or iTunes on a Mac, restore it formatted for Windows on Linux, and restore it in iTunes or Apple Devices on
Windows.

**macOS and Linux install on a Mac-formatted player; Windows doesn't** (tickets 0197 and 0198). macOS mounts its
HFS+ music volume read-write, and every file the installer writes there goes through the same code as on FAT.
Windows refuses it in `recognise::installable`, with the reason and what to do: "it is formatted for a Mac, and
Windows can't write its HFS+ music volume; install from a Mac, or" the Windows advice. Its `open_firmware` refuses
to open one for writing, so no install, restore or recovery reaches it there. On Windows every other refusal of a
disk whose sector 0 starts `ER`, firmware that isn't the supported build or an area past the end of the disk, keeps
its reason and gives the same advice (`recognise::on_a_mac`), since the format would stop an install anyway. On
macOS and Linux such a refusal says only what is wrong, as for any player. Windows waits for a userspace HFS+
writer (ticket 0199). The research is `rainbos-4g`'s `docs/research/hfs-formatted-players.md`.

None of this names a model: an entry that lists a block size in `map_block_sizes` gets it. The mini 2G does (ticket
0189), so a Mac-formatted mini installs on macOS and Linux and Windows refuses it in the same words as a 4G mono. Its
`Apple_MDFW` partition is 32 MiB on a MacPod as Pixo Plus reads one (unchecked), against 41,094,144 bytes on a
WinPod; `aupd` moved to `0x34F600` ends 4.3 MiB in, so the core's layout fits either. `tests/mini_2g.rs` builds a
Mac-formatted mini from Apple's restore image and installs, updates and restores on it through the HFS+ writer and,
on a Mac, through `diskutil` on an attached image; those tests need `RAINBOW_MINI_2G_STOCK` (see the file's
comment).

**The music volume on Linux** (ticket 0198). The kernel's `hfsplus` driver mounts a volume read-write only when its
header has the cleanly-unmounted bit and lacks the software-lock and journaled bits; `force` overrides the lock and
the journal, never an unclean volume. It never reads or writes the journal: with `force` it writes in place and
sets `lastMountedVersion` to `H+Lx`. macOS, mounting a journaled volume whose `lastMountedVersion` isn't `HFSJ`,
resets the journal instead of replaying it (`hfs_late_journal_init` in Apple's `hfs` sources), so a stale journal
can't undo what Linux wrote, but the transactions in a journal that wasn't empty would be lost. Forcing is therefore
safe exactly when the journal is empty, and the installer forces only then, without asking: the person asked to
install, and the player's own software writes its journaled volume in place in the same way every time it runs
(the research above). `hfs_volume::linux_mount` judges the volume from its header and, for a journaled one, the
journal info block and the journal header's `start` and `end`, in either byte order: as it is, with `force`, or
refused. The watcher runs it on Linux (`recognise::volume_on`) after the HFSX check, unless one of the disk's volumes is
mounted read-write when the header has been read: Linux writes that volume already, and `hfsplus` clears the
cleanly-unmounted bit on the disk for as long as it has it mounted read-write, so the header would wrongly say it
wasn't ejected cleanly. Otherwise it refuses, with the reason and
what to do, a volume that wasn't ejected cleanly ("eject it from a Mac, or check it with fsck.hfsplus"), one marked
locked, one whose journal holds changes ("eject it from a Mac and plug it in again"), one whose journal is on
another disk, and one whose journal it can't read or doesn't recognise. `LinuxDisk::volume` reads the mount's
options from `/proc/self/mountinfo`, where a mount `hfsplus` made read-only by itself says `ro` only in the
filesystem's options. When the music volume is mounted read-only it judges the volume again, through a read-only
open of the disk, and for an empty journal unmounts it and mounts it again through udisks with `force`, which
udisks allows for `hfsplus`; any other read-only mount is refused with the reason before anything is written to
the volume. The volume stays mounted read-write after the install, so the person ejects it as usual. Opening
the firmware area is not judged, so a restore or a recovery writes the firmware back whatever the volume's state and
reports a volume it couldn't tidy as it does any other. The command line's `identify` doesn't judge the volume.

**The userspace HFS+ writer** (ticket 0199). Everything that reads or writes the music volume, `volume`, `music`,
`on_player`, `recover`, the album art and the command line's `covers`, takes a `player_volume::Volume`: a mounted
folder (`Path`) or `player_volume::hfs::Hfs`, an HFS+ partition the installer opens itself over the raw disk.
`install::Disk::open_volume` gives the one to use; by default it is the folder `volume` gives, and on Windows an
Apple-partitioned disk gets `Hfs` over its `Apple_HFS` partition (`hfs::partition`). The MIT crate `fs-mac` 0.2.6
reads and edits the volume. On its own it writes its whole catalog, bitmap and volume header back in place, never
marks the volume as being written, and keeps the journal empty without using it, so a pulled cable during a write
leaves a volume `fsck_hfs` finds damaged at about half the cuts and one that has lost or mixed files at about a
third. `Hfs` makes each step fs-mac takes one commit: a file's data goes to blocks the disk records as free, then
the metadata fs-mac writes is held in memory, cut down to the sectors that change, and written through the
volume's own journal as an HFS+ transaction, synced before and after the journal header says it is there, with
`lastMountedVersion` set to `HFSJ` so macOS replays it. A volume with no journal gets a redo file in the state
folder instead, named for the volume's creation date and size, synced before anything goes in place; the header is
marked not cleanly unmounted first and written last. Opening the volume again replays the journal, or the redo file,
before anything else, and refuses a dirty journal another system has mounted the volume over. A step never both
frees blocks and takes new ones, so a file's new data never lands on blocks the volume on the disk still gives
another file, and a write that replaces a file is a delete and a create, two commits, under the `.tmp` name. Windows
still refuses a Mac-formatted player until the remaining Windows steps in ticket 0199's resolution are done.

Whatever the table, the firmware area is then judged against two hashes in the model entry, `stock_osos_sha256` and `stock_aupd_sha256`, so recognising a player needs
no stock binary: the directory version and `aupd` decide the build, as above; an `osos` that is Apple's means no
RainbOS; and Rockbox's loader is found as the command line finds it. The name comes from the iTunesDB's master
playlist, which is the name Finder shows, with the volume label as the fallback; the version from `SysInfo`, or
from the build the area proved when `SysInfo` is missing; the capacity from `diskutil`. The player's device id
is given on first contact and kept in `devices.json` in the state directory, keyed by a hash of the USB serial
number, never the number itself. Nothing in this path can write: the descriptor is read-only and the partition
window the area is read through refuses writes.

## The write

1. Read the player's whole firmware area into a file on the Mac. That read is also the backup.
2. Patch the supplied stock binary into a complete intended image on the Mac, recomputing lengths and byte sums.
3. Show the features about to be written and get one explicit confirmation.
4. Write an intent record on the Mac.
5. Write the differing ranges, image bodies first and the single directory sector last.
6. Reread and compare. Clear the intent record.

Only the image area is expected to differ, at most about 4.6 MiB of the 39.2 MiB, so a write moves far less than
the partition size. The ordering comes from [write and recovery](https://github.com/rainbos-ipod/rainbos-4g/blob/main/docs/research/write-and-recovery-path.md).

**It is not atomic, and the documents used to say it was.** There is no free run of 3.4 MiB in the firmware area
to stage a new `osos` beside the old one, so the new body overwrites the old one at the same directory offset.
From the first range written until the last, the player holds neither image whole and will not boot. Writing the
directory sector last still matters, because it keeps the directory's length and checksum from describing a body
that is not fully on disk, but it is ordering, not a commit. A write can be cancelled before it starts and not
after. The recovery for an interrupted write is restoring the backup, below.

**Where `aupd` goes depends on the core's size.** A stock image has 236 bytes between the end of `osos` and
`aupd` (first given as 748, which counted `aupd`'s own 512-byte leading block as free; corrected 2026-12-03 in ticket 0032), so `aupd` can stay where it is only if the core grows `osos` by no more than that. Extensions do not count,
because they load into the heap. Past it, the likely direction
is to move `aupd`, keeping its bytes and changing its directory offset, to `0x367800`, where the Rockbox loader on
the development player put it. That boots, and leaves about 49 KiB (49,900 bytes over stock `osos`) of growth before the device-owned region that
follows. Growth beyond that runs into the choices in [the size ceiling](https://github.com/rainbos-ipod/rainbos-4g/blob/main/docs/research/osos-size-ceiling.md). Which of
these is needed waits on how large the core turns out, which
[the firmware spec](https://github.com/rainbos-ipod/rainbos-4g/blob/main/docs/specs/rainbos-4g-firmware.md) keeps deliberately thin.

The firmware format implements that rule, as built in
ticket 0032. It starts from the
area read off the player and takes both directory entries from the stock binary, with `osos`'s length and byte sum
recomputed, except each entry's `id` and last word, which stay as the player has them because 3.1.1 rewrites them
after a fresh image's first boot, apparently once `aupd` has run. `aupd` stays where the player has it while `osos`
ends before it, moves with its leading block to
`0x367800` when `osos` does not, and the build is refused when `osos` would reach even that. Bytes the player's
directory gave to its images and the new directory does not are zeroed, and every other byte, the header and the
device-owned tail included, is written back as read. On the development player, stock 3.1.1 with no patches
therefore changes 50,688 bytes: the Rockbox loader's end of `osos` and the directory sector. `aupd` stays at
`0x367800`. Both layouts and the move between them were tested on the player the same day: Apple's layout and the
moved one boot, and the running firmware wrote nothing after `aupd` in either.

**How the app does it**, built in ticket 0062. Install on the
review step runs `installer-core`'s `install::run`, which the command line's own pieces make up: it opens the
firmware area for writing, the one write prompt, after unmounting the disk, as below; saves the backup in the backup store,
`backups/<device id>/<time>.bin` in the state directory, read twice and read back after saving, then loads it again
to check its hash; builds from Apple's file, the backup and the release's core; and writes with the intent record
set and rereads. Then it closes the disk, mounts the music volume again and writes RainbOS's files. A build that
doesn't fit or a refused write stops before the first byte lands and says why; a write that stops part way leaves
the intent record for the restore. The intent record's target is the player's device id. The command line's
`restore --backup` accepts a backup from the store as it is.

**Unmounting on a Mac** (ticket 0197). macOS opens a disk for writing only while none of its volumes is mounted, and
`diskutil unmountDisk` fails while a program holds one. Spotlight reads a volume soon after it mounts, HFS+ or FAT,
and holds it while it does. So `platform::macos::open_firmware` tries `unmountDisk` up to ten times, two seconds
apart, while diskutil says a volume is busy or a program dissented, as iPod5.5Firm tries five times. If it is
still held it mounts the disk again and refuses, naming the program from diskutil's dissent: "Spotlight is still
reading its music volume, so macOS couldn't unmount it to write (tried for 18 seconds); wait a minute and try
again", or "Music is using its music volume ... quit Music or close its files on the iPod, and try again". It also
refuses when diskutil reports success and `diskutil list` still shows a mount point. Nothing is opened for writing
until the disk is unmounted, so a mounted volume is never written through the raw disk. The parsing and the retry
are `platform::ioreg::busy_in` and `unmount_while_busy`, tested on every system.

**RainbOS's files on the music volume.** Everything RainbOS writes there is under `RainbOS/`: the extensions in
`RainbOS/ext/`, `RainbOS/version.txt` with the release's version, and `RainbOS/art/covers.bin` when Album Art is
chosen. Every install makes `RainbOS/art/`, with Album Art chosen or not: the player's Album Art lists that folder to
learn whether `covers.bin` is there, and on HFS+, unlike FAT, a folder that isn't there won't list, so Album Art
couldn't make `covers.bin` from nothing (ticket 0197). Each file is written as its real name with `.tmp` added,
synced, and renamed into place, so a pulled cable
never leaves half a file under its real name; the loader loads only names ending in `.rbx`, so it never loads a
temporary file. Each install first deletes any `.tmp` file under `RainbOS/`, then copies the chosen extensions the
volume lacks or holds an older version of, and those the request's `update` names, and deletes any other `.rbx` in
`RainbOS/ext/`, so the folder holds exactly what was chosen. An unchanged extension's file is left as it is. This follows RepriseOS
v0.5.0, which cleans up abandoned uploads on the next transfer and keeps its firmware files in one folder.
Each install also records in `RainbOS/offered.txt` every extension a release has offered, so an update ticks
installed extensions and ones new in its release, and leaves off one the person removed. The extensions' saved
settings, the `.set` files in `RainbOS/`, are never deleted, so an extension added back finds them.

**Updating** (ticket 0064). The watcher keeps the SHA-256 of the `osos` it read, and the app keeps it current after
an install or a restore. `install::writes_firmware` compares it with the `osos` the release's core builds from
Apple's file (`build::osos`, which depends on nothing read from the player). The rest of the area follows from
`osos`, since recognition has already checked `aupd` and the directory, and Rockbox's loader lives in `osos`. When
they match, the install goes straight to the volume, and the review says the iPod's software stays as it is. Any
other case, a different core, a player on Apple's software, one restored, or one with Rockbox's loader, takes the
full path. `readInstalled` reads the volume (`installer-core::on_player`): the extensions in `RainbOS/ext`, the
offer record, each extension's refusal from `RainbOS/load.txt` and its memory from `RainbOS/heap.txt` (the core's
formats from tickets 0100 and 0098), and the newest crash reports in `RainbOS/crashes/`. The features step shows
them, so a person can see why an extension didn't load.

**The music library's sizes** (ticket 0139). 3.1.1 reads a song's file only as far as the size `iTunesDB` records
for it (`mhit +0x24`), so a file that grew after the database was written, as when a tool writes lyrics into it and
a later Finder sync keeps the old sizes, stops early or is skipped. When a player is recognised and gets past the
refusals, the flow calls `checkMusic`, which `installer-core::music` answers by reading the database through
`album-art`'s `itunesdb` reader and comparing each track's size with its file's. It also counts tracks whose file is
missing and files under `iPod_Control/Music` that no track points to, and says whether the database is version
`0x75`, which Finder's sync writes, and newer than `RainbOS/version.txt`. A notice under the header appears only when
something is out of step, and offers Repair when sizes differ. `repairMusic` saves the database as it was to
`backups/<device id>/iTunesDB-<time>` in the state directory, with the same sidecar as a firmware backup, sets each
size to its file's, and writes the database under a temporary name and renames it. Nothing else in the database
changes, a database whose sizes match is not written, and missing and unlisted files are reported, never changed.
The notice suggests turning off Finder's automatic sync when Finder wrote the database after RainbOS was installed.
A failed check leaves no notice and never holds up an install, and an install waits while a repair runs.

Every change an update makes is shown where the person makes it and again before they confirm (ticket 0120). On
the features step an installed extension is tagged Installed, an unticked one Remove with its name struck through,
and a newly ticked one Add, and one to be removed leaves the preview's menus. The review step lists the iPod's
software (installed, updated, or staying as it is), then what is added, removed and kept. The main button says
Install on a first install, Update when anything changes, names what it removes when removing is all it does, and
is disabled with "No changes" when nothing would change. Kept Album Art counts as a change, since its art is made
again from the music on the player. Removing keeps an extension's settings, and the screens say so.

**Extension versions** (ticket 0122). Each `extension.json` has a `version`, `major.minor`, and `build_ext.py`
puts it in an 8-byte trailer after the `.rbx`'s image (magic `RBXV`, two 16-bit numbers), which the header doesn't
count, so loaders and files from before it still work together. `installer-core::release` reads the version from
each container (`release::container_version`) and refuses a release whose `.json` gives another. `readInstalled`
adds each installed extension's version, read from its `.rbx` on the mounted volume with no password; a file with
no trailer has none, which is older than any. The flow compares them (`compareVersions` in `src/flow/installer.ts`):
a newer one in the release is tagged Update in its own colour, listed as updated on review, makes the button
Update, and is named in the progress step that copies extensions and on the done step. A newer one on the player,
as after a developer copied a test build, is tagged Newer and kept, with a choice under the list, off by default,
to replace it with the release's. The request's `update` names both kinds. No version number is shown. The core
keeps its own comparison, the `osos` hash. `rainbos-4g`'s `tools/release.py` refuses a release where an
extension's `.rbx` changed and its version didn't; its README says where that record lives.

## Where patches come from, and what the user is shown

Rules from ticket 0018.

A patch is defined in [the firmware repository](https://github.com/rainbos-ipod/rainbos-4g), where the work that finds it happens, and it
carries its own name and description. This application holds no separate catalogue of features, so there is
nothing here that can disagree with what ships. Patches arrive as files the application reads rather than data
baked into the binary: by default a released patch set, with a locally chosen directory as the override used
during development.

Each patch names the build it was written against, and one build only. A supplied binary that is not that build
means the patch does not apply, said in words someone can act on rather than as two hashes.

Before writing, the user sees the features they selected, named in feature words, and nothing else. No addresses,
no function names, no byte dumps: nobody at that screen can review material like that, and the only people who
can are the ones who wrote it. What actually went in is recorded afterwards in the report, which is where a later
fault gets placed.

**A patch set is a core and extensions.** Decided 2026-12-02 in
ticket 0029 and specified in
[the firmware spec](https://github.com/rainbos-ipod/rainbos-4g/blob/main/docs/specs/rainbos-4g-firmware.md). The core is flashed into the image and always written whole:
every bug fix, the extension loader, the hook framework and the safe-boot check. Bug fixes are therefore not
selectable, and the selection screen shows the core as included rather than as a choice. Everything else is an
extension, a file the application copies to the player's data volume or removes from it, with no privileges, no
backup and no firmware write. The firmware write described above happens only when the core changes.

Extensions are individually selectable, because trying one feature should cost one selection. Where two depend on
each other or conflict, that relationship is written in the extension or patch itself, and where it rules one out
the interface says so and why. An extension may depend on the core, and cannot switch a fix off. Extensions the
person wrote or got from someone else are installed the same way, at their own risk, with their origin shown.

**Some extensions need data the installer makes.** Album art is the first: the 4G mono's firmware shows no
artwork, so the installer takes each album's picture from the thumbnails iOpenPod writes into
`iPod_Control/Artwork` (its F1060 layout, 320 x 320 RGB565), or, when none of the album's songs has one, from the
pictures embedded in its music files (ticket 0157), and writes
`RainbOS\art\covers.bin` to the data volume, 48 x 48 pictures already in the screen's format, and the album-art
extension only reads and blits them. The conversion is the `album-art` crate, run as `rainbow-installer covers`;
the file follows the library only when the installer runs, so it is rewritten on every run with the extension
selected. Once the new file is in place the installer deletes `RainbOS/art/covers.new` and `RainbOS/art/update.tmp`,
what the player's Update Album Art leaves when a run stops part way, since both are older than the new file and a
whole `covers.new` would replace it at the player's next open (ticket 0154). Reading the music files is most of its time, so the converter reports the albums it has read of how
many, and the app shows that count on the iPod and in the caption, as the command line prints it; the done step
says how many albums got art and how many have no picture (ticket 0110). Added 2026-12-05 in
ticket 0079, on the findings of
[ticket 0050](https://github.com/rainbos-ipod/rainbos-4g/blob/main/docs/research/album-art-on-the-4g-mono.md).

**The builder detects overlapping writes itself.** Two features that write any of the same bytes cannot both be
built, whether or not either declares a conflict, and the selection screen treats that exactly like a declared
conflict. Space that features claim for added code or data is allocated by the builder rather than fixed by each
feature, so two features cannot be written to land in the same place. A declared relationship records intent; the
overlap check is what keeps an undeclared one from producing a corrupt image. Added 2026-12-01, superseding
"until a relationship is declared, any subset is allowed".

**Every write states what it expects to find**, after RepriseOS: a core patch is checked at build time, an
extension's hook when the loader applies it, so a write aimed at the wrong bytes is refused rather than landing.
How a hook records it is settled with the extension container in
ticket 0035.

**The core arrives as a patch file**, settled 2026-12-03 in
ticket 0032. It is JSON that
`rainbos-4g`'s build emits, with a format version, a name, a description, the SHA-256 of the stock binary it was
written against, and a list of writes. Each write names the image (`osos` only), an image offset, and its data in
hex. It states what it expects either as `expect_sha256`, the SHA-256 of the stock bytes it replaces, or as
`"expect": "new"` for bytes past the end of the stock image, which grow it. A hash keeps Apple's bytes out of the
file. When it does not match, the builder shows the bytes it found in the person's own stock binary. The parser is
[`patch.rs`](../src-tauri/crates/installer-core/src/patch.rs). Only the core writes into the image today, and it
is linked at a fixed address, so the builder refuses overlapping writes but does not yet allocate space between
features. That waits for a second patch that writes into the image.

**A release is a folder**, settled 2026-12-06 in
ticket 0061. `rainbos-4g`'s
`tools/release.py` builds the core and every extension and writes `release.json` (format, version, and the core's
card: "RainbOS" and one line for the person), `rainbos-core.json`, and in `extensions/` each container
`<name>.rbx` beside its `extension.json`, saved as `<name>.json`. That manifest carries what the selection screen
shows: `display_name`, `description`, `where` on the iPod, and optionally the `menu_item` it adds to Music or
Settings (`menu`, `after`, `label`) for the preview to draw, `developer: true` to keep it off the screen, as hello
is, and the `conflicts` it declares. [`release.rs`](../src-tauri/crates/installer-core/src/release.rs) reads it,
checks each container's header against its manifest, and adds a conflict both ways for a declared one and for two
containers that hook one site, which the core's loader would refuse. Writes an extension makes through
`patch_word` at run time are not in the container, so only a declared conflict covers them. The app reads
`RAINBOS_RELEASE`, or in a development build `build/release` in the attached model's firmware repository beside this
one, `../rainbos-4g/build/release` for the 4G mono. `release.py` writes the release's manifest,
`<firmware repository>-manifest.json`, into the folder too; a folder whose manifest names another model than the
attached player's is refused, naming both, and a folder without one is read as before (ticket 0183).

**The app downloads a release from GitHub**, settled 2026-12-08 in
ticket 0146 on the decisions of
ticket 0130. This
answers the two questions ticket 0018 left open: where a release comes from, and how a download is checked before
it is trusted. [`download.rs`](../src-tauri/crates/installer-core/src/download.rs) reads two inputs:

- The newest published firmware release of the attached model's firmware repository, which its model entry names in
  `firmware_repository`, from GitHub's `repos/<owner>/<firmware repository>/releases/latest` (ticket 0183). The 4G
  mono's is `rainbos-4g`, so it reads `repos/<owner>/rainbos-4g/releases/latest` as every app before did. Each
  firmware repository has its own versions and tags. The release's asset `<firmware repository>-manifest.json`, as
  rainbos-tools' `models.py` names it, `rainbos-4g-manifest.json` for the 4G mono, schema 1, is described in
  `rainbos-4g`'s `docs/release-manifest.md`: the version, the extension API the core provides, the oldest app that
  can install it, the model id it is for (`compatibility.target`), the SHA-256 of the Apple firmware it is built against, the core's card, and the core's patch
  `rainbos-core.json` with its size and SHA-256. A release carries no extensions.
- The extensions catalog, format 1, from
  `raw.githubusercontent.com/<owner>/rainbos-extensions/catalog/catalog.json`, described in `rainbos-extensions`'
  `catalog/README.md`: each extension's card, version, the model ids it is for (`models`), and for each model its
  container's link, size and SHA-256 and the API it needs (`files`). An entry's own `min_api`, `url`, `sha256` and
  `size` are the 4G mono's container, as before `files`; entries not for the 4G mono are in `other_extensions`.

The app refuses a manifest schema or catalog format it doesn't know, a release whose `minimum_installer_version` is
newer than the app (the workspace version, 0.5.0 now), a release whose manifest names another model, and a release
built for other Apple firmware than the model entry's, before downloading anything else. The refusal of another
model's release names both, such as "RainbOS 0.1.0 from github.com/rainbos-ipod/rainbos-made-up is for the iPod 4th
generation (mono), not the Made-up iPod", with the model id in place of a name the app has no entry for. A manifest
with no `compatibility.target` counts as the 4G mono's; every release so far names `ipod-4g-mono`. It never offers an entry without a readable `models` list, and logs it;
the rest of the catalog and the core still install. It offers only the catalog's extensions whose `models` holds the
attached player's model id (the model entry's `id`, such as `ipod-4g-mono`) and whose `min_api` the release's API
supports, the same major and a minor no newer, and hides `developer` ones. Apps from before `models` ignore it, and
every entry then was for the 4G mono (ticket 0225). It reads `extensions` and `other_extensions` alike and takes the
attached model's file from `files`; an entry without `files` has only the 4G mono's, its own fields, and an entry
with no file for the model is not offered (ticket 0227). Apps from before `files` read only `extensions` and each
entry's own fields, so they get the 4G mono's containers as before. It downloads the core's patch and
every offered container, since they are a few kilobytes each and the selection screen needs their hook sites to
find conflicts; a catalog id must be a plain extension name and every link must be a release download of the
catalog's own repository. Each file must have the listed size and SHA-256, and each container the catalog's id and
version. Only when every file checks are the new ones kept, named by their SHA-256, in `downloads/` in the app's
folder in Application Support, so a refusal keeps nothing and writes nothing to the player. A kept file is checked
again before it is used, so a second install downloads only the manifest and the catalog. No network, a refused
file, a manifest or catalog that can't be read, and a release that needs a newer app each stop the app on the
Connect step with words for the person and Try again.

The owner is the `rainbos-ipod` GitHub organisation, in `download::OWNER`, and `RAINBOS_GITHUB_OWNER` overrides it.
The app keeps the release it showed, with the model it is for, and installs from that one on a player of that
model; a player of another model gets its own model's release read afresh. `RAINBOS_RELEASE` still names a local
release folder; `RAINBOS_RELEASE=github` downloads in a development build, which otherwise reads `build/release` in
the model's firmware repository beside this one when it is there. Versions of extensions are compared with what is on the player as
before (ticket 0122). Old downloads are never deleted yet.

Decided for more models in ticket 0181, and built in 0225, 0227 and 0183:
- Each model's firmware has its own repository, with its own versions and tags: `rainbos-mini`, `rainbos-color`,
  `rainbos-video` and `rainbos-3g`. `rainbos-4g` is unchanged, and the model entry names its repository in
  `firmware_repository`. Apps from before 0183 read only `rainbos-4g`, and refuse its releases on any other player
  by USB identity before they ask, so a new model's repository never reaches them.
- The app offers an extension only when that model's release provides the API it needs, by the `models` list and
  each model's file in `files` described above.
- One extension tag builds one container per listed model. The 4G mono's keeps the name `<id>.rbx` and its link, so
  older apps still find it. Other models' containers are `<id>-<model>.rbx`, and the catalog lists each model's file.

## The Video's layout

Ticket 0185, from [the Video's builds and firmware layout](https://github.com/rainbos-ipod/rainbos-4g/blob/main/docs/research/video-firmware-layout.md).
The Video has two entries, `ipod-video-5g` (Apple's families 13 and 20) and `ipod-video-5-5g` (family 25). They
share the USB identity `05ac:1209` and directory version `0xb012`, so the firmware area decides between them, as
for any entries sharing a USB identity: each entry reads the area where its own layout places it, and only one
finds its `aupd`.

- **Sector size.** An entry's `sector_size`, 512 unless it says, is the device's block size: the MBR counts in it,
  each image's data starts one such sector after its directory offset, the directory's held-back write is the
  device sector holding it, and every write covers whole device sectors. The 5.5G's is 2048. `recognise` turns
  the MBR's entries into 512-byte sectors, so `DiskLayout` and every system's `open_firmware` stay in 512-byte
  units. On macOS and Linux, opening the firmware area refuses a disk whose system-reported block size is not the
  entry's; Windows does not ask yet.
- **Images.** A Video's directory holds `osos`, `rsrc`, `aupd`, and on a player that has slept, `hibe`, its
  hibernation image. The format accepts `rsrc` only between `osos` and `aupd` and `hibe` only after `aupd`.
- **What moves.** The image that follows `osos` moves when `osos` grows into it: `aupd` on the 4G mono, `rsrc` on
  the Video. The Video's entries name its new place `moved_offset`, `0x4d44800`, past a 64 MiB hibernation image.
  The move keeps `rsrc`'s whole entry from Apple's binary apart from its offset, `id` and `load_addr`, and leaves
  `aupd`, `hibe` and their entries as the player has them. It is refused, before anything is written, when `rsrc`
  would land on any image the directory holds, or `osos` would reach one.
- **Mac-formatted** (ticket 0190). A Video restored on a Mac has an Apple partition map in its disk's own blocks:
  `map_block_sizes` is `[512]` on the 5G and `[2048]` on the 5.5G, whose map counts each partition's start and
  length in 2048-byte blocks, as iPod5.5Firm read one on a Mac-formatted 5.5G. `Apple_MDFW` holds the same firmware
  as MBR entry 0, and its offsets count from the partition's start, so the layout above applies unchanged. A 5.5G's
  map is refused by the 5G's entry for its block size, and the 5.5G's entry picks it. As for the 4G mono, macOS and
  Linux install on it and Windows refuses it with the same words. Its `Apple_MDFW` must reach `0x5244a00` (5G) or
  `0x5245800` (5.5G) for the moved `rsrc`; a smaller one is refused before anything is written. How big a
  Mac-restored Video's `Apple_MDFW` is needs a player.
- **Not yet offered.** Both entries are `unreleased` until rainbos-video publishes a release. Removing the line
  from both TOML files offers the Video.

## What stops a write, with no override

- The attached player does not identify as a model we have an entry for.
- The player is not on the supported build: its `aupd` is not byte-identical to the one in the supported stock
  binary, wherever the directory places it; the development player's is relocated and identical. The screen tells the person to update it with Apple's tools first.
- The supplied binary's hash is not the supported build.
- The selected features write overlapping bytes, or do not fit.
- The firmware area cannot be read cleanly, or the device cannot be opened for writing.
- The player is formatted for a Mac, and the installer runs on Windows.
- On Linux, the player's HFS+ music volume would mount read-only: it wasn't ejected cleanly, it is marked locked, or
  it is journaled and its journal isn't empty, isn't on the volume or can't be read.
- On a Mac, a program such as Spotlight still holds the music volume after unmounting has been tried for 18 seconds.
- The backup just taken does not read back as written. A backup that can't be trusted is worse than no
  backup, and this is the cheapest guarantee available.
- For a restore: the backup on the Mac no longer hashes to what was recorded when it was taken.

## Consent, not refusal

A Rockbox chain loader in the area we are about to overwrite. We know exactly what is there and what removing
it costs, so the screen says so and asks, rather than refusing. v1 refuses to write until that consent is
given, which is the position reached in
ticket 0008.

The app asks on the Connect step, confirmed in
ticket 0059 over the prototype, which refused: the
iPod's screen says Rockbox, the caption says what replacing the loader costs, and the person chooses Replace
Rockbox's loader or Try another iPod. The install request carries `removeRockbox`, which is the command line's
`--remove-rockbox`.

## Warnings only

Battery level. A Mac cannot read the level of an iPod sitting in disk mode, so v1 shows a warning in the app
instead of pretending to check. Disk capacity and drive type are not checked at all; the development device
runs an iFlash SD adapter in place of its original microdrive and that changes nothing about a firmware write.

## Recovery, and what we do not promise

Backups go to `~/Library/Application Support/` under our installer's name, keyed by a device id we generate on
first contact rather than by the player's serial number, and they are kept, each with the hash it had when it
was taken. The intent record makes an interrupted write recognisable at the next launch.

**Writing our backup back to the player is in v1.** Changed on 2026-12-01 from "a later feature". The reason is
that the write is not atomic and Apple's restore, the only other recovery, is unverified on a current Mac. Disk
mode lives in the boot flash rather than in the firmware area, so a player whose firmware area is half written is
expected to still reach it (Menu+Select to reset, then Select+Play at the logo), and the installer then writes
the backup with the same injector, the same ordering and the same reread as any write. The intent record points
at the matching backup. This is the same recovery every iPod with broken firmware has always used, so the
project does not test it by interrupting writes on purpose.

**How the app recovers**, built in
ticket 0063. `installer-core`'s `recover` module
does it. `findUnfinished` answers only when the intent record's target is the attached player's device id, so
another player is never offered that backup; when the write began is the record's modification time. Because a
half-written firmware area can read as an earlier build or an unexpected layout, the flow asks `findUnfinished`
before showing any refusal other than an unsupported model or an unreadable disk, and before the Rockbox question.
The Unfinished screen's button asks for confirmation, and `restoreBackup` then writes back the backup the intent
record names, which is the one taken just before the write began, after checking it against its sidecar and the
hash in the intent record. The write goes through `ops::restore` with the intent record set, so a restore that
stops part way is offered again. It then mounts the music volume and deletes the `.tmp` files under `RainbOS/`, as
RepriseOS v0.5.0 cleans up abandoned uploads; the extensions are left alone, since the install copies them only
after the firmware write. The player is then reported as the backup has it.

**Putting back any saved copy**, built in
ticket 0152. `findBackups` lists the
player's copies in its own backup folder, newest first, with when each was taken and what it holds (Apple's
software, Apple's with Rockbox's loader, or RainbOS), or why it can't go back, as `recover::saved` reads them. The
flow asks for them once the player is read, and again after an install, and offers Put back a saved copy on a
refusal (so a player in disk mode that no longer starts), the Rockbox question, Apple's software, Features and Done.
The person picks a copy, the newest of Apple's chosen first, and whether to remove the `RainbOS/` folder from the
music volume too; the music is never touched. `restoreBackup` with the copy's name runs `recover::put_back`, which
refuses a name outside the player's folder, a copy that no longer hashes as its sidecar records, and any restore
while another player's install is unfinished, before opening the disk. It writes through the same `ops::restore`
and reread as recovery, then sweeps the `.tmp` files or removes the folder.

**Backups and the intent record name the model** (ticket 0183). A firmware backup's sidecar records `model`, the id
of the model entry whose firmware area it is, and the intent record records the model the write was for. A sidecar
or intent record from before has none and is the 4G mono's, the one model there was; apps from before ignore the
field. `recover::saved` lists a copy of another model's software with "It is a copy of the iPod 4th generation
(mono)'s software, not this Made-up iPod's, so it can't be written back.", and `recover::run`, `recover::put_back`,
`ops::restore` and `ops::write_image` refuse one before opening the player, naming both models. The command line's
`restore` picks the backup's own model among the target's entries. A music database's backup records no model. A
device id names one player, so the check matters only when a backup or intent record is copied or edited by hand.

**The partition table is kept for a rescue** (ticket 0196). A backup's sidecar records `sector0`, the first 512
bytes of the disk, and on a Mac-formatted player also `partition_map`, the Apple partition map from sector 0
through its last entry: four blocks on a map with the map, `Apple_MDFW` and `Apple_HFS`, 2,048 bytes on a map of
512-byte blocks and 8,192 on a 5.5G Video's map of 2048-byte blocks. Both are
hex. A backup taken before 0196 has no `partition_map` and loads as before; one whose `partition_map` isn't a map
is refused. No install or restore writes the table, since every write goes through the firmware area's partition.
When a player's table is lost, so that the disk shows no partitions, a person can write it back by hand, then put
back a saved copy as above. On a Mac, with the player in disk mode as `diskN`:

```sh
jq -r '.partition_map // .sector0' <backup>.bin.json | xxd -r -p > table.bin
diskutil unmountDisk diskN
sudo dd if=table.bin of=/dev/rdiskN bs=512
```

On a 5.5G Video, whose disk has 2048-byte blocks, write `bs=2048` instead: its raw disk refuses a write of part of a
block.

For a Mac-formatted player this writes the driver descriptor and the map's entries; blocks after the last entry
are not part of the map, since each entry gives the count. `Record::partition_table` gives the same bytes.

A backup of a Mac-formatted player goes back on a Mac or on Linux (tickets 0197 and 0198): the command line's
`restore --disk`, the app's recovery of an unfinished write and its Put back a saved copy open the firmware area
through the map's `Apple_MDFW` partition, as an install does. On Windows `open_firmware` refuses to open a
Mac-formatted disk for writing, so it says to put it back from a Mac.

Apple's restore through iTunes or Finder is the last resort. It wipes the disk and the music with it, and
[write and recovery](https://github.com/rainbos-ipod/rainbos-4g/blob/main/docs/research/write-and-recovery-path.md) records that it may need a period Mac or legacy iTunes.
The confirmation screen says both before the first write. It does so as the warning built in
ticket 0147: Install on the review step,
on a first install, an update to a different core, or while `coreIsCurrent` hasn't answered, puts the warning in the
review list's place instead of writing. It says what changes, names the player's backup folder as `backupFolder`
gives it, with the home folder as `~`, and gives the way back: plug the iPod in and choose Put back a saved copy,
first putting it in disk mode if it won't start, or Put it back as it was after an install that stopped part way. Back declines and writes nothing; only Agree
calls `install`. It is asked every time, never remembered. An update that changes only features writes no firmware
and is not warned about. The product owner's position is that nobody patches
firmware on this without holding their music somewhere else.

The installer records the release version it installed in `RainbOS/version.txt` on the music volume, and the
watcher reports it for a player whose `osos` is not Apple's. Support for people asking for help is not part of
this initiative.

## The injector

Settled with the product owner on 2026-11-27 in
ticket 0013. The
injector is linked into the app, and the app picks which injector to call. It receives a complete intended
image of the firmware area, built and patched by the installer, diffs it against the read, writes the differing
ranges, and reads back to confirm. It performs no patching, so the bytes about to land are one artifact the
layer above can inspect before consent is given. Restoring a backup is the same call with the backup as the
intended image, which is why restore costs v1 a screen rather than a second write path.

Everything that does not need a player runs against a plain file holding the firmware area, including write
planning and rehearsing a whole write against a captured image. Privilege comes from Apple's `authopen` in two
elevated opens, one for reading at attach and one for writing after consent, each released as soon as its work
is done.

The injector refuses only its own integrity failures, namely a device it cannot read cleanly, a device it cannot
open for writing, and a backup that does not read back as written. Decisions about which model this is, and
whether the supplied binary is the file we support, sit above it, which is what keeps any list of models out of
the injector.

## Still open

- Memory allowance and screen geometry: both go in the model entry, and neither is measured yet. The allocator
  entry points are found in [the hook-site map](https://github.com/rainbos-ipod/rainbos-4g/blob/main/docs/research/album-artists-hook-sites.md), including that it
  returns nothing on failure and panics on one path, but the free heap size is not measured, and the screen
  numbers should come out of the firmware rather than out of 2004 press releases.
- The firmware area's position on 4G mono capacities other than the one measured. Development has been on a
  single player, and family routing to different updater files was a packaging decision, so equal layout is
  likely and unverified.
- Whether a firmware partition is ever found somewhere other than MBR entry 0 or, on a Mac-formatted player, the
  `Apple_MDFW` partition. A Mac-formatted 4G mono's, mini 2G's or Video's map, its block size and its `Apple_MDFW` size need
  a player restored on a Mac.
- Whether other 4G mono players share the development player's USB identity, `05ac:1203` in disk mode, recorded on
  2026-12-03 in ticket 0032.
- Whether Finder's "needs to be restored" dialog is what blocks disk reads on a 4G in disk mode. One read failed
  while it was likely open and the retry worked after it was dismissed; test it with the dialog left open on
  purpose. See [write and recovery](https://github.com/rainbos-ipod/rainbos-4g/blob/main/docs/research/write-and-recovery-path.md#measured-on-the-development-player-2026-12-03).
- Whether disk mode still answers with a missing or bad directory, which the restore promise rests on.
- Whether `aupd` moves, which now depends only on how large the core grows, since extensions live in the heap
  rather than in the image. See [the firmware spec](https://github.com/rainbos-ipod/rainbos-4g/blob/main/docs/specs/rainbos-4g-firmware.md).
- The extension container, settled in ticket
  0035.
