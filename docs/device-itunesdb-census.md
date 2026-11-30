# Census: album artist is already on the device

> **Findings only.** Measured read-only, and true whatever the firmware effort turns out to be.
> The 4G firmware effort has no defined target yet, so nothing in this file is a design decision;
> see [Direction for the iPod 4G firmware effort](../issues/0029-direction-for-the-ipod-4g-firmware-effort.md).
> Installer decisions live in [architecture-installer.md](architecture-installer.md).
The database on the attached 4G mono, read directly. 2026-11-27, read-only file access.
`iPod_Control/iTunes/iTunesDB`, 10,630,965 bytes, SHA-256 `1b764796…`, 5,500 track records. The library is
written by ZenPod (`iTunesDB.zenpod-backup`, `iPod_Control/iOpenPod`), not iTunes.

**Why it matters:** Album Artists was assumed to need host-side work, which the map rules out of scope. It does
not. **Kind 22 (album artist) is present on all 5,500 tracks and kind 29 (sort album artist) on 5,368.** The
firmware skips those kinds because it does not know them, so the feature is a firmware patch and nothing else.

## The format, from the implementation that writes it

`iPod5.5Firm/mac/Sources/IPodFWKit/ITunesDB.swift` writes and reads this generation's database and is the
authority for the framing:

- the file **starts with `mhbd`**, not `mhdh` — `w.tag("mhbd"); w.u32(244); …`, header size 244. There is no
  top-level `mhdh` and no `hdat`/`mhdr`/`mhgl` trailer in this flavour, so a scan written against the classic
  layout finds nothing.
- string elements: `w.tag("mhod"); w.u32(24); w.u32(40 + body); w.u32(kind); w.zeros(8)` then a 16-byte payload
  and UTF-16LE text. So `size == 24 + 16 + textLen`, `kind` at `+12`, text length at `+28`, text at `+40`
  (absolute file offsets within the element).
- 88,301 `mhod` elements validate against `size == 24 + 16 + textLen`; 11,227 byte sequences contain the magic
  but are not elements.

## Kind numbering, with the source for each label

Sourced from writers, not inferred:

| kind | meaning | source |
|---|---|---|
| 1 | title | `stringMHOD(1, t.title)` |
| 2 | path | `stringMHOD(2, t.path)` |
| 3 | album | `stringMHOD(3, t.album)` |
| 4 | artist | `stringMHOD(4, t.artist)` |
| 5 | genre | `stringMHOD(5, t.genre)` |
| 6 | file kind | `stringMHOD(6, "AAC audio file")` |
| **22** | **album artist** | `stringMHOD(22, t.albumArtist.isEmpty ? t.artist : t.albumArtist)`; iPodFirm's `patches/album-artists/patch.json` hooks `hook_mhod22` |
| 23 | sort artist | `MHOD_SORT_ARTIST = 23` in Reprise's `payload/album_artist.c` |
| **29** | sort album artist | `MHOD_SORT_ALBUM_ARTIST = 29`, same enum |

Inferred from value equality in this file only, not cited: 12 composer (matches the `Composer` firmware string
and the Composers browse screen), 27/28/30 sort title/album/composer, 39 copyright (values begin `℗`), 19/20
show name and GUID, 200–204 ZenPod's podcast extras. Treat these as unconfirmed; the ones above are not.

## Census

| kind | count | kind | count | kind | count |
|---|---|---|---|---|---|
| 1 title | 5,513 | 12 composer | 4,985 | 23 sort artist | 5,368 |
| 2 path | 5,500 | 19 | 5,500 | **29 sort album artist** | **5,368** |
| 3 album | 5,500 | 20 | 5,500 | 27 sort title | 5,366 |
| 4 artist | 5,500 | **22 album artist** | **5,500** | 28 sort album | 5,368 |
| 5 genre | 5,500 | 6 file kind | 5,500 | 30 | 4,972 |
| 39 | 5,466 | 200–204 | 590/585/572/7/7 | | |

One track record, elements in file order, kinds resetting at each record boundary:

```text
0x02d366 kind  1  '"5150"'            0x02d54a kind 12  'Alex Van Halen, Eddie Van Halen, …'
0x02d39a kind  4  'Van Halen'         0x02d5ee kind 23  'Van Halen'
0x02d3d4 kind  3  '5150 (Remastered)' 0x02d628 kind 27  '"5150"'
0x02d41e kind  5  'Hard Rock'         0x02d65c kind 28  '5150 (Remastered)'
0x02d458 kind 19  ''                  0x02d6a6 kind 29  'Van Halen'   <- sort album artist
0x02d480 kind 20  ''                  0x02d6e0 kind 30  'Alex Van Halen, …'
0x02d4a8 kind 22  'Van Halen'         0x02d784 kind 39  '℗ 1986, 2023 Warner Records…'
                     <- album artist, already on the disk
```

## What this settles

- [Album Artists end to end on a 2004 database](../issues/0007-album-artists-end-to-end-on-a-2004-database.md)
  is a **go**, as a firmware patch only.
- Host-side database writing stays out of scope, and stays cheap: the tag is already written by the sync tool
  the user already runs.
- Kinds 22 and 29 are above the 4G's dispatch ceiling of 17, which is why the firmware never saw them and why
  no field has to be repurposed to use them. The skip path is the hook site — see
  [the mechanism research](research/album-artists-2004-database.md).
- Other kinds the firmware skips and could surface with the same hook: 19, 20, 39, 200–204. Untriaged.
