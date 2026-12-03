# RepriseOS as prior art: the reuse ledger

> **Prior art, not a base.** Read because nothing else known ships firmware patches over this transport, not
> because anything here is built on it. Nobody chose it as a foundation: its addresses belong to other
> firmware builds for other models, and its author states they will not add models. Where a line below says
> something *transfers*, that is a suggestion for the record, not a decision. Firmware direction belongs to
> [the firmware story](../issues/initial-research/0029-direction-for-the-ipod-4g-firmware-effort.md); installer decisions are in
> [architecture-installer.md](architecture-installer.md).
Audited 2026-11-26 against `RepriseOS/installer` at `v0.3.1` (commit `23c429c`, GPL-3.0, Tauri 2 +
React 19, cloned at `/tmp/rpi`) and `RepriseOS/repriseos` at `53985e2` (GPL-3.0, local at
`../repriseos`). Recorded for ticket [0002](../issues/initial-research/0002-modularise-fork-or-rebuild-the-installer.md).

## What the installer actually is

`src-tauri/Cargo.toml` pins `reprise-bundle` and `reprise-device` **from the RepriseOS firmware repo at
a git rev**. The Classic device layer is therefore not inside the installer; the installer wraps it and
re-exposes its vocabulary through its own API surface.

| Block | Rust LOC | Transfers to a disk-mode device |
|---|---|---|
| `device.rs` 258, `device/compatibility.rs` 200, `install.rs` 199, `install/job.rs` 461, `install/firmware.rs` 313, `install/transfer.rs` 182, `package.rs` 191, `firmware.rs` 117, `theme.rs` 223 (all import `reprise_device::` / `reprise_bundle::`) | **2,144 (44% of 4,873)** | No. DFU, BootROM, NOR, IPSW decrypt, one compile-time profile. `install/firmware.rs` is `decrypt_resumable(session, ipsw.ciphertext(), …)`. |
| `extensions/*` 988, `install/diagnostics` 459, `updates` 309, `package/releases` 119, `usb_permissions` 110, `lib.rs` 75, misc 37 | ~2,097 (43%) | Partly, at cost. Extension manager is mount/volume I/O (right shape) but gates on `DeviceInfo { repriseos, firmware_id }`. Updater, packaging, diagnostics-zip are boring working code worth having. |
| tests and glue | ~630 | Patterns, not code. |

TypeScript is 6,202 lines. Classic vocabulary lands exactly where a 4G needs a different flow:
`dev/scenarios.ts` 18, `App.tsx` 9, `DfuScreen.tsx` 8, `lib/deviceChecks.ts` 7, `useAutoRetry.ts` 6,
`DeviceChecksScreen.tsx` 6, `installation.ts` 5, `useDfuDetection.ts` 5. The two state machines
(`deviceChecks.ts` 232, `installation.ts` 271) and the screen router assume a device that enters DFU.
The one large portable UI chunk is the extension surface (~1,100 lines).

## What is worth copying

1. **The `Backend` seam.** `src/lib/backend.ts` is `invoke<T>(command, args)` + `createChannel()`, 18
   commands, with `src/dev/mockBackend.ts` (139 lines) and `src/dev/scenarios.ts` (360 lines) driving a
   **full device simulation in dev builds**. This is the injection point for a new model before any
   hardware works. It is a stringly-typed seam: cheap to adopt as a design, and the simulation pattern
   copies in an afternoon.
2. **The screen ladder**: disclaimer, USB permissions, device checks, compatibility failure with a
   narrow override path, firmware pick, install with progress and cancel, success.
3. **Bundle hygiene**: signed and cached downloads, `TrustedKey` verification, `minimum_installer_version`
   gating by bundle schema, resumable decrypt with partial-file discard on invalid result.
4. **The patch/extension split** and the "no buttons / Menu / Play" boot-choice idiom.
5. **Release plumbing**: dmg/AppImage/deb/rpm/exe plus `.sig`, `latest.json`, self-update.

## What is actively wrong for the PP era

- `reprise_device::firmware::current()` is `include_str!("../../../../firmware/apple.json")`: **one**
  profile baked in at compile time. `Compatibility { target, hardware_versions, bootrom_sha256 }` is a
  literal allow-list of four S5L8702 `HwVr` values; `can_override()` compares
  `package.target == firmware::current().target`.
- Model identity lives in five hard-coded places: `firmware/apple.json`, `firmware.rs`, `usb.rs`
  (`CLASSIC_DFU = 0x1223`), `img1.rs` (rejects unless magic is `b"8702"`), and
  `ipsw.rs::firmware_entries` (hardcoded `"]ih[" @0x100`, entry table `0x5000..0x5280`).
- `CheckId::{Dfu, Rom, Bootrom…}`, `bootrom_sha256`, `UploadHelper`, `assembly::nor_installer` have no
  PP-era meaning. A 4G mono never enters DFU, has no IMG1, no NOR write, and its container directory
  lives at partition offset `0x4200` with a 512-byte block size.
- **The seam would have to be cut in `reprise-device`, which is upstream's crate**, whose entire
  compatibility vocabulary is one-image. This is why "modularise the installer" is not a solo act.

## The reuse axis that actually matters

`reprise-device/src/usb.rs` labels PID `0x1223` as `"Classic/Nano 3G shared ID"`, and the firmware
research notes report **native wInd3x support for nano 3G**, which is the same S5L8702 as the Classic.
So Reprise's device layer is roughly one firmware profile away from nano 3G, while every PortalPlayer
model needs a transport nobody has written. Multi-model earns its keep across the DFU family for
nearly free; it costs a new injector for the disk-mode family. That transport split is the only family
word left in the [glossary](../GLOSSARY.md) after
[Installer architecture](architecture-installer.md) retired the rest.

## Reproduce

`git clone --depth 1 git@github.com:RepriseOS/installer.git` — GPL-3.0. Read-only audit; nothing here
is copied.
