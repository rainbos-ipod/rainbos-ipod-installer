# Research: Album Artists end to end on a 2004 database

> **Findings only.** Measured read-only, and true whatever the firmware effort turns out to be.
> The 4G firmware effort has no defined target yet, so nothing in this file is a design decision;
> see [Direction for the iPod 4G firmware effort](../../issues/0029-direction-for-the-ipod-4g-firmware-effort.md).
> Installer decisions live in [architecture-installer.md](../architecture-installer.md).
Ticket: [Album Artists end to end on a 2004 database](../../issues/0007-album-artists-end-to-end-on-a-2004-database.md).
2026-11-27, read-only. Stock `~/ipod-research/4g-mono/stock/Firmware-4.3.1.1`, byte-identical to the device's
Apple code; capstone ARMv4; compared against `iPod5.5Firm` and `repriseos`.

**Coordinates.** Image offset 0 is file offset `0x4600` (`devOffset 0x4400` + image base `0x200`); runtime
address is `0x10000000 + image offset`. Published offsets in `ipod-classic-firmware-research` are `+0x800` from
these — subtract `0x800`. Offsets below are ours.

## Answer

**Go, and it is a firmware patch only — no host-side work.**

The value is already in the database. The device's own `iTunesDB` carries mhod **kind 22 (album artist) on all
5,500 tracks** and **kind 29 (sort album artist) on 5,368**: [census](../device-itunesdb-census.md). Apple's
2004 importer stops understanding at kind 17 and skips anything higher by seeking past it with the element's own
size field, so the tag has been on the device, unread, the whole time. That is precisely the condition
RepriseOS and iPodFirm both started from, and neither one touches the host to solve it.

## How the two prior implementations do it

Both intercept the elements Apple discards, keep their own side table, and reuse the native Artist browser.

**RepriseOS** (`payload/album_artist.c`, Apple 2.0.5): `cfw_album_artist_import()` runs on the ignored kinds,
decodes the string through `osos_itunes_import_string()` into Apple's own string cache, and files values into a
256-bucket hash index keyed by the record's persistent id (`record + 0x110`), with columns for album artist,
sort album artist and sort artist. `cfw_album_artist_filter_hook` and a record hook then drive browse and sort.
Its enum fixes the kinds: `MHOD_SORT_ARTIST = 23`, `MHOD_SORT_ALBUM_ARTIST = 29`, plus plain album artist.

**iPodFirm** (5.5G, osos sha256 `784ae3d5…`): eight hooks and 3,688 bytes of code. A `b` at `0xd7ea0` to
`hook_mhod22` with `mhod_done` at `0xd821c`, then hooks for track load, index build, filter text, activate,
reset and clear, plus three rebuilt menus. **Those addresses are inside the 5.5G image and mean nothing for the
4G**, which is a different binary; the `+0x800` rule applies only to `ipod-classic-firmware-research`'s 4G spec.
What transfers from iPodFirm is the *shape*: which kinds of sites a complete feature needs. Our own 4G sites are
the offsets given below. `ITunesLibrary.swift` writes the DB it tests against with
`stringMHOD(22, albumArtist.isEmpty ? artist : albumArtist)`, so a listener on 22 sees a value for every track
even when the tag is absent.

Because both assume kind 22 is present, the question that decided this ticket was whether a modern database
carries it on a 2004 model. It does, and ZenPod writes it here.

## What the 3.1.1 importer actually does

Tags in this generation, both byte orders (`mhbd`/`dbhm` paired): `mhbd mhsd mhlt mhit mhod mhlp mhyp mhip`. No
`TLEN`, `TLIB` or TARDIS string — classic element table, not the modern element list.

Tolerance for the unknown is real, which is what makes the patch a hook rather than a rewrite:

- `mhsd` reads `0x60` header bytes and seeks past the rest; unknown section types are skipped whole at `0xb73dc`.
- `mhit` reads only `0xF4` header bytes (`0xb690c`), seeking `hlen − 0xF4`.
- `mhbd` is gated on major version ≤ 1 (`0xb72b4`; stock is 1.19).
- Dispatch at **`0xb6c14`**: `cmp r0,#0x11` with an 18-entry `b` table at `0xb6c20`. Kept: 1 title, 2 path,
  3 album, 4 artist, 5 genre, 6 file type, 7–10, 12, 13, 14, 17. Skipped: 0, 11, 15, 16 and **everything ≥ 18**,
  via the default path at **`0xb6ec4`**, which seeks to the element end and continues silently. That path is the
  hook site.
- Below 18 the kinds are reached by a binary search that **fails without skipping**, so 15, 16 and 17 cannot be
  repurposed. 22 and 29 need no repurposing: Apple already ignores them.
- Each kept string lands in a fixed slot of a per-field pool (`trackdata + 0xb0 + 0x2c·k`) — one slot per type,
  **no spare field**, which is why both prior projects keep a side table instead of a slot on the record.
- Kind 12 is the composer behind **Music > Composers** (`0x1b3644`); kind 13 (grouping on the 5.5G) is parsed
  although no `Grouping` string exists here.
- `trk`/`mhit` element 2 is 212 bytes with 748 bytes spare after the fields — room for our own `u32` string-id
  slot if we want one on the record rather than in a side table.
- Browse sorting reads fixed record offsets (`trk+0x18`, `trk+0x24`, `trk+0x30`), so a compare-filter plus
  record hook is a plausible shape, not a chosen one. The `0x80ff8000` string base claimed here in an earlier pass is **not**
  referenced anywhere in the image: the browse filter is a field-mask descriptor, not a raw string-table walk.
  See [album-artists-hook-sites.md](album-artists-hook-sites.md).

There is no album-artist string, menu or sort key in the firmware: `AlbumArtist`, `AART`, `MPAA`, `sort`,
`Grouping`, `Compilation`, `SoundCheck` and `Normalization` are all absent from osos. So a browse entry needs UI resources,
and how this generation builds menus and settings is not established.

## Why the file-tag route is not the answer here

No `TIT2 TPE1 TALB TPE2 aART ©ART moov ftyp` anywhere in the image. The lone `ID3` at `0x1e3348` sits beside
`AIFF` and `WAVE` as a container *name*, not a reader. Files are opened outside playback (Notes, Voice Memos,
Play Counts) so reading them is not forbidden, but it means writing ID3v2 **and** MP4 `ilst` parsers from
scratch, plus path translation and a rescan per load, to obtain what the database already holds. Dead end
relative to reading kind 22.

## Size, for scale

Prior art gives a rough order of magnitude rather than a budget: one shipped implementation of this feature is
3,688 bytes of code plus hooks. The address space available over a stock image is 233,716 bytes, about 228 KiB,
and about 180 KiB on the development device ([size ceiling](osos-size-ceiling.md)). Which portion any one
feature may take is unruled, and depends on how the image is built and whether payload lives in the image at all.

## What is established and what is not

Established: the importer discards kinds 22 and 29, and the dispatch and skip paths are located in [the hook-site
map](album-artists-hook-sites.md), which records sixteen verified patch points with instruction-word anchors.

Not established: how this generation builds menus, settings and strings, so the cost of a browse entry is
unknown; how much memory is free at run time for an index; whether an index should key on sort album artist (29)
or artist (23), which the two prior implementations answer differently; and whether this feature is what the
firmware effort should build first, which
[the firmware story](../../issues/0029-direction-for-the-ipod-4g-firmware-effort.md) has to decide.

**Cheapest possible demo, if one is ever wanted:** the host writes the album-artist string into kind 12 and
stock firmware lists it under Music > Composers with zero firmware bytes — a relabel only. It is a trick, not a
feature, and it is no longer needed to make Album Artists viable.
