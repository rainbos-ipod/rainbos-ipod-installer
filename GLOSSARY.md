# Glossary

Terms for patched-stock iPod firmware across models. The previous version of this file was discarded
during charting: "OS family" conflated two different kinds of reuse and "Backend" was defined before
the seam had a shape. The 2026-11-27 revision dropped the family vocabulary altogether, because the
4G mono settled which parts of it predicted anything. See
[Installer architecture](docs/architecture-installer.md).

## Backup store

Where the app keeps each player's backups on the computer: `backups/<device id>/` in the installer's state directory,
`RainbOS iPod Installer` in `~/Library/Application Support` on a Mac, in `$XDG_DATA_HOME` or `~/.local/share` on
Linux and in `%APPDATA%` on Windows, or `RAINBOW_INSTALLER_STATE` when set. It is keyed by the id the installer gave the player rather than
its serial number. Each backup is the firmware area as read, named by the time it was taken in UTC, with a
sidecar recording its SHA-256, so the command line's `restore --backup` takes it as it is. Backups are never
overwritten or removed.

## Bundle

A released patch set for one model: the core's patch definitions and the extensions, with a manifest naming the
stock build they were written against. Produced by the firmware repository's build, read by the shell. Never
contains Apple's firmware bytes. The app downloads it from GitHub: the firmware release's manifest and core patch,
and the extensions from the catalog, each checked against the size and SHA-256 listed for it (ticket 0146). In
development a bundle can still be a release folder, which `rainbos-4g`'s `tools/release.py` writes (ticket 0061).

## Core

The part of a patch set that is flashed into the firmware image, always whole. It holds every bug fix, the
extension loader, the hook framework, the safe-boot check, and any feature judged core enough to belong there.
Changing it is the only thing that needs a firmware write. See
[the firmware spec](https://github.com/rainbos-ipod/rainbos-4g/blob/main/docs/specs/rainbos-4g-firmware.md).

## Extension

A file on the player's data volume that the core loads at boot and that adds or changes behaviour through hooks
and the RainbOS API, without a firmware write. Every feature that can be an extension is one, the project's own
included, and anyone may write and share them, at their own risk. Holding the safe-boot combination at boot skips every extension.

Each extension has a version, `major.minor`, carried inside its `.rbx`, so a file on the player says which version
it is. An update copies an installed extension again only when the release's version is newer. A file built before
versions has none and counts as older than any.

## Feature

One piece of delivered behaviour, written for exactly one model, and delivered either as an extension or, when it
must be, as part of the core. Album Artists on the 4G mono is one feature; if the mini ever gets the same
behaviour it is a second feature that happens to share a name, with its own addresses and its own code. Features
carry their own addresses and are never shared across models, so a model is added by writing new features for it
rather than by generalising old ones.

## Firmware format

The code that understands one kind of firmware area: it parses the directory, places images in it, recomputes
lengths and checksums, and moves an image when the layout requires it. It turns a stock binary plus features into
the intended image, and knows nothing about features or devices. A model entry names which format its model
uses. The PortalPlayer-era disk-mode models share one, a `!ATA` directory with byte-sum checksums, so this is
where most of the reuse between those models lives. Added 2026-12-01, when the split between model entry,
feature and injector turned out to leave this code without an owner.

## Injector

The component that reads a player's firmware, writes firmware, verifies the write and takes the backup.
It knows how bytes move and nothing about which model it is talking to or what a feature does. Restoring a
backup is the same write with the backup as the image. The
mechanism differs between a raw write to a firmware partition and a DFU restore, and that difference is
an implementation fact about the injector rather than a compatibility axis in a design document.

## Intent record

`intent.json` in the installer's state directory, written before the first byte of a firmware write lands and
removed once the reread matches. It names the write's target, the player's device id when the app writes, and the
backup the write started from, with that backup's hash. While it exists, nothing but a restore is written. When
the player it names is plugged in again, the app shows the Unfinished screen and offers to write that backup back
(ticket 0063). Another player is never offered it.

## Model entry

The facts about one model that ship inside the installer app on the Mac. It carries how to recognise the
model from the device itself, which firmware format it uses, where the firmware area sits, how far code may grow
before it overwrites Apple's own variables, what the screen can draw, and a measured memory allowance. It
holds no feature addresses and no chip family. See [Target profile](#target-profile).

## Model identifier

What the player states about itself, read without any privileged access to the disk where possible: the USB
identity it enumerates with, and the version field in the firmware area's own directory. A plain `SysInfo` file
on the data volume, carrying the family number, the model number, the board name and the build, is supporting
evidence when present, and is not relied on because a restored or rebuilt drive may lack it. This is how the
installer decides which model entry applies, and it is a property of the device rather than of the firmware
currently installed on it.

## Patch

A code or resource change to Apple's firmware that fixes a bug, adds core functionality, or creates a hook that
extensions can use. A core patch is applied to the image at build time; an extension's hooks are applied to RAM
when it loads. Either way every write states what it expects to find at its address, and the builder refuses
writes that overlap.

## Patched stock firmware

Apple's firmware for a model, modified, retaining Apple's UI and playback. Not a clean-room OS and not
Rockbox.

## RainbOS

The 4G mono patch set, and the patched firmware it produces. Named after Apple's original rainbow logo,
which is a joke, because the first target draws in four shades of grey and has no colour at all. The name
covers the 4G mono work. It does not name the installer app, and it makes no claim about colour models.

## Shell

The desktop application a person uses: detects the device, selects the feature set, shows the workflow,
performs install, update, backup and restore, and installs and removes extensions. The shell holds no model
knowledge; it asks the injector.

## Stock binary

The extracted Apple firmware binary for the supported build, which the person running the installer
supplies from a file they already hold, either on its own or inside the Apple restore image (IPSW) that carries
it, which the installer opens itself. The installer checks the binary's content hash before doing anything else
and accepts nothing else, so an updater application, another build or the wrong model is a refusal with an
explanation. The restore image was a refusal too until 2026-12-01, when the
[architecture](docs/architecture-installer.md#inputs) changed. Apple firmware is never downloaded by the tool and never committed to the repository.

## Target profile

The design unit that the [model entry](#model-entry) implements: one model, identified by what the device
reports about itself, with one supported build of Apple firmware, the latest it ever received, because
Apple is releasing no more. Per-model identification is why the vocabulary has no silicon family or OS
family in it. The 4G mono's single firmware build carries drivers for two PortalPlayer chips, so a chip
family predicts nothing a designer can use beyond the compiler flags in a build note.

## Transport

How firmware bytes get in and out of a player. Two matter here: a raw write to a firmware partition, used
by the PortalPlayer-era disk-mode models, and a DFU restore, used by the S5L87xx models. The word is kept
because it tells an engineer which injector code applies. It is not a compatibility taxonomy, and no
design decision keys on it.
