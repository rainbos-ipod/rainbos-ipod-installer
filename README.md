# Rainbow iPod Installer

A Mac application that puts patched-stock firmware onto iPods through a per-model injector. The first target is
the iPod 4th-generation mono, and the firmware it installs there is [RainbOS 4G](../rainbos-4g/).

Written in Rust with a Tauri interface, deliberately in the shape of the RepriseOS installer, whose workflow we
copied and whose code we did not fork. See [docs/architecture-installer.md](docs/architecture-installer.md).

- **First-target spec:** [docs/specs/4g-mono-installer.md](docs/specs/4g-mono-installer.md)
- **Decision map:** [issues/0001](issues/0001-map-patched-stock-ipod-firmware-beyond-the-classic.md), closed
  2026-11-27 with its destination met
- **Open work:** [Direction for the iPod 4G firmware effort](issues/0029-direction-for-the-ipod-4g-firmware-effort.md)
- **Installer architecture, decided:** [docs/architecture-installer.md](docs/architecture-installer.md)
- **Firmware direction, undecided:** [issues/0029](issues/0029-direction-for-the-ipod-4g-firmware-effort.md)
- **Domain terms:** [GLOSSARY.md](GLOSSARY.md)
- **Tracker convention:** [docs/agents/issue-tracker.md](docs/agents/issue-tracker.md)
- **Prior art, audited:** [the Reprise installer](docs/prior-art-reprise-installer.md) and
  [the 5.5G patcher](docs/prior-art-ipod55firm-backend.md). Prior art only; nothing here is built on either.
- **Device facts, read from hardware:** [docs/spike-4g-mono-device.md](docs/spike-4g-mono-device.md)
- **Read-only device probe:** [tools/probe_firmware_partition.swift](tools/probe_firmware_partition.swift)

## Layout

| Path | What lives there |
|---|---|
| `issues/` | The map and its tickets. Convention in `docs/agents/issue-tracker.md`. |
| `GLOSSARY.md` | Domain vocabulary. |
| `docs/architecture-installer.md` | The living overview of decided installer architecture. |
| `docs/adr/` | Starts when a decision must be dated and immutable rather than edited in place. |
| `docs/research/` | Measurements from the device and the firmware. Findings, not design. |
| `docs/specs/` | Output of the spec-assembly ticket, one file per target. |
| `src/` | Tauri interface. |
| `src-tauri/` | Rust. The injector is its own crate, and model entries are data files compiled in. |
| `patches/4g-mono/` | Feature definitions for the 4G mono: addresses and descriptors, no Apple bytes. |
| `tools/` | The device probe and other one-off analysis. |

Firmware build work for the 4G mono lives in [../rainbos-4g](../rainbos-4g), not here. Captured firmware areas,
dumps and stock Apple images live outside both repositories, in `~/ipod-research/`, because they are Apple's
copyrighted work and contain one person's device data.

## Two rules

**No Apple firmware in this repository.** No stock image, no dump of a player, no image built from one.

**No code copied from GPL-3 prior art.** The workflow and the structure are ours to copy, and pasting from the
Reprise installer would carry its licence into this repository with it.
