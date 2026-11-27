# Glossary

Terms for patched-stock iPod firmware across models. The previous version of this file was discarded
during charting: "OS family" conflated two different kinds of reuse and "Backend" was defined before
the seam had a shape.

## Bundle

A signed, model-specific payload plus manifest that an installer can verify and act on. Produced by a
backend, consumed by the shell. Never contains Apple's firmware bytes.

## Extension

An installer-managed package that adds novel functionality — a plugin — as distinct from a patch. The
distinction is borrowed from RepriseOS, not its code.

## Injector

The model-specific component that reads a device's firmware, writes a patched firmware, verifies the
write, and restores a backup. One injector per transport family. May be shared across models whose
transport is the same.

## Patch

A code or resource change applied to a stock firmware image to fix a bug, add core functionality, or
create a hook that extensions can use.

## Patched stock firmware

Apple's firmware for a model, modified in place, retaining Apple's UI and playback. Not a clean-room OS
and not Rockbox.

## RainbOS

The 4G patch set, and the patched firmware it produces. Named after Apple's original rainbow logo, which is a
joke, because the first target draws in four shades of grey and has no colour at all. The name covers the 4G
mono work. It does not name the shell, and it makes no claim about colour models.

## Shell

The desktop application a person uses: detects the device, selects the bundle, shows the workflow,
performs install, update, backup, restore, and extension management. The shell holds no model
knowledge; it asks an injector.

## Silicon family

A set of models sharing a CPU and instruction set, for example the ARMv4T PortalPlayer parts
(PP5002, PP5020, PP5021, PP5022). Predicts what a *compiler and code* can target. Does **not** predict
shared offsets, resource formats, or UI engine.

## Target profile

The data that makes a backend specific to one model: the content hash of the supported build, the image
base, load address, where the code ends, where the free space is, screen, RAM, and the patch sites. One
profile covers one model, and one model has exactly one supported build: the latest Apple released,
verified against that model's IPSW manifest where one exists. A device reporting any other build is a
refusal, not a fallback, because Apple is releasing no more. The unit of reuse is the profile, not the
model, and never a family.

## Transport family

A set of models sharing the mechanism by which firmware bytes get in and out. Two matter here:
**disk-mode** (a raw write to the firmware partition; PortalPlayer-era, 1G to 5.5G, mini, nano 1G) and
**DFU** (BootROM exploit over USB against an S5L87xx; nano 3G, Classic 6G to 7G). Predicts what an
*injector* can share. Silly to reuse an injector across transport families.

## Two-field rule

Silicon family and transport family are independent axes. A model pair can share one and not the
other, and that determines whether reuse is cheap (same transport) or illusory (same CPU, different
resource formats). Never say "OS family" without saying which axis is meant.
