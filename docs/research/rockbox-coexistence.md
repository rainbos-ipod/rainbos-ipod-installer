# Research: Rockbox coexistence on a 4G mono

> **Findings only.** Measured read-only, and true whatever the firmware effort turns out to be.
> The 4G firmware effort has no defined target yet, so nothing in this file is a design decision;
> see [Direction for the iPod 4G firmware effort](../../issues/0029-direction-for-the-ipod-4g-firmware-effort.md).
> Installer decisions live in [architecture-installer.md](../architecture-installer.md).
Ticket: [0008](../../issues/0008-rockbox-coexistence-on-disk-mode-models-what-the-loader-owns-and.md).
Read-only. Evidence: the dump; `ipodpatcher.c`; `download.rockbox.org/bootloader/ipod/`;
`iPod5.5Firm`.

## (a) install and uninstall

`add_bootloader` (`ipodpatcher.c:881`) appends the loader **inside** osos: `entry = align_up(len,512)`, or the
existing entry; loader bytes at `devOffset+entry`; colliding images pushed by `diskmove`; then
only osos's directory entry is rewritten — `len = entry+loader_len` (+16), `entryOffset` (+24), `chksum` =
byte sum over the whole span (+28), `+36 = 0xffffffff` (`:1084`). Here `entry 0x357000 = align_up(0x356F14)`,
stock 3.1.1's own length (0005/0006), and `0x12A7E46E` is the exact sum over `[0,len)`. The 49,456
bytes at `0x4600+0x357000` are **byte-identical** to `bootloader-ipod4g.ipod` (md5 `b1d4d4a5…`): untouched
stock 3.1.1 plus the release v4.0 chain loader. `delete_bootloader` (`:1110`) is our uninstall precedent:
re-sum the first `entry` bytes, write `len = entry`, `entry = 0`, `chksum`; no erase, nothing moved back,
`+36` never restored. Detection: `entry != 0` (`:816`).

## (b) the handoff bypasses our image

The loader boots Apple's OS **by filename, off the FAT volume**: `Loading original firmware...` →
`apple_os.ipod` → `apple_os.ipod loaded.`, validated by `.ipod` header and `portalplayer`, else `Can't load
apple_os.ipod:` / `No RetailOS detected`. Its ATA/MBR/FAT read-write driver (`flush_fat_sector()`) takes
`rockbox.ipod` from `/.rockbox/%s`; no other route to Apple's code appears in the binary. Who writes
`apple_os.ipod` is unverified, and it is a snapshot either way. **A patched osos under the loader does
not run.**

## (c) under an existing loader

Mechanically yes: keep `[entry,len)` byte-for-byte, keep entry, fix `len`/`chksum`; room exists — 166,096
bytes below the `0x390000` ceiling if `aupd` moves (0005). It fails on ownership: Rockbox's *update* reuses
our entry and writes the loader over our growth, its *uninstall* sets `len = entry` and truncates that
growth, so a routine Rockbox update silently corrupts a coexistent patch. Keeping the patch reachable would
also mean rewriting `apple_os.ipod` on every install.

## (d) iPodFirm

`refuseRockbox` stops a flash when osos's `entryOffset != 0`: a flash "replaces osos, which holds the boot
loader, and the iPod possibly does not start" (README §Rockbox; `safety.md:18`). Not a wall —
`allowRockboxFlash`, off by default and armed only after an accepted warning, flashes anyway; a backup
precedes every flash and **restore never refuses**. The reasoning transfers: same transport, loader inside the
image we rewrite.

## (e) cost of refusing

Unmeasurable here (rockbox.org stats are bot-walled). ipod4g is still built (nightly 2026-10-18), the loader
is one click, and every 4G mono in this kit (n=1 — our attached device) is already loader'd. But our buyer
kept Apple's UI and Finder sync: refusal costs the overlap, not the market.

## What this settled for the installer

v1 preserves nothing and refuses nobody. Detect (`entry != 0`), report the loader (span + hash into the
backup), refuse to **write** until one-touch consent to remove it — after a verified whole-partition backup,
which already holds Rockbox and reverses the removal (0006). *This removes your Rockbox boot loader; reinstall
it with Rockbox Utility or restore the backup.* Read, backup, verify and restore keep working on loader'd
devices. Ruled in [ticket 0008](../../issues/0008-rockbox-coexistence-on-disk-mode-models-what-the-loader-owns-and.md)
and carried into [architecture-installer.md](../architecture-installer.md); everything below this heading is
mechanism detail, and beyond the consent gate nothing there is adopted.

## Detection, as adopted

Parse, do not preserve. Probe returns `appleCodeLen` (= entry) and `loader` (absent, or span + hash). The
write path gates hard: `entry != 0` without consent aborts (borrow the stop code `rockbox`); with consent,
write `entry = 0` and assert the loader bytes are gone. Never read `+36` as loader evidence. Out of v1:
loader relocation, `apple_os.ipod` shadowing, loader-preserving writes. If reopened, the precedent is the nano
2G path (osos→osbk plus a second image, one of the 8 free directory slots here), needing a second 3.4 MiB copy
where the 34.7 MiB tail is spoken for (0005): a dead end here.
