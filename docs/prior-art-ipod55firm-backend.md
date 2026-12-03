# iPodFirm (`iPod5.5Firm`) as prior art: the target-descriptor and backend ledger

> **Prior art, not a base.** Read because nothing else known ships firmware patches over this transport, not
> because anything here is built on it. Nobody chose it as a foundation: its addresses belong to other
> firmware builds for other models, and its author states they will not add models. Where a line below says
> something *transfers*, that is a suggestion for the record, not a decision. Firmware direction belongs to
> [the firmware story](../issues/initial-research/0029-direction-for-the-ipod-4g-firmware-effort.md); installer decisions are in
> [architecture-installer.md](architecture-installer.md).
Audited 2026-11-28 against the local read-only clone at `/Users/michael/code/iPod5.5Firm`
(`43eda56` "Build iPodFirm 0.1.277", GPL-2.0-or-later, Swift 6 / SwiftUI macOS 14 + a parallel Python
CLI). Recorded for ticket
[0027](../issues/initial-research/0027-what-a-5-5g-target-descriptor-and-model-backend-actually-contain.md). Read-only
audit: nothing in that repo was modified, built or committed; no disk, volume or device was touched.

This is the closest shipped thing we have to both decisions this map exists to make — the target
profile ([0012](../issues/initial-research/0012-target-profile-what-identifies-a-model-and-its-firmware.md)) and the
injector contract ([0013](../issues/initial-research/0013-the-injector-contract-what-a-model-backend-must-implement-and-wh.md))
— and unlike Reprise it works over the transport we share: a raw block write into the firmware
partition of a disk-mode iPod. It is also the only evidence we have on whether a multi-model seam
exists at all ([0019](../issues/initial-research/0019-mini-2g-as-the-second-profile-what-the-seam-actually-costs.md)).

**Headline: there is no seam.** iPodFirm has no target descriptor as a first-class type, no injector
protocol, and one hard-coded model. Its "two models" are one firmware build wearing two names, so it
never had to cut the seam. What it *does* have, and what is worth more to us than a seam would have
been, is a complete, hardware-tested refusal ladder and backup discipline in a file that contains
**zero address literals** — which tells us exactly where the model-specific half of an injector ends.

## Sizes, measured

| Part | Files | Lines | Note |
|---|---|---|---|
| `mac/Sources/IPodFWKit` (core library) | 34 | **9,266** | The candidate home of an injector. |
| `mac/Sources/iPodFirm` (SwiftUI shell) | 21 | **7,244** | `AppModel.swift` alone is 2,275. |
| `mac/Tests` | 7 | 4,639 | `IPodFWKitTests.swift` is 3,840. |
| `src/ipodfw` (Python CLI, same logic again) | 22 | 4,586 | Plus 1,896 lines of Python tests. |
| `patches/*/*.c` | 21 | 11,479 | Code that runs *on the iPod*. |
| `patches/*/patch.json` | **26** | 2,273 | See §4 — the shipped descriptor format. |
| `docs/` | 12 | 6,174 | `safety.md` (216) and `patch-system.md` (461) are the load-bearing ones. |

The repo's own `iPod5.5Firm/docs/porting.md` §1 gives 5,800 / 6,646 / 2,799 / 3,892
for the same four blocks at an earlier commit; the numbers above are today's and are higher because the
codebase grew. Both counts are for the same files.

### A correction to the brief

The ticket names candidate files that **do not exist**: there is no `Target.swift`, `Firmware.swift`,
`FirmwareBundle.swift`, `IPSWImage.swift`, `NORImage.swift`, `Volume.swift`, `DiskDump.swift`,
`Backup.swift` or `Keyhole.swift` anywhere in the repo. The real names, which matter because they show
how this codebase carves the problem:

| Brief guessed | Actual | Lines |
|---|---|---|
| `Target.swift` | `PatchSpec.Target` (a 3-field nested struct) in `Patcher.swift`; `Patcher.knownFirmware` | `Patcher.swift:87-97`, `:214-216` |
| `Firmware.swift` | `Partition.swift` → `FirmwarePartition`, `ImageEntry` | 473 |
| `Backup.swift` | `Operations.swift` → `Backups`, `BackupInfo` | 372 (both live with the operations) |
| `IPSWImage.swift` | `IPSW.swift` | 58 |
| `Volume.swift` | `ResourceVolume.swift` (a FAT12 volume *inside rsrc*) | 327 |
| — | `Operations.swift` → `Operations`, `FirmwareFlasher` (in `Device.swift`) | 372 + ~160 |

`ITunesDB.swift` (365) exists but is the music database, not firmware. There is no NOR code at all —
the correct answer, since the NOR is out of reach over this transport.

Also: the ticket says 27 patches. **There are 26 `patch.json` files on disk** (`patches/*/patch.json`);
the README's "Built-in patches" table advertises **23** rows (`README.md:101-125`) and omits
`battery-log` and `no-now-playing-timer`. The 26th is `dark-mode`, which is `"internal": true` and
never shown. `README.md:28` states the multi-model claim in one sentence: *"The 5th generation uses the
same firmware, thus the patches should also operate on it. This is not tested."*

---

## 1. The target descriptor

There is no type called a target descriptor. The concept is split across **five** unrelated places,
and only one field is load-bearing.

### 1a. What identifies the *device* (runtime, from the disk)

`IPodDisk` — `mac/Sources/IPodFWKit/Device.swift:7-19`:

| Field | Line | Role |
|---|---|---|
| `disk` (`"disk4"`) | `:9` | Identity for `diskutil` and `/dev/rdisk4` (`rawPath`, `:14`) |
| `mediaName` | `:10` | **The only detection predicate**: `name.lowercased().contains("ipod")`, `:88` |
| `blockSize` | `:11` | From `diskutil info`, default 512 (`:91`) |
| `size` | `:12` | Whole-disk bytes; used to reject a wrong backup (`Operations.swift:319`) and to guess an original HDD (`:45`) |
| `volumeName` | `:13` | Mount point lookup and backup metadata |

Device model identity is **not** a field on `IPodDisk`. It is read out of the firmware partition
afterwards:

- `FirmwarePartition.modelCode = osos.vers >> 8` — `Partition.swift:211`. The model byte lives in the
  **`vers` field of the osos directory entry**, `+32` of the 40-byte entry (`:163`).
- `FirmwarePartition.videoModelCode: UInt32 = 0xB0` — `Partition.swift:170`, with the comment *"The
  model code of the iPod Video (5G and 5.5G). iPodFirm supports only this model."*
- `isVideo` — `:213`. `models: [UInt32: String]` — `:78-81` — names **eight** codes:
  `0x01` 1G/2G, `0x02` 3G, `0x40` Mini 1G, `0x50` 4G, `0x60` Photo/Color, `0x70` Mini 2G, `0xC0` Nano
  1G, `0xB0` Video. The table is a *display* table for the refusal message; only `0xB0` is acted on.
- `FirmwarePartition.samsungImageHeader(in:)` — `:185-205` — a positive identification of the *other*
  transport family: if the directory is at `le32(0x104) + 0x1000` rather than `+ 0x200` and osos begins
  with an `87xx` tag, this is an S5L-class device whose image is encrypted and signed. Refused.

`IPodPatchState.key(_:)` — `iPodFirm/IPodPatchState.swift:13` — is the identity the UI uses to decide
"this is a different iPod, throw the old state away": `"\(disk)|\(mediaName)|\(size)"`. Three strings
glued together, no serial.

### 1b. What identifies the *firmware build*

Exactly one thing: **the SHA-256 of the unmodified osos image.**

```swift
// Patcher.swift:514-516
public static func isCompatible(_ patch: PatchInfo, osos: [UInt8]) -> Bool {
    sha256(osos) == patch.spec.osos_sha256
}
```

Everything else about a build is *derived or cosmetic*:

| Field | Where | Checked? |
|---|---|---|
| `PatchSpec.osos_sha256` | `Patcher.swift:101`; per-patch literal in all 26 `patch.json` | **Yes**, three times over (§3) |
| `PatchSpec.Target.model` | `Patcher.swift:88` | **No.** Free-text display string. Never compared to the device |
| `PatchSpec.Target.firmware` | `:89` | **No.** Display only — `"1.3"` |
| `PatchSpec.targets: [Target]?` | `:103`, doc comment *"display only"* | Only that each item's `osos_sha256` equals the patch's own (`PatchLibrary.swift:309-311`) |
| `Patcher.knownFirmware` | `:214-216` | A **one-element array**. Fallback when `targets` is absent (`targetList`, `:219-222`) |
| `FirmwarePartition.formatVersion` (u16 at `0x10A`) | read at `:124` | **Never read again anywhere in the codebase.** A recorded, never-verified field |
| `ImageEntry.id`, `.addr`, `.loadAddr` | parsed `:161-163`, repacked `:103` | Parsed and written back; **never inspected** |
| `ImageEntry.chksum` (byte sum) | `checksumOK`, `:236-239` | Yes — and it is what *proves* the image base |
| `ImageEntry.entryOffset` | `:162` | Yes, for two purposes: `appleOSLength` (`:241`) and `hasAddedBootLoader` (`:249`) |
| `FirmwarePartition.imageBase` | `:132-140` | **Not a constant.** Probes `[2048, 512, 1024, 4096, 0]` and keeps the first where the osos byte sum reproduces the stored `chksum` |

That last row is the single most adoptable idea in the whole audit. iPodFirm does not *store* the image
base; it **derives it by reproducing a checksum**, and refuses if none of five candidates verifies
(`"The osos checksum does not verify; the file is corrupt or truncated."`, `:141`). Our own 4G spike
arrived at the same proof independently — ticket
[0003](../issues/initial-research/0003-device-what-the-attached-4g-mono-exposes-about-its-own-firmware.md) records the
4G base as "proven, because the osos byte sum at that base reproduces the stored directory checksum
exactly". Two independent projects landing on "derive the base, do not declare it" is the strongest
argument in this ledger for making base a *verified derived fact* in a target profile rather than an
input.

### 1c. Verification-only fields

Adopted deliberately, and worth naming:

- `targets[]` in full — cosmetic. `targetText` (`Patcher.swift:225-228`) renders it, and falls back to
  `"An unknown firmware (osos SHA-256 784ae3d5…)"` when the hash matches nothing known. That fallback
  string is the right shape for us.
- `IPodDisk.sysInfoReport` / `reportSysInfoKeys = ["ModelNumStr", "visibleBuildID", "BoardHwName"]`
  (`Device.swift:18`) — **read for fault reports only, and explicitly filtered** because the same file
  holds the serial number and FireWire GUID (`:16-17`). iPodFirm never consults `SysInfo` for
  compatibility. Contrast our 4G, where `BuildID` / `VisibleBuildID` / `FamilyID` in `SysInfo` turned
  out to be the cheapest *real* build probe (ticket 0004). iPodFirm did not need this because it had
  one build; we will.
- `IPodDisk.likelyOriginalHDD(size:)` (`:44-49`) against `originalHDDSizes = [30, 60, 80]` (`:40`) —
  a heuristic feeding only the `hdd_warning` string in `patch.json`. Never a refusal.
- `FirmwarePartition.layoutDescription` / `dataMap` (`:265-292`, `:301-308`) — positions, versions and
  SHA-256 per image, and *"no image data"* by design; `dataMap` is capped at 64 ranges (`:302`).

*(My inference on the gap: `modelCode` is exactly the field our `model_id` wants — a silicon code read
from the device, not from a name string. iPodFirm decodes it and then throws the value away, keeping
only a display string, because with one supported model there was nothing to route on. The same field
in our case would have to carry `S5L8930` for nano 3G/4G, `S5L8720` for 5G/5.5G and `M5L` for 4G
(`docs/nano4g-reprise-findings.md:85-89`), and the 4G has no partition map at all, so the Apple-MDFW
lookup above does not even run there. Nothing in iPodFirm anticipates a target whose transport is not a
partition map — that half of our profile has no analogue in this repo.)*

### 1d. How patch offsets are keyed

**Every offset in a patch is an offset into the osos image, keyed to nothing but `osos_sha256`.**
There is no per-profile offset table, no relocation, no symbol-name lookup into a per-model map. The
chain is:

1. `originalSHA256 == spec.osos_sha256` or the patch is refused outright (`Patcher.apply`, `:567-569`:
   `"The patch \"\(spec.name)\" is for a different firmware version."`).
2. Each of the **378 `symbols` values** (21 patches) is a literal osos offset, injected as the
   definition of any undefined ELF symbol (`Patcher.link`, `:898`: `"Undefined symbol \(s.name): add it
   to \"symbols\" in patch.json."`).
3. Each of the **169 hooks** asserts the word already there: `guard le32(out, at) == expect` (`:609`)
   → `"Hook at \(h.at): the firmware has 0x…, not \(h.expect)."`
4. Each of the **27 byte changes** asserts the bytes already there (`applyData`, `:800-807`) →
   `"Bytes at \(e.at): the firmware does not have \(e.expect)."`

So the local guarantee is *per-site byte equality*, layered on a *global hash*. The global hash is
belt-and-braces; the per-site `expect` is what actually catches a wrong offset, and it is the part that
costs nothing to adopt. `chain` hooks (`:668`, `:679`) are the one exception, and they substitute a
different assertion — the word is either `expect` **or** `>= patchAreaStart`, i.e. owned by a patch.

`patchAreaStart = 0x7358D0` (`:347`) is the constant that makes "is this address ours?" decidable.
Worth adopting as a *concept* — a named boundary between Apple's bytes and ours — since our own
4G profile needs the same predicate to tell a re-hook from a corrupt word.

---

## 2. The model backend, operation by operation

The "backend" is two free-floating `enum` namespaces with static functions plus one `protocol`. There
is no `Injector` trait, no `Backend` protocol, nothing the shell could swap.

| # | Operation | Function | File:line |
|---|---|---|---|
| 1 | **Detect** | `Device.findIPods()` — `diskutil list external physical`, filter `mediaName` contains "ipod" | `Device.swift:76-94` |
| 1b | Detect (deep) | `Operations.checkModel(onIPod:)` — Samsung header, then model code | `Operations.swift:165-171` |
| 2 | **Locate** | `FirmwareFlasher.locatePartition(_:)` — MBR or APM → `(start, size)` | `Device.swift:344-373` |
| 3 | **Read** | `Operations.readCurrent(_:_:)` — open, locate, read whole partition | `Operations.swift:184-192` |
| 3b | Read (cheap) | `Operations.readOSOS` / `readFonts` — read-only, *"Nothing is written to the iPod"* | `:221`, `:213` |
| 4 | **Parse** | `FirmwarePartition.init(data:)` — STOP banner, `]ih[` magic, ≤10 × 40-byte entries, derive base by checksum | `Partition.swift:119-143`, `:147-167` |
| 5 | **Identify state** | `Patcher.detect(osos:patches:)` → `[String: PatchDetection]` | `FirmwareManifest.swift:98-108` |
| 6 | **Verify (pre-write)** | `refuseRockbox` → `fitLayout` → `preserveHibernation` → `checkCompatible` → `planWrites` | `Device.swift:412, 446, 472, 378, 488` |
| 7 | **Dry run** | same chain, `dryRun: true` returns the byte count and ranges, writes nothing | `Operations.swift:266-273` |
| 8 | **Authorise** | `access.authorizeWrite(ipod, start)` — *before* unmount, so Cancel leaves the disk mounted | `:276` |
| 9 | **Back up** | `Backups.save(currentBytes, …, reason: "before \(reason)")` — mandatory | `:280` |
| 10 | **Unmount** | `Device.unmount` → `diskutil unmountDisk`, 5 attempts, 2 s apart | `Device.swift:116-119`, `:122-123`, `:151-163` |
| 11 | **Write** | `RawDisk.writeAligned` per planned range only | `Device.swift:325-334`; loop at `Operations.swift:285-287` |
| 12 | **Sync** | `disk.sync()` → `fsync` | `Device.swift:336-339`; `Operations.swift:288` |
| 13 | **Re-read / verify** | re-read each written range, compare byte-for-byte | `Operations.swift:289-292` |
| 14 | **Report** | `OperationResult { ok, message, code, ranges, backup, fontsOnIPod, removesBootLoader, fault }` | `Operations.swift:121-154` |
| 15 | **Reread state** | `AppModel.recordWrittenImage` — the *written image*, not the device, becomes the new truth | `IPodPatchState.swift:164-170` |
| 16 | **Restore** | `prepareFlash(image:, reason: "restore")` → same flash path | `AppModel.swift:2207` |
| 17 | **Rescue restore** | `Operations.rescueRestore` — for a partition that no longer parses | `Operations.swift:301-372` |
| 18 | **Escape hatch** | `restoreWithFinder()` — reveal Apple's `.ipsw` for an Option-click restore, with the sheet opening on *"Finder erases all the music and data on the iPod. Your backups in iPodFirm stay on the Mac."* | `AppModel.swift:2210-2215`, `IPodView.swift:344-366` |

Note step 15. After a write, iPodFirm does **not** re-read the device to re-derive patch state; it
re-parses the image file it just wrote (`recordWrittenImage`, `IPodPatchState.swift:164-170`). The byte-level
reread at step 13 is the device round-trip; the semantic reread ("which patches are on this iPod now?")
is done from the image in memory. A manual "Read iPod" button does the device read
(`readIPodPatches(automatic:)`, `:144-161`) — and the automatic path deliberately *does not* read,
because a read opens a macOS privilege prompt: *"no read, because a read opens a macOS prompt, and no
prompt must open when an iPod connects"* (`:142-143`). That trade-off is ours to make consciously too.

### The patch-state read (step 5) is the interesting one

`Patcher.detect` has two modes and honestly reports a third outcome
(`FirmwareManifest.swift:67-90`, `:98-124`):

- If the image carries an **iPodFirm manifest** (magic `"iPodFirmManifest1\0"` at `:34`, a u32 length, then
  sorted-key JSON, written by the build after the last patch — `FirmwareManifest.swift:9-47`),
  the list is authoritative, including versions, per-patch option values, EQs, appearance and theme.
- Otherwise it infers from the bytes (`detectByWords`, `:110-124`): every `bytes.value` present **and**
  every non-`chain` hook no longer `expect` → `.installed(version: nil)`; all-`chain` hooks changed →
  **`.unknown`**; a patch with neither hooks nor bytes → **`.unknown`**.
- `.unknown` is a first-class result, and `IPodMark.unknown` renders it as `"Not known"` with the help
  text *"iPodFirm cannot see if the iPod has this patch… Flash the iPod one time to add the list."*
  (`IPodPatchState.swift:32, :40, :50`).

`PatchDetection.mirroredSwitches(current:detections:known:)` (`:78-89`) then moves only the switches it
can justify and **leaves `.unknown` rows alone**. Three-way detection (yes / no / unverifiable) rather
than a boolean is a small, cheap idea we should steal outright; a 4G patch set with overlapping hooks
will produce exactly the same ambiguity.

### Where per-model code stops

Measured by literal address constants per file (`grep -oE '0x[0-9a-fA-F]{4,}'`):

| File | LOC | Address literals | Verdict |
|---|---|---|---|
| `Operations.swift` | 372 | **0** | **Fully model-agnostic.** Backup, order, refusal, verify, rescue. |
| `Editor.swift` | 127 | 0 | Model-agnostic edit session. |
| `FirmwareManifest.swift` | 125 | 0 | Model-agnostic. |
| `Resources.swift` / `Pictures.swift` / `IPSW.swift` / `AuthOpen.swift` | 183 / 201 / 58 / 202 | 1 / 7 / 0 / 0 | Resource and privilege plumbing. |
| `Partition.swift` | 473 | 8 | Format constants + `videoModelCode` + two hibernation-area sizes. |
| `Patcher.swift` | 934 | 10 | Three real ones: `maxOSOSSize`, `patchAreaStart`, `soundCheckKey`, plus `settingsMenuID`. |
| `Device.swift` | 507 | 2 (`0x191e9c`, `0x8b`) + MBR/APM magic | Transport plumbing is clean; `IPodPreferences` is the one patched-firmware-specific reader. |
| `ThemeImport.swift` | 891 | 35 | Dark-theme resource IDs. A second model re-implements this. |
| `FirmwareVersion.swift` | 90 | 28 | Ten constants including 52 bytes of literal ARM machine code. |
| `DarkMode.swift` / `CustomEQ.swift` / `PlaylistFolders.swift` | 327 / 441 / 307 | 8 / 3 / 6 | Per-feature target coupling. |

**So: ~2,200 lines (Operations, Editor, FirmwareManifest, Resources, Pictures, IPSW, AuthOpen,
RawDisk/DiskAccess plumbing inside Device.swift) is transport-level and carries no model knowledge at
all, and ~2,600 lines (ThemeImport, DarkMode, DarkTable, FirmwareVersion, CustomEQ, PlaylistFolders,
USBProbeLog) is per-build feature code.** The pure injector contract — steps 1–18 above — is roughly
1,000 lines of Swift, of which `Operations.swift` and `FirmwareFlasher` are the whole of it.

The two real seams that do exist:

```swift
// Device.swift:227-230 — the only protocol in the device path
public protocol BlockReader {
    var blockSize: Int { get }
    func read(_ offset: Int, _ length: Int) throws -> [UInt8]
}

// Device.swift:233-247 — an injectable struct of four closures
public struct DiskAccess {
    public var read: (IPodDisk) throws -> RawDisk
    public var authorizeWrite: (IPodDisk, _ start: Int) throws -> Void
    public var write: (IPodDisk, _ start: Int) throws -> RawDisk
    public var release: () -> Void
}
```

with two implementations: `.direct` (`:249-252`, a disk-image file, used by tests) and `.authOpen()`
(`:257-279`, `/usr/libexec/authopen` + Touch ID). `Operations` takes `access: DiskAccess = .direct` on
every entry point and the app passes `.authOpen()` (`AppModel.swift:542, 559-561`). **This is the mock
backend.** It is a *disk* mock, not a *device* mock: it cannot simulate "the device is an iPod classic"
or "the write failed at range 3" — but it does let the entire backup/flash/verify/rescue path run in CI
against an image file, and `testBackupFlashVerifyRestore` (`IPodFWKitTests.swift:364`) does exactly
that, 146 lines. We need the same seam plus one level up: a device-level mock like Reprise's
`mockBackend.ts` + `scenarios.ts` (see the comparison below), because our shell's state machine has
device-shaped states a block reader cannot express.

Privilege is cleanly outside the seam: no code runs as root, `authopen` hands back a descriptor
(`AuthOpen.swift:1-8`), descriptors are cached 60 s (`:18, :31-46`) and `canRead` (`:50-53`) drops a
cached descriptor that can no longer read a block — *"a kept descriptor stops at a disconnect, so a
different iPod on the same path never uses it"* (`:49`). `EPERM` on open maps to a actionable message
about Full Disk Access (`Device.swift:293-294` on open, `:330-331` on write).

---

## 3. Compatibility and refusal

### The compatibility decision, in one line

A patch set suits the attached device iff `sha256(osos on the device) == patch.osos_sha256`, checked
when a patch is *selected* (`AppModel.isCompatible`, `AppModel.swift:1459-1462`) and again when it is
*applied* (`Patcher.apply`, `Patcher.swift:567-569`). The device's model is checked separately and
completely independently, against `0xB0`, before anything else. **The two checks never meet.** There is
no code path that compares a patch's `targets` against a device.

Between the two checks sits the whole of `docs/safety.md` — a 216-line document whose first section is
a 21-row table of *"The boundaries"* (`docs/safety.md:13-33`), each row naming the enforcing function
and, where one exists, the test — for example `testFlashRefusesRockbox`. That document is the
single most valuable artefact in the repo for us; its structure (limit → reason → *where in the code*
→ test name) is worth copying for our own safety doc.

### The refusal ladder, in execution order

`Operations.flash` (`Operations.swift:232-296`) runs these before a byte is written. Any failure stops.
**18 refusals plus one early-success path, each with its message quoted verbatim** — this table is the
thing to steal wholesale. `Operations.swift:157-160` is the one refusal whose doc comment states the
promise rather than the mechanic:

| # | Refusal | Message (verbatim) | Site |
|---|---|---|---|
| 0 | A sync is in flight | `"MiMusic is writing to the iPod. Wait until the sync is complete. Then try again."` | `AppModel.swift:2160` |
| 1 | No firmware partition | `"The partition layout is not an iPod's (MBR)."` / `"No Apple_MDFW firmware partition in the Apple partition map."` / `"Unrecognised partition table."` | `Device.swift:354, 370, 372` |
| 2 | Samsung CPU (classic / nano 3G+) | `"This firmware is for an iPod classic or an iPod nano 3G or later (Samsung CPU, image header \"\(header)\"). Its firmware is encrypted and signed. iPodFirm cannot change it. iPodFirm supports only the iPod Video (5G/5.5G)."` | `Partition.swift:205-209` |
| 3 | Wrong model | `"This iPod is not an iPod Video (5G/5.5G). Its firmware is for the model \"\(model)\". iPodFirm supports only the iPod Video."` code `unsupported-ipod` | `Operations.swift:157-160` |
| 4 | Partition does not parse | `"The firmware on the iPod is damaged (…). Use the rescue restore."` code `firmware-unreadable` | `Operations.swift:237-240` |
| 5 | No STOP banner / bad magic | `"Missing Apple STOP banner: this is not an iPod firmware partition."` / `"Bad firmware directory magic (expected ']ih[')."` / `"The osos checksum does not verify; the file is corrupt or truncated."` | `Partition.swift:149, 152, 141` |
| 6 | **Rockbox present** | see below | `Device.swift:412-423` |
| 7 | New image larger than partition | `"The image (N bytes) is larger than the iPod's firmware partition (M)."` | `Operations.swift:245-247` |
| 8 | **`aupd` differs** | `"The iPod has a different firmware version. Restore the iPod to version 1.3 with Finder. Then flash again."` | `Device.swift:456-460` |
| 9 | New image wrong model | `"The new firmware is for the model \"\(new.model)\", not for the iPod Video."` | `Operations.swift:252` |
| 10 | Layout mismatch (×7 variants) | `"…partition layout differs from the iPod's."` / `"…different number of firmware images than the iPod."` / `"…image X is at a different position than on the iPod."` / `"…directory entry for X differs from the iPod's."` / `"…rsrc overlaps X; refusing."` / `"…X checksum does not verify."` / `"…aupd (boot-flash updater) differs from the iPod's; refusing."` | `Device.swift:378-410` |
| 11 | A planned write touches `aupd` | `"A planned write overlaps the aupd image; refusing."` | `Device.swift:501` |
| 11a | **A backup that did not read back** | `"Backup \(name) did not read back correctly."` — thrown inside `Backups.save`, so it fails the whole operation *after* authorisation but *before* any write | `Operations.swift:104-107` |
| 12 | Nothing to write | not a refusal, an early success: `"The iPod already has this firmware; nothing to write."` | `Operations.swift:264` |
| 13 | Slice at the wrong position | `"The firmware slice \(slice.id) is not at the position in the partition map."` | `Device.swift:96-98` |
| 14 | Write before the partition start | `"A write before the firmware partition; refusing."` | `Device.swift:327` |
| 15 | Volume stays busy | `"The app could not \(action) your iPod. macOS is still accessing your iPod. Try again in a second."` | `Device.swift:127-129` |
| 16 | macOS blocked the open | `"macOS blocked access to \(path). Turn on Full Disk Access for iPodFirm, then try again."` | `Device.swift:293-294` |
| 17 | Verification failed | `"Verification failed at partition offset 0x…. Restore the backup \"\(info.file)\"."` | `Operations.swift:290-292` |

Plus the patch-build ladder in `Patcher.apply` (`:565-640`): missing dependency
(`"The patch \"X\" needs the patch \"Y\". Turn it on too."`, `:536`), wrong firmware, missing
`load_address`, unsupported relocation type, undefined symbol, **image too large** (`:596`: *"the code
of \"X\" ends at 7fa1c4, but the maximum is 7f8000 (260 bytes too many). Switch off a patch. The bar
below the list of patches shows the space."*), occupied code area (`:602`: *"Two patches possibly use
the same area."*), hook `expect` mismatch, `bytes` mismatch, unknown string block, Settings item key
already used (`:700`), and — the sharpest one — `"The Settings menu is not the menu of firmware 1.3."`
(`:701`), which refuses to guess when a structural assumption breaks.

And the install-time ladder for third-party patches in `PatchLibrary.validate` (`:186-336`): 18
`c.errors.append` sites and 10 `c.notes.append` sites. Notably a user patch may only write below `iPod_Control/` (`PatchUI.isSafePath`,
`Patcher.swift:302-306`) and at most 1 MB (`:296`).

### The Rockbox refusal, quoted in full

This is the template for refusing on a *foreign modification* rather than a wrong model — the case
ticket [0008](../issues/initial-research/0008-rockbox-coexistence-on-disk-mode-models-what-the-loader-owns-and.md)
will face directly.

```swift
// Device.swift:408-423
/// iPodFirm does not support an iPod with a Rockbox boot loader. A flash replaces osos and thus
/// removes the boot loader, and the iPod possibly does not start: stop. A restore of a backup
/// (`reason` "restore") continues, because the owner asked for that state of the iPod.
/// `allow`: the owner accepted the warning of Settings > Flash > Allow a Flash with Rockbox.
public static func refuseRockbox(current: FirmwarePartition, reason: String, allow: Bool = false) throws {
    guard reason == "flash", current.hasAddedBootLoader else { return }
    AppLog.step("Layout of the iPod:\n\(current.layoutDescription)")
    if allow { …; return }
    throw FirmwareError(rockboxMessage(isRockbox: current.addedBootLoaderIsRockbox),
                        code: OperationResult.rockbox)
}
```

```swift
// Device.swift:426-435
static func rockboxMessage(isRockbox: Bool) -> String {
    let why = "A flash removes this boot loader, and the iPod can then fail to start. Your iPod did not change."
    if isRockbox {
        return "iPodFirm did not flash the iPod, because the iPod has Rockbox. iPodFirm does not fully support an iPod with Rockbox. "
            + why + " Remove Rockbox with Rockbox Utility. Then flash again. " + allowText
    }
    return "iPodFirm did not flash the iPod, because the iPod has a boot loader that is not from Apple, for example Rockbox. iPodFirm does not support it. "
        + why + " Restore the iPod with Finder. Then flash again. " + allowText
}
```

Four things to copy from that one function. **(a)** The detection is one line of arithmetic:
`hasAddedBootLoader = osos.entryOffset != 0` (`Partition.swift:249`) — Rockbox's `ipodpatcher` writes
its loader after Apple's code and records it in `entryOffset`, and Apple's own osos has `entryOffset 0`.
**(b)** Detection is *classified*, not binary: `addedBootLoaderIsRockbox` (`:256-263`) greps the loader
bytes for "rockbox"/"Rockbox"/"ROCKBOX" and the message differs depending on the answer, with an honest
"for example Rockbox" for the unknown case. *(Reading of why it is classified rather than binary, my
inference: the refusal has to be right for a foreign loader iPodFirm has never seen, and naming the one
it knows would be a claim about the rest.)* **(c)** The refusal is scoped to `reason == "flash"` — a
*restore* continues, because the owner asked for a state, not a change. **(d)** An override exists,
off by default, gated behind a warning the owner must accept, re-confirmed with a red warning on every
such flash, and logged (`Device.swift:424`, `docs/safety.md:18`, `OperationResult.removesBootLoader`).

**"Your iPod did not change."** — that clause, in a refusal message, is the whole promise of ticket
[0016](../issues/initial-research/0016-backup-refusal-and-restore-promise-for-a-disk-mode-device.md) in five words. Adopt it.

### What iPodFirm does *not* refuse

The gaps are as informative as the ladder. Against ticket 0016's checklist:

- **No battery check, anywhere.** `grep -i battery` in `Operations.swift`, `Device.swift`,
  `Partition.swift` returns nothing. `docs/safety.md:5` says only *"Make sure that the battery is
  charged"*, and `:115` repeats it under Recovery: *"An iPod with an empty battery does not show disk
  mode."* The risk is documented and delegated to the human. *(My inference: deliberate — iPodFirm has
  no in-band way to read state of charge over raw disk access, and would have had to invent one. If our
  4G exposes charge over disk mode, we can refuse where they could not, and should.)*
- **No unexpected-geometry refusal.** Partition sizes of 64 MiB, ~125 MiB and 192 MiB are all accepted
  (`docs/firmware-format.md`: "Measured partitions have 64 MiB, approximately 125 MiB and 192 MiB"),
  and free space is treated as untrustworthy rather than as a anomaly: *"A restore does not erase the
  free space, so the space can hold old data. Thus an all-zero test does not show which space is free."*
- **No user-patch trust model beyond a warning.** `PatchLibrary.validate` inspects structure, and the
  install sheet *"tells the owner to install only patches from people that the owner trusts"*
  (`docs/safety.md:20`). No signing, no hashing of patch payloads.
- **No signature of anything.** `docs/firmware-format.md` §"The checksum": *"There is no signature. The
  boot loader in the NOR flash examines only this sum."* iPodFirm is honest that its own guarantee is
  procedural, and says so in the disclaimer (`DisclaimerSheet.swift:23`).
- **No hibernation repair.** It refuses to *write* `hibe`, and explicitly lists the broken state as a
  known problem it does not fix (`docs/safety.md:211`).

---

## 4. The patch descriptor: exhaustive key union across all 26 `patch.json`

The union is **33 top-level keys**. Counts are out of 26. Swift model: `PatchSpec`,
`mac/Sources/IPodFWKit/Patcher.swift:23-231`. Authoritative docs: `docs/patch-system.md:137-171`.
Three keys used in the wild (`bytes`, `strings`, `eq_editor`) are **missing from that document's key
table** and documented only in prose sections — a schema-drift bug worth noting, since our own bundle
format will have the same failure mode.

### Tier A — identity and compatibility (used by all 26)

| Key | Type | Count | Meaning | Swift |
|---|---|---|---|---|
| `name` | string | 26 | Slug, also the folder name and the switch key in `UserDefaults`. `[a-z0-9-]` only (`PatchLibrary.isValidName`, `:337-339`) | `Patcher.swift:99` |
| `osos_sha256` | string | 26 | **The only real target key.** SHA-256 of unmodified Apple osos | `:101` |
| `targets` | array of `{model, firmware, osos_sha256}` | 26 | Display-only build list. Each item's hash must equal the patch's | `:103`, `:87-97` |
| `version` | string | 26 | 1–3 dot-separated numbers; missing sorts below all (`PatchVersion`, `:233-259`) | `:145` |
| `size` | number | 26 | Bytes the patch *adds* to the image; `0` for a data-only patch, in which case `changedBytes` is shown instead (`sizeText`, `:186-190`). Test `testPatchSizes` relinks every patch and asserts the number | `:151` |

All 26 carry the identical `model` (`"iPod Video (5G/5.5G)"`), `firmware` (`"1.3"`) and hash
(`784ae3d5…bb251`). **No patch has more than one target entry.**

### Tier B — presentation (the "is it discoverable" tier)

| Key | Type | Count | Meaning |
|---|---|---|---|
| `title` | string | 25 | Title-case name; falls back to `name` (`displayTitle`, `:179`) |
| `summary` | string | 25 | One line in the list |
| `symbol` | string | 25 | An SF Symbol name; `testPatchMetadata` asserts macOS has it |
| `category` | string | 25 | One of `display, power, audio, playback, fun, test` (`categories`, `:168`). `test` = hidden behind a setting, red warning (`isTest`, `:171`) |
| `version_letter` | string | 25 | One letter a–z shown on the iPod's About screen after the version; unique per patch, auto-assigned to the first free letter on install (`PatchLibrary.freeLetter`, `:342`) |
| `details` | array of strings | 25 | "What It Does" bullets |
| `description` | string | 18 | Lead paragraph |
| `notes` | array of strings | 21 | "Good to Know" |
| `caution` | string | 5 | Orange warning above the switch, and in the install sheet |

`dark-mode` is the one patch missing all six Tier-B keys bar `name`/`version` — because
`"internal": true` (count: **1**) means it is never shown.

### Tier C — code placement (the patcher's inputs)

| Key | Type | Count | Meaning |
|---|---|---|---|
| `load_address` | hex string **or** `"extended"` | 21 | Where the linked code goes. 17 use `"extended"` (append after all existing data, ≥ `maxOSOSSize`, 16-byte aligned — `extendedBase`, `:350`); 4 pin a literal address (`0x7eb000`, `0x736480`, `0x73658c`, `0x736700`); 5 data-only patches have none |
| `symbols` | object name → hex | 21 (378 entries) | Definitions for undefined ELF symbols; values are osos offsets |
| `hooks` | array | 21 (169 hooks) | One-word patches into Apple's code |
| `bytes` | array of `{at, expect, value}` | 8 (27 entries) | Multi-byte data changes, same expect-then-write shape |
| `strings` | object `blockIndex → {stringID → new text}` | 1 (`backlight-60s`) | Renames firmware UI strings inside a resource block, re-packed in place |

Hook sub-keys: `kind` / `at` / `expect` / `to` on all 169; `chain` on **44**; `chain_default` on **24**.
`kind ∈ {word, bl, b}` (`:616-620`); `to` is either a global function name in the patch or a `0x…`
literal (`:612-614`). `chain` lets two patches hook the same word and call each other — a linked list
of patches at one site, with the previous target handed in as a symbol (`chainTarget`, `:664-686`). This is
the most sophisticated idea in the schema and the one an extension ABI, if one is
ever built here, would copy: hook coexistence
is otherwise solved by forbidding overlap, which is what `Patcher.conflicts` (`:471-512`) does for
everything without `chain`.

### Tier D — firmware structure the patch declares rather than writes

| Key | Count | Meaning |
|---|---|---|
| `settings_items` | 3 | Inserts On/Off items into the Settings menu. Sub-keys `key` (3), `label_id` (3), `after_key` (3); `template_key` optional, defaults to the Sound Check item `0x600060B7` |
| `menu_items` | 3 | Copies a menu item into another menu. Sub-keys `menu_id` (7), `label_id` (7), `template_label` (7), `after_label` (7), `key` (3) |
| `split_only` | 1 | `bytes` apply only under one UI layout; the layout switch table XORs them back (`LayoutBytes`) |
| `needs` | 1 | `["shuffle-fixes"]` — a hard patch dependency; the build fails without it and the pane switches the dependency on with it (`missingNeeds`, `:523`) |
| `requires` | 7 | *Prose* requirements for the human ("You Need") — not machine-checked, and distinct from `needs`. Two words for two different things is a trap; our schema should use one word each, clearly |

`settings_items` and `menu_items` are **declarative menu surgery**: the patcher finds the menu by ID in
the resource table, deep-copies a template item, rewrites label/key fields, inserts, writes the new menu
after the image end, and repoints the resource-table entry (`addSettingsItems`, `:713-736`;
`insertSettingsItem`, `:694-710`; `spaceUse` reserves `4 + 40 × n` per touched menu, `:402-450`). A
patch never hand-rolls this. The four menu-ID-bearing constants in the world are `24598` (Settings),
`24440` (Music), and the item keys — all static lets.

### Tier E — owner-configurable behaviour, resolved at build time

| Key | Count | Meaning |
|---|---|---|
| `options` | 8 (16 options, 48 choices) | The pane offers a choice; the patcher writes the chosen 32-bit `value` into a named global in the linked code. Sub-keys `id` (16), `title` (16), `symbol` (16), `choices` (16), `default` (16); choice sub-keys `value` / `title` / `description` (48 each), `caution` (4) |
| `eq_editor` | 1 | `{records, list}` — two globals to overwrite with serialised EQ data |
| `battery_curve` | 1 | `{raw, percent}` — two globals, 16 u16 each |
| `ui` | 13 | Pane controls with no app code: `steps_title` (10), `steps` (10), `tools` (7), `actions` (4), plus `toggles` / `readme` in the model. Sub-object `write` = `{path, text, zeros}` (`zeros` is an alternative to `text`) |
| `hdd_warning` | 2 | Shown only if `likelyOriginalHDD(size:)` matches. Two words again — a "warning for this hardware state" that is neither `caution` nor `notes` |

`options` / `eq_editor` / `battery_curve` are the same mechanism three times: *a named global in the
patch's own object, filled in by the host after linking.* `setOptions` (`:630-659`) validates that each
symbol is a 32-bit global of the patch (`a >= base`, `a & 3 == 0`, within `code.count`) before writing.
The result survives a precompiled `patch.o` because the value goes into the bytes, not the source
(`:62-63`). This is a clean answer to "how does a patch carry configuration without an ABI".

### Notes on the format

- **2,273 lines of JSON for 26 patches (~87 lines each); 173,058 bytes of added firmware across the
  set**, from 0 (five data-only patches) to 41,768 (`diagnostic-log`). `README.md:129` puts
  the whole budget at ~774 KB.
- **Every one of the 26 declares the same build.** The format supports a target list; 0 of 26 use more
  than one entry. That is the shape of a multi-model descriptor *aspirationally* and a single-model
  descriptor *in practice*.
- The `.ipodpatch` distribution format is a **`ditto -c -k --keepParent` zip of one patch folder**,
  registered as `com.thefauxdreamer.ipodfirm.patch` (`build-app.sh:108-112`; `PatchLibrary.export`,
  `:404-417`). It contains `patch.json` + the C file + a precompiled `patch.o`, so the recipient needs
  no compiler. **No signature, no hash manifest, no schema version, no min-app-version field.** Contrast
  the theme bundle (`.ipodtheme`, JSON) which *does* carry `format: 2, name, source_sha256,
  osos_sha256, imported, skipped, changes, edits` (`ThemeImport.swift:116-142`, `:505-509`) — and uses
  "format 2" precisely to strip Apple's bytes out of the shipped file for licensing reasons. Two
  bundle formats in one product, one of them versioned and one not. Our bundle format ticket 0018
  should learn the obvious lesson: **put a schema version in from the first byte**, which is what
  Reprise's `minimum_installer_version` gating also concluded
  ([`prior-art-reprise-installer.md`](prior-art-reprise-installer.md), "Bundle hygiene").
- A real drift hazard, unmentioned anywhere: `build-app.sh:68-74` ships `patch.json` and `*.c` into the
  app bundle **but not `patch.o`**. Every built-in patch is therefore recompiled on the user's machine
  by `xcrun clang`, so the shipped app requires Xcode CLT to flash. Only *exported* `.ipodpatch` files
  carry `patch.o`. If our bundle ships source, we inherit the same dependency; if it ships objects, we
  inherit a per-CPU build matrix. It is a real fork in the road and we should choose it on purpose.

---

## 5. What is genuinely shared between its 5G and its 5.5G

**Answer: 100% of the code, 100% of the descriptors, and exactly one patch's reason for existing.**
This is not a multi-model product. It is a single-model product that knows one firmware build serves
two retail generations.

The evidence, quantified:

- **Per-model constants distinguishing 5G from 5.5G: zero.** `Patcher.knownFirmware` has one entry
  (`:214-216`); `videoModelCode` is one value (`Partition.swift:170`); `models` collapses both to the
  string `"Video (5G/5.5G)"` (`:80`). `grep -rn "5.5G" --include=*.swift mac/Sources` returns **12**
  hits and **not one of them is a branch**: 5 are comments (`Patcher.swift:224`, `Operations.swift:124`,
  `Partition.swift:169`, `Device.swift:39`, `EmulatorManager.swift:190`), 4 are user-facing strings
  (`Operations.swift:158`, `Partition.swift:207`, `IPodView.swift:41`, `Thanks.swift:30`), 1 is the
  display table entry above, and 2 are string literals baked into data (`Patcher.swift:215`,
  `PatchLibrary.swift:457`).
- **Patches shared: 26 of 26. Model-specific: 0.** `patches/search-5g/patch.json` is the only patch
  whose *purpose* is a 5G/5.5G difference — it flips one byte, `{ "at": "0x130b50", "expect": "00",
  "value": "01" }`, which removes a `movcc r0, #0` gating Search on board revision. Its own notes say
  *"On a 5.5G, the patch changes nothing."* It is **idempotent, not conditional**, and it declares the
  same single target as everyone else. It is a one-byte workaround, not a profile.
- **The mechanism it works around is in-firmware, not in-our-code** (`re/search-5g.md:20-33`):
  `FUN_00130b30` returns 0 iff `HwVr >> 16 == 0xb && (HwVr & 0xffff) < 0x11`. `HwVr` is a NOR `SysCfg`
  record — **`0xb0005` on a 5G, `0xb0011` on a retail 5.5G** (`docs/firmware-functions.md:1009`).
  iPodFirm never reads `HwVr`. The only place the *value* appears is the emulator's synthetic profile
  (`0x000b0010`, `docs/safety.md:178`), which is why `search-5g` is marked "not tested".
- **The one place the code does branch on a hardware difference is RAM size, and it cannot read it.**
  `hibernationArea64MB = 0x1000 + 0x4000800` and `hibernationArea32MB = 0x1000 + 0x2000800`
  (`Partition.swift:314, 316`) are tried in order (`:394`), with the comment *"the app cannot get the
  RAM size of the iPod"* (`:385-387`) and `docs/safety.md:211` conceding it therefore *refuses* a
  partition that could hold a 64 MB dump but leaves no room for rsrc. **The 5G/5.5G RAM split (32 vs
  64 MB) is the single genuine model difference in the code, and it is handled by trying both and
  refusing rather than by a profile.** That is the honest cost of not having a profile: not a crash,
  but a refusal that fires on devices it need not.
- **The drive-size table is per-generation-family, not per-model:** `originalHDDSizes = [30, 60, 80]`
  GB, `Device.swift:40`.

### What a third model would cost

The honest answer is: **not a profile, a fork.** Nothing in this codebase is parameterised by target.

To add, say, a Mini 2G (`0x70`) you would change these **static** members:

| Must change | File:line | Kind |
|---|---|---|
| `videoModelCode` (→ a set) | `Partition.swift:170`, `:213`; callers `Operations.swift:168, 252, 313, 331` | model |
| directory position rule `+ 0x200` | `Partition.swift:154` | block size |
| `imageAlign = 0x800`, hibernation areas | `Partition.swift:310, 314, 316` | geometry |
| `maxOSOSSize = 0x736800`, `patchAreaStart = 0x7358D0` | `Patcher.swift:339, 347` | build |
| `ThemeImport.ososLimit` (`0x7F8000` / `0x7FC000` / `0x7F0000`) | `ThemeImport.swift:520, 527-556` | 8 MB ceiling |
| `settingsMenuID = 24598`, `soundCheckKey = 0x600060B7` | `Patcher.swift:689, 691` | resource IDs |
| `DarkMode` keys × 8 (`0x6000_60B7/6088/60E0`, `0x7E00/7E14/7E15`, `IFDM`, `patchAreaEnd`) | `DarkMode.swift:24-34` | resource IDs |
| `FirmwareVersion`: `majorAt`, `minorAt`, `stockMajor`, `stockMinor`, `functionAt`, `textAt`, `functionEnd`, `stockFunction` (52 bytes of ARM code), `cToPascal`, `pascalToText` | `FirmwareVersion.swift:16-23` | **10 constants incl. machine code** |
| `IPodPreferences.albumMixOffset = 0x8b`, `version = 0x39`, probe at `0x191e9c` | `Device.swift:190-198` | patched-state reader |
| `PatchLibrary.firmware13OSOS` | `:124` | the hash |
| `IPSW.videoFirmware13` URL | `IPSW.swift:5` | where stock comes from |
| `Patcher.knownFirmware` | `:214` | the known-builds list |
| `CustomEQ` filter range / `0x1446e8` | `CustomEQ.swift:44` | per-feature |
| `FirmwareFlasher.rockboxMessage`, every `"…supports only the iPod Video…"` string | `Device.swift:426-435`, `Partition.swift:207`, `Operations.swift:158`, `IPodView.swift:41` | prose |

**~45 distinct target-bound constants in Swift**, plus 169 hook sites, 27 byte sites and 378 symbol
offsets in `patch.json` — all of which are per-*build*, and all of which would need a second copy of the
`patch.json` files rather than a second profile. `docs/safety.md:19` states the policy outright:
*"Apply a patch only to Apple osos 1.3. The addresses are for this version."*

Rough cost estimate for a third model in this codebase, *(my inference from the above, not a claim the
repo makes)*: the profile extraction itself is cheap — those ~45 constants into one struct is a day or
two of work and it is mechanical. The expensive part is that `patch.json` becomes per-build, so every
patch needs a second, independently researched set of offsets. 26 patches × independent Ghidra work is
the actual bill, and no refactor avoids it. iPodFirm's 6,174 lines of `docs/` — 1,480 of them a
function-by-function index of *one* osos build — are the price already paid for one build.

**What this means for ticket 0019 (mini 2G as the second profile).** The absence of a seam here does not
argue against a seam; it argues that iPodFirm never needed one and had no reason to pay for one. The
transferable conclusion is narrower and more useful: **the seam belongs at the profile/constant
boundary, not at the operation boundary.** `Operations.swift` — 372 lines, zero address literals — would
serve a Mini 2G unchanged today, if it were handed a different profile and a different patch set. That
is direct support for ticket 0013's hypothesis that *injector plumbing is reusable across PortalPlayer
firmwares*, tested against the transport split in the [glossary](../GLOSSARY.md): same transport
(disk-mode) means the plumbing transfers, a different build means the ~45 constants and the whole offset set
do not.

---

## 6. Backup and rollback before writing

### The order, exactly

`Operations.flash` (`Operations.swift:232-296`), non-`dryRun`:

| Step | Line | Note |
|---|---|---|
| 1–12. Read device, check model, parse, refuse, fit layout, preserve hibe, check compatible, plan writes | `:234-262` | All read-only |
| 13. Nothing to write → return | `:264` | |
| 14. `dryRun` → return the plan | `:266-273` | The UI does this first, always (`AppModel.prepareFlash`, `:2114-2143`) |
| 15. **`authorizeWrite`** | `:276` | *Before* unmount: *"if the user clicks Cancel, the iPod stays mounted"* (`:275`) |
| 16. **`Backups.save(currentBytes, reason: "before \(reason)")`** | `:280` | Mandatory, and reads back what it wrote |
| 17. `Device.unmount` | `:283` | |
| 18. `openForWrite` | `:284` | On failure: `diskutil mountDisk`, then rethrow (`:176-181`) |
| 19. Write each planned range | `:285-287` | Only ranges that differ |
| 20. `fsync` | `:288` | |
| 21. Re-read every written range, compare | `:289-292` | Failure names the backup to restore |

**Authorise → back up → unmount → write → sync → verify.** The backup is *after* the privilege prompt
and *before* the unmount, so a Cancel at the Touch ID dialog leaves both the disk and the user's
mounts untouched. Two more checks re-run at step 15's boundary on purpose: `checkNoMusicSync` runs
again because *"a sync can start while the sheet is open"* (`AppModel.swift:2170-2171`), and
`clearAlbumMixIfNeeded` edits a settings file on the volume *before* the unmount that would make the
volume unavailable (`:2172-2173`, `:2146-2155`). Ordering as a first-class concern.

### What `Backups.save` does (`Operations.swift:80-119`)

1. Parses the bytes as a `FirmwarePartition` and asserts `isVideo`; a damaged partition is saved with
   `model = "damaged"` and `damagedModel` backups **can never be restored** (`:40`, `:82`, `:87`, and the UI
   disables the button, `IPodView.swift:233`).
2. Writes `<yyyy-MM-dd HH.mm.ss> <reason>.bin`.
3. **Also writes `Original (first backup).bin` if none exists** — one permanent, never-overwritten
   anchor, which is what makes `rescueRestore` possible. A damaged partition never becomes the original.
4. **Reads each file back and compares to the data in memory** — with the reason as a comment:
   `// read back: a backup we cannot trust is worse than none` (`:105-106`).
5. Writes `<name>.bin.json`: `file, created, reason, model, mediaName, bytes, sha256, isOriginal,
   diskSize, ipodName, patches[], appVersion, appBuild, appName` (`BackupInfo`, `:5-36`).
6. Post-hoc: after *any* operation, including a failed one, `Backups.recordApp` back-fills the app
   version/build/name into every new backup that lacks it (`:56-70`, `AppModel.swift:566-573`).

Location: `~/Library/Application Support/iPodFirm/Backups/` (`AppModel.swift:375`). iPodFirm **never
deletes or overwrites a backup** (`docs/safety.md:95`) — new names every time — and `Save Firmware As…`
refuses to write into the Backups folder (`AppModel.swift:684`). The CAUTION at `docs/safety.md:97` is
worth quoting to ourselves: *"The backups contain Apple code and the state of your iPod. Do not commit
them to Git and do not share them."*

There are 5 backup reasons in the code: `manual backup`, `before flash`, `before restore`,
`before rescue`, `original`. A backup is taken before **every** flash, restore and rescue restore —
including the rescue, where the *damaged* partition is still captured first (`:357`).

### `rescueRestore`: rollback for the case rollback cannot reach

`:301-372`. The problem it solves: `flash` validates a new image against the iPod's *current*
partition; after an interrupted write there is no current partition to validate against. So the
original backup takes that role, with 7 checks (`docs/safety.md:99-112`, code at `:305-345`): the
partition must really be damaged (otherwise "Use the normal restore"); the original must exist, parse
and be `isVideo`; it must have the same partition size; its `mediaName` and `diskSize` must match the
attached disk (*"The original backup is the same file for all iPods. The disk must agree with the disk
of that backup"*, `:320`); the chosen backup must parse and be `isVideo`; it must be `checkCompatible`
with the original including an identical `aupd`; and no planned write may overlap `aupd` — if the
corruption reached `aupd`, stop and hand the user to Finder (`:347-350`).

`testBackupFlashVerifyRestore` (146 lines, on a disk image) and `testHibernationImageIsPreserved` cover
the write and the `hibe` copy; `docs/safety.md:159-172` honestly marks rescue restore as **never
tested on real hardware**, "No" for emulator, "Not recorded" for real iPod. The whole test-status table
is a good model for us: three columns (emulator / real device / dated notes), and "Not recorded" is
defined explicitly at `docs/safety.md:161` as *the research notes do not record a test* rather than as a
silent blank.

### What it does **not** do

- **No second copy anywhere else.** No cloud, no export prompt for backups (only for the open firmware
  file), no reminder that the only copy is on one Mac. If that volume dies after the flash, the restore
  story is Finder plus Apple's `.ipsw`, which erases the music (`docs/safety.md:113-132`, with the CAUTION
  at `:132`; the sheet itself opens with *"Finder erases all the music and data on the iPod. Your backups in
  iPodFirm stay on the Mac."*, `IPodView.swift:349-350`).
- **No integrity re-check of old backups.** `sha256` is *recorded* in the metadata but is never
  recomputed; `Backups.list` (`:67-78`) filters out entries whose `.bin` is missing, but does not
  detect a silently corrupted one. Restore relies on `checkCompatible`, which *does* verify osos and
  rsrc byte sums (`Device.swift:404-406`) — so corruption would be caught at restore, but only for
  those two images, and only at the worst possible moment.
- **No rollback.** There is no "undo". Recovery is *forward*: pick a backup and restore it. Two-phase
  commit, journaling, and staging the new image on the device alongside the old are all absent. For
  a raw-partition transport with a byte-sum-only boot check, that is arguably rational *(my reading,
  not a claim the repo makes)* — but it means
  an interrupted write is *always* a rescue-restore situation, and the app is honest about it:
  *"A crash or a power failure can still stop a write. Use the rescue restore."* (`docs/safety.md:30`).
- **Mitigations for that residual risk** are host-side rather than device-side: `AppModel.confirmQuit`
  refuses to quit mid-write and `beginWrite()` disables sudden termination and idle sleep
  (`AppModel.swift:576-586`, `docs/safety.md:30`).
- **It does not back up the music partition** — only the firmware partition from
  `locatePartition`. It also does not back up `hibe`: it *preserves* it in the other direction,
  copying the device's current `hibe` entry and bytes into the outgoing image
  (`preserveHibernation`, `Device.swift:472-483`) so the RAM snapshot is "never written (and never
  rolled back to a stale snapshot)".
- **It does not erase.** `replaceImage` zero-fills the tail of a shrinking image
  (`Partition.swift:466-468`) but free space is left alone, and the rsrc allocator specifically
  searches for an all-zero area, skipping old data (`findEmptyArea`, `:405-424`, with a
  left-edge-first probe explained at `:421-423`).
- **It writes only what changed.** `planWrites` diffs block-by-block (`Device.swift:488-504`), so a
  typical patch flash writes a few KB, not the partition. This shrinks the interrupted-write window,
  which is a backup strategy in disguise.
- **It never writes `aupd`, enforced four independent times**: `replaceImage` refuses the name
  (`Partition.swift:455`, *"Refusing to modify aupd: it reflashes the NOR boot flash."*);
  `checkCompatible` refuses a differing `aupd` (`Device.swift:408-410`); `fitLayout` refuses when the
  file's and the device's `aupd` bytes differ, because *"the iPod has a different firmware version, and
  the result would mix two versions"* (`:441-443, 456-460`); `planWrites` refuses a write overlapping
  the range (`:501-503`); and the protected range is recomputed from the *device's* `aupd` for a flash
  and from the *backup's* for a rescue (`Operations.swift:260, 344`). One invariant, five guards. For an
  invariant whose violation bricks the device, redundancy is the correct design, not paranoia.

---

## What transfers / what is model-specific / what to adopt as vocabulary

### Transfers (same transport family: disk-mode, raw partition write)

| Thing | Where | Why it transfers |
|---|---|---|
| **The whole of `Operations.swift`** — backup → authorise → unmount → write ranges → sync → verify, and the dry-run twin | 372 lines, **0 address literals** | It contains no model knowledge. Directly re-sizable into our injector contract (0013) |
| `DiskAccess` — four closures, `.direct` for tests, `.authopen` for real | `Device.swift:233-279` | The minimum viable mock seam; already proven in CI by `testBackupFlashVerifyRestore` |
| `BlockReader` protocol | `Device.swift:227-230` | One protocol, one implementer, exactly the right size |
| **Derive `imageBase` by reproducing the stored checksum**, refuse otherwise | `Partition.swift:132-142` | We reached the same conclusion independently on the 4G. Make it a profile *verification*, not a profile field |
| `checkCompatible` as a 7-clause comparison of new-vs-current layout | `Device.swift:378-410` | Says "the device's own layout is the spec; only these fields may differ" — the correct posture for a patched-stock installer |
| `fitLayout` — rebuild from the device's partition when the file disagrees | `Device.swift:446-470` | Never mix two builds; refuse via `aupd` equality rather than guessing a version |
| `planWrites` — diff by block, refuse overlaps with a protected range | `Device.swift:488-504` | Minimises the write window *and* protects an invariant with the same code path |
| Refusal ladder shape: **identify the other transport family positively, then the model, then parse, then compare layouts** | `Operations.checkModel` → `locatePartition` → `FirmwarePartition` → `checkCompatible` | Ordered so that "wrong device" is answered before "damaged device", explicitly to avoid offering rescue on a foreign device (`:161-164`) |
| Three-way patch detection incl. an honest `.unknown` | `FirmwareManifest.swift:67-124` | Booleans lie about hook-sharing ambiguity |
| A magic-tagged manifest appended to the image, for the *host's* benefit ("the iPod does not use the list") | `FirmwareManifest.swift:9-47` | ~110 B + 45 B/patch. The cheapest possible "what is on this device" answer over a transport with no in-band query |
| Mandatory local backup, read back after write, one permanent "Original", never deleted | `Operations.swift:80-119` | The core of ticket 0016 |
| No-root privilege model via `authopen`, descriptor caching with a liveness probe | `AuthOpen.swift` | Same macOS, same problem, already solved |
| A `safety.md` whose every limit names the enforcing function and its test | `docs/safety.md:13-33`, a 21-row boundary table | An auditable promise. Copy the table format verbatim |
| Busy-retry on unmount (5 × 2 s) and remount-after-failed-open | `Device.swift:127-163`, `Operations.swift:176-181` | macOS Spotlight fighting a raw-disk tool is our bug too |

### Does not transfer (5.5G / RetailOS 1.3 specific — structure yes, numbers no)

Every address, count and identifier in this ledger is 5G/5.5G firmware 1.3 and means nothing on our 4G:
`0xB0`; `784ae3d5…bb251`; `maxOSOSSize = 0x736800`; `patchAreaStart = 0x7358D0`; the `0x7F8000` /
`0x7FC000` / `0x7F0000` margins; Settings menu `24598`, Music menu `24440`, Sound Check key
`0x600060B7`; the eight `DarkMode` keys; all ten `FirmwareVersion` constants including `0x9ee70` and the
52-byte `stockFunction`; `albumMixOffset 0x8b` / Preferences version `0x39` / the probe at `0x191e9c`;
the whole `0x7358c0`-end-of-Apple-code map in `docs/firmware-format.md`; `HwVr 0xb0005 / 0xb0011`;
drive sizes 30/60/80 GB; `trialBase 0x800000`. Also non-transferring: the ARMv4T/ARM7TDMI clang flags
*as a 4G decision* (our silicon family is also ARMv4T per `GLOSSARY.md`, so this one probably does
transfer, but it has not been verified here); the `Settings menu 24598` declarative-menu machinery, which
needs a UI engine of the same resource format (4G mono has no `rsrc`, per ticket 0012);
`search-5g`'s byte; the `Apple_MDFW`/MBR-type-`0x0B/0x0C` partition tests as literals (our spike found
MBR entry 0 type `0x00` — confirm and generalise).

Two near-coincidences to record precisely so nobody over-reads them: the 5.5G directory lands at
partition offset `0x4200` because `dirOffset = le32(0x104) + 0x200` and the block size is 512
(`Partition.swift:154`), and our 4G spike measured `0x4200` too. **The rule transfers; the equality is
an accident of two builds that both store 512-byte-block units.** Elsewhere they diverge immediately:
the 5.5G probes image bases `[2048, 512, 1024, 4096, 0]` and takes 2048, while our 4G base is `0x200`.
Adopt the *probe-and-verify-by-checksum* rule, and put nothing in a profile that reads "dir offset =
0x4200".

### Adopt as vocabulary (do not invent our own)

- **`osos` / `rsrc` / `aupd` / `hibe` / `osbk`** — the image names, byte-reversed in the directory
  (`imageNames`, `Partition.swift:77`). Already the community's words.
- **image base** and **`devOffset`** — and the distinction between them. `imageBase` = partition offset
  of `devOffset 0` (`docs/firmware-format.md`, "The image base"). Our 0012 should use these two names
  rather than "base" and "offset".
- **STOP banner** for `{{~~  /-----\   ` and **`]ih[`** for the directory magic (`:76, :151`).
- **`vers` / model code** — *"bits 8 and up identify the model"* (`docs/firmware-format.md`, the `vers`
  row). Note the 4G reads `vers = 0x500b`, i.e. model code `0x50` = "4th Generation" in iPodFirm's own
  table — that table is prior-art confirmation of our target's identity from an independent codebase,
  and `0x70 → "Mini 2G"` gives ticket 0019 its second row for free.
- **`entryOffset` as "who owns the tail of osos"** — Apple = 0, a loader = non-zero (`:241-249`). This is
  the vocabulary ticket 0008 needs.
- **extended patch** vs **fixed-address patch** (`"load_address": "extended"`, `:344`) and **the
  extended area** — space after the end of Apple's image, 16-byte steps, rounded up to 0x800.
- **hook** (`kind ∈ word | bl | b`, with `at` / `expect` / `to`), **hook chain** (`chain`,
  `chain_default`), **symbol** (host-supplied firmware address), **byte change** — a precise, complete
  vocabulary for "editing someone else's code" that we should reuse exactly.
- **dry run** and **write plan** (`WriteRange {offset, length}`, `describe()` →
  `"0x800+0x800, 0x3500+0x1000"`) — the display format for "here is what I would touch".
- **rescue restore** as distinct from **restore** — three reasons, three code paths, one name each.
- **`.ipodpatch`** as a precedent name shape for our bundle (`.<product>patch` zip), and **`internal`** /
  **`test`** as patch visibility classes (`PatchSpec.visible`, `:174-176`) — a build step that is a
  patch but must not be user-togglable is a category we will need too.
- **"Your iPod did not change."** (`Device.swift:427`) as the standing clause in every refusal.
- **Not known** as a permitted UI state (`IPodMark.unknown`, `IPodPatchState.swift:32, :40`).

### Against `prior-art-reprise-installer.md`

| Axis | Reprise (DFU, Classic) | iPodFirm (disk-mode, 5.5G) | Reading for us |
|---|---|---|---|
| Profiles | One, `include_str!("apple.json")` at compile time | One, spread over ~45 static lets and 26 identical `targets` | **Both single-model.** Neither is evidence a profile is cheap; both are evidence a profile is *missing*. Our 0012 is genuinely new work |
| Compatibility vocabulary | `Compatibility { target, hardware_versions, bootrom_sha256 }` — an allow-list of four `HwVr` values, `can_override()` compares `package.target == firmware::current().target` | `osos_sha256` equality + model-code equality + a 7-clause layout comparison | iPodFirm's is deeper and device-derived; Reprise's is shallower but **has an override primitive, iPodFirm's patch check does not**. Take Reprise's `can_override` *shape* and iPodFirm's *checks* |
| Where the seam lives | In upstream's crates — cannot be cut from our side | Nowhere — but `Operations.swift` has no model knowledge, so it is *already* cut, just not declared | Decisive asymmetry. Reprise would need an upstream refactor to become multi-model; **iPodFirm would need ~45 constants lifted into a struct.** The second is a weekend, the first is a negotiation. This is the strongest argument yet for building our own injector with an explicit profile struct from day one |
| Model identity sites | **Five** hard-coded places (`firmware/apple.json`, `firmware.rs`, `usb.rs` `0x1223`, `img1.rs` magic `b"8702"`, `ipsw.rs::firmware_entries`) | ~45 constants, but **one model predicate** (`modelCode == 0xB0`) and one hash | iPodFirm concentrates *identity* and scatters *geometry*; Reprise scatters identity. Our profile should invert iPodFirm: one struct for geometry as well as identity |
| Mock backend | `backend.ts` `invoke()` + `createChannel()`, 18 commands, `mockBackend.ts` 139 lines + `scenarios.ts` 360 lines simulating a **whole device** | `DiskAccess`, 4 closures; `.direct` simulates a **whole disk** but no device states | Take both levels. `DiskAccess` for the injector's own tests (cheap, byte-exact), a device-level scenario mock for the shell's state machine — Reprise's idea, and the one thing that lets us build the shell with no hardware on the desk (0013) |
| Bundle hygiene | Signed + cached downloads, `TrustedKey`, `minimum_installer_version`, resumable decrypt that discards a bad partial | Zip of a folder, no signature, no hash manifest, **no schema version**; the *theme* bundle does have `format: 2` | Neither has a good answer; Reprise's is closer. Ticket 0018 should adopt Reprise's gating plus iPodFirm's `format` field, and note that iPodFirm's format-2 change existed to strip Apple bytes for licensing — a constraint our bundle inherits verbatim |
| Refusal story | Screen ladder with a "compatibility failure with a narrow override path" | 18-level ladder, 5 guards on one invariant, an opt-in override for exactly one case, and a positive identification of the *other* transport family | iPodFirm's is materially better and directly on our transport. Its Samsung/classic detection (`samsungImageHeader`) is the exact template for "this device is not merely the wrong model, it is the wrong transport family" |
| Write model | Encrypted IPSW, decrypt-resumable, IMG1, NOR write | **Never** writes NOR; block-diff writes; byte-sum only | iPodFirm's constraints are ours. Reprise's `assembly::nor_installer` / `bootrom_sha256` / `CheckId::{Dfu, Rom}` "have no PP-era meaning" — and neither does IMG1 or NOR |
| State after the product ships | Updater, `.sig`, `latest.json`, self-update | GitHub release + `UpdateCheck`, plus a `Thanks.swift` and a 216-line safety doc | iPodFirm has no self-update. Neither is a model; both are cheap |
| Licence | GPL-3.0 | **GPL-2.0-or-later** (`Info.plist` string in `build-app.sh:96`) | Both copyleft. Reading-only again; the licence question stays deferred exactly as in 0002 |

**The single sentence to carry into 0012 and 0013:** iPodFirm proves that a disk-mode injector's
*operations* are model-agnostic (372 lines, zero literals, hardware-tested, with a rescue path) and that
its *target facts* are ~45 constants plus one build hash — and that shipping a product without ever
writing the struct that joins the two is possible, profitable, and leaves a third model needing a fork
of 26 patch manifests rather than a second profile.

## Reproduce

`git clone https://github.com/TheFauxDreamer/iPodFirm` (GPL-2.0-or-later). Line numbers above were read
from the local clone at `43eda56`. Useful entry points, in the order that teaches the design:
`docs/safety.md` → `docs/firmware-format.md` → `mac/Sources/IPodFWKit/Operations.swift` →
`Device.swift` → `Partition.swift` → `Patcher.swift` (read `PatchSpec` first, lines 23-232) →
`docs/patch-system.md` → any three `patches/*/patch.json` (one with `hooks`, one with only `bytes`, one
with `options`) → `FirmwareManifest.swift` → `docs/porting.md`.

Key numbers, one place: 26 `patch.json` / 33 union keys / 169 hooks (44 `chain`, 24 `chain_default`) /
378 symbols / 27 byte changes / 21 C files 11,479 lines / 173,058 bytes of added firmware / 21
user-visible patches by default, 25 excluding `internal`, 26 on disk / **0 patches with more than one
target** / **0 lines of address literal in `Operations.swift`** / ~45 target-bound Swift constants /
**0 per-model constants separating 5G from 5.5G** / 18 refusal messages in the ladder above, quoted
verbatim, plus 15 more in the `Patcher.apply` build ladder / 4 independent
guards on the `aupd` invariant plus a fifth in `fitLayout` / 1 build hash.
