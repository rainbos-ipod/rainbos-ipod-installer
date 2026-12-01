# Glossary

Terms for patched-stock iPod firmware across models. The previous version of this file was discarded
during charting: "OS family" conflated two different kinds of reuse and "Backend" was defined before
the seam had a shape. The 2026-11-27 revision dropped the family vocabulary altogether, because the
4G mono settled which parts of it predicted anything. See
[Installer architecture](docs/architecture-installer.md).

## Bundle

A signed, model-specific payload plus manifest that the installer can verify and act on. Produced by an
injector, consumed by the shell. Never contains Apple's firmware bytes.

## Extension

An installer-managed package that adds novel functionality, a plugin, as distinct from a patch. The
distinction is borrowed from RepriseOS, not its code. Whether extensions belong in this project at all is
unasked, and it belongs to [the firmware story](issues/0029-direction-for-the-ipod-4g-firmware-effort.md).

## Feature

One piece of delivered behaviour, written for exactly one model. Album Artists on the 4G mono is one
feature; if the mini ever gets the same behaviour it is a second feature that happens to share a name,
with its own addresses and its own code. Features carry their own addresses and are never shared across
models, so a model is added by writing new features for it rather than by generalising old ones.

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

A code or resource change applied to a stock firmware image to fix a bug, add core functionality, or
create a hook that extensions can use.

## Patched stock firmware

Apple's firmware for a model, modified, retaining Apple's UI and playback. Not a clean-room OS and not
Rockbox.

## RainbOS

The 4G mono patch set, and the patched firmware it produces. Named after Apple's original rainbow logo,
which is a joke, because the first target draws in four shades of grey and has no colour at all. The name
covers the 4G mono work. It does not name the installer app, and it makes no claim about colour models.

## Shell

The desktop application a person uses: detects the device, selects the feature set, shows the workflow,
performs install, update, backup and restore. The shell holds no model knowledge; it asks the injector.

## Stock binary

The extracted Apple firmware binary for the supported build, which the person running the installer
supplies from a file they already hold. The installer checks its content hash before doing anything else
and accepts nothing else, so an IPSW, an updater application or the wrong model is a refusal with an
explanation. Apple firmware is never downloaded by the tool and never committed to the repository.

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
