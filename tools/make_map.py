#!/usr/bin/env python3
"""One-shot generator for the wayfinder map and its child tickets.

Uses this repo's tracker convention (docs/agents/issue-tracker.md): issues/NNNN-slug.md with
frontmatter carrying id, title, labels, state, parent, blocked_by, assignee. Run once, then hand-edit.
"""
import re

MAP = dict(
    id=1,
    title="Map: patched-stock iPod firmware beyond the Classic",
    labels=["wayfinder:map"],
    state="open",
    parent="",
    blocked_by=[],
    assignee="",
    body="""## Destination

A locked core architecture decision plus an initial spec for a model-agnostic desktop installer that puts
patched-stock firmware onto any supported iPod through a per-model injector — built on our own code, with
RepriseOS's workflow and architecture copied deliberately and none of its code forked. The first target is
the iPod 4th-generation mono. The 4G firmware effort itself opens here as a research track; building it is
a handoff, not part of this map.

Done means: the open decisions below are closed, the seam is written down, the 4G target profile is
specified well enough to start, and nothing remains undecided before someone goes and builds it.

## Notes

- **Plan, don't do.** Decisions and research only. The exception is research tickets, which may be resolved
  in the session that opens them.
- **Do not fork Reprise's code.** `RepriseOS/installer` (GPL-3, Tauri + React) and `reprise-device` /
  `reprise-bundle` are prior art and a workflow model. Ledger:
  [`docs/prior-art-reprise-installer.md`](../docs/prior-art-reprise-installer.md).
- **`iPod5.5Firm` is an example, not a dependency.** Its author states they will not add models and that a
  fork is the way; its transport and safety design are the closest prior art to ours.
- Facts about the target device already gathered, read-only:
  [`docs/spike-4g-mono-device.md`](../docs/spike-4g-mono-device.md). Probe:
  [`tools/probe_firmware_partition.swift`](../tools/probe_firmware_partition.swift). Raw dump (Apple's
  firmware, never committed): `~/ipod-research/4g-mono/firmware_partition.bin`.
- Firmware research notes for other models: `../ipod-classic-firmware-research` (MIT). **Caveat found this
  session:** its published 4G mono spec does not match the attached device, so treat its offsets as
  unverified until a stock image is compared byte-for-byte.
- Skills to consult per ticket: `grilling` and `domain-modeling` for every grilling ticket; `research` for
  research tickets; `prototype` when an interface needs to be felt rather than argued.
- macOS only for v1. Hardware in hand: Classic 6G, Classic 7G, 4G mono (attached, currently
  Rockbox-bootloaded), mini 2G. In transit: 5G, 5.5G, 4G colour, nano 1G/3G/4G/5G/7G.
- Refer to maps and tickets by name, never by bare number.

## Decisions so far

<!-- one line per closed ticket: enough to judge relevance, then the link for the detail -->

- [Modularise, fork, or rebuild the installer?](0002-modularise-fork-or-rebuild-the-installer.md): build
  our own shell and injector; copy Reprise's workflow, mock-backend seam and bundle hygiene; fork nothing —
  the multi-model seam cannot be cut inside the installer because it pins Reprise's Classic-only crates.
- [Device: what the attached 4G mono exposes about its own firmware](0003-device-what-the-attached-4g-mono-exposes.md):
  disk-mode transport works on modern macOS; only `osos` and `aupd` exist (no `rsrc`); headroom is ~50 KiB
  and the 34.7 MiB tail is a hibernation area, not free space; no signature, byte-sum only; the build does
  not match the documented RetailOS 3.1.1, so no external offsets are trusted yet; `Album Artist` has no
  field, string, or sort key in this image.

## Not yet specified

<!-- in scope, but too blurry to ticket yet; graduates as the frontier advances -->

- How much of an injector is genuinely shared from PP5020 to PP5022, and where our effort stops and
  iPodFirm's already-shipped 5G/5.5G work starts. The user expects the plumbing to be reusable across
  PortalPlayer firmwares; that is untested.
- What an extension's compatibility story looks like once there is more than one model: today's Reprise
  catalog keys on one firmware build's hash and an API minor, with no model axis at all.
- Whether a boot-choice arrangement (Apple / patched / Rockbox) belongs in the design, which only looks
  cheap once the coexistence research lands — Reprise already shows the idiom.
- The metadata route if Album Artists turns out to need more than a firmware patch. The user's position is
  to keep planning for Album Artists until proven otherwise, including a Rockbox-esque route that reads
  metadata from the files themselves; the host-side database itself stays out of scope until someone
  deliberately re-opens it.
- Firmware version coverage within one model: 4G mono FamilyID 4 and 10 ship a byte-identical binary, so
  one profile may cover both, but other builds of the same generation are unmeasured.
- Windows and Linux raw-disk access, since `authopen` plus Touch ID is macOS-specific.
- Distribution and catalog hosting once two models exist, and which repo ends up holding the shell.
- What the whole thing is called. The 4G patch set in particular needs a name worth saying out loud.

## Out of scope

<!-- ruled beyond the destination; never graduates -->

- **nano 3G and the other S5L87xx models.** They are on the DFU transport Reprise already owns, and its
  source is the right starting point: `reprise-device/src/usb.rs` labels PID `0x1223` "Classic/Nano 3G
  shared ID" and the research notes report native wInd3x support for nano 3G. Deliberately left aside: the
  win this map chases is the disk-mode family, where no tooling exists.
- **RepriseOS's own firmware**, and any upstreaming of patches into it. Reprise stays a separate firmware.
- **A fork of RepriseOS/installer as our base.** Ruled on evidence, see the first decision above.
- **5G and 5.5G as shipping targets for us.** iPodFirm already ships 27 patches there on this exact
  transport; duplicating it serves nobody. Its *knowledge* about the transport is in scope as prior art.
- **Replacing Apple's firmware**, and building a host-side iTunesDB writer as a product. Patched stock
  only.""",
)

CLOSED = [
    dict(
        id=2,
        title="Modularise, fork, or rebuild the installer?",
        label="grilling",
        blocked_by=[],
        assignee="nomadhacker",
        body="""## Question

Should support for models beyond the Classic be built by modularising `RepriseOS/installer` in place, by
forking it, or by building a new shell that copies its workflow and architecture?

## Resolution

**Build our own shell and our own injector. Copy Reprise's workflow and architecture deliberately; fork
none of its code.** The audit in
[`docs/prior-art-reprise-installer.md`](../docs/prior-art-reprise-installer.md) is the evidence:

- 44% of the installer's Rust (2,144 of 4,873 lines) *is* the Classic transport — DFU, BootROM, NOR, IPSW
  decrypt, one compile-time profile — and is dead weight for a disk-mode model.
- A further ~43% (~2,097 lines) is plumbing we would rewrite anyway. The parts genuinely worth having —
  Tauri packaging, self-update, bundle verification, the extension manager — are individually small.
- **Decisive: the seam cannot be cut from inside the installer.** `src-tauri/Cargo.toml` pins
  `reprise-bundle` and `reprise-device` from the RepriseOS firmware repo at a git rev, and those crates own
  the compatibility vocabulary — `CheckId::{Dfu, Rom}`, `bootrom_sha256`, `package.target`, and
  `firmware::current()`, which is an `include_str!` of a single `apple.json`. Modularising means refactoring
  upstream's crates before anything of ours could load.
- What we do take: the `Backend.invoke(command, args)` seam with its 18 commands, the dev-only mock backend
  and its 360 lines of device scenarios (a model can be simulated before any hardware works), the screen
  ladder, the bundle hygiene (signed, cached, `minimum_installer_version` gating, resumable decrypt that
  discards a bad partial), and the patch-versus-extension split.
- Sequencing agreed in the same session: the 4G transport library and CLI first, then the GUI on top of it.
  If a working 4G firmware exists, convergence with Reprise becomes an offer worth making with something
  real in hand rather than a pitch.

Licence was raised and explicitly deferred: deciding it before deciding what we are building was judged
premature.""",
    ),
    dict(
        id=3,
        title="Device: what the attached 4G mono exposes about its own firmware",
        label="research",
        blocked_by=[],
        assignee="nomadhacker",
        body="""## Question

Read-only: what does the attached iPod 4G mono actually say about its firmware partition, the patch
headroom, the checksum rules, and which build it runs?

## Resolution

Full record: [`docs/spike-4g-mono-device.md`](../docs/spike-4g-mono-device.md). Probe:
[`tools/probe_firmware_partition.swift`](../tools/probe_firmware_partition.swift), which opens the raw
device `O_RDONLY` through Apple's `authopen` and receives the descriptor over a socketpair — no root, no
chmod, and no write path in the program.

- **The transport works on modern macOS.** MBR entry 0 (type byte `0x00`) is the firmware partition: LBA
  63, 80,262 sectors, **39.2 MiB**. `diskutil list` does not show it; `pread` reads it fine. Header banner
  `{{~~  /-----\\   `, magic `]ih[` at 0x100, format version 3, **block size 512**, image directory at
  partition offset `0x4200`, **image base `0x200`** — proven, because the osos byte-sum at that base
  reproduces the stored directory checksum exactly.
- **Only two images: `osos` and `aupd`.** There is **no `rsrc`** on this model, so the 5.5G's trick of
  moving `rsrc` to create patch room does not exist here.
- **Headroom is about 50 KiB.** The gap between the end of Apple's code and `aupd` is `0xc448` = **50,248
  bytes**. The 34.7 MiB tail past the last image is **not free space**: 88.5% non-zero, 3.7% of sampled
  4 KiB blocks all-zero, non-zero from the first byte. That is the hibernation area; treating the tail as
  headroom would corrupt it.
- **This device already carries a boot loader.** `entry = 0x357000` is non-zero and past it sits a Rockbox
  chain loader (`Loading Rockbox...`, `Loading original firmware...`, `Loading Linux...`, `/linux.bin`,
  `Can't load rockbox.ipod:`, `Hold switch on!`). It has consumed 50,040 of the 50,248 bytes, leaving 208.
- **No signature. Plain 32-bit byte sum per image**, and the stored sum matches the *loader-modified*
  image, so the previous writer recomputed it. The only boot-time guard is that sum: a wrong length or sum
  is a non-booting iPod that must be recovered by rewriting, not by any rollback the device can do.
- **Build identity unresolved, and it gates reuse.** `vers = 0x500b` on both images. The dump does not match
  the research repo's documented 4G mono RetailOS 3.1.1 (4,605,440 bytes, SHA-256 `9c959c47…`). Consistent
  with a 3.1.1 image whose length field was rewritten — `entry` is 584 bytes past the stock length, and
  `0x4400 + 0x356db8 + 0x109448` is exactly 4,605,440 — but unproven. Until a stock image is compared
  byte-for-byte, no address from anyone's research can be trusted on this device. That is
  [Which RetailOS build is on this device](0004-which-retailos-build-is-on-this-device.md).
- **`Album Artist` has no field, no string, no sort key here**: `AlbumArtist`, `AART`, `MPAA`, `sort`,
  `Grouping`, `Compilation`, `SoundCheck` all absent, while `iTunesDB`, `Podcast` (37) and `Composer` (5)
  are present. EQ is presets only: `Bass Booster`, `Treble Reducer`. Both `PP5020` and `PP5022` strings sit
  in one osos, so one binary carries two silicon revisions.""",
    ),
]

OPEN = [
    dict(id=4, label="research", blocked=[],
         title="Which RetailOS build is on this device, and where is the matching stock image?",
         body="""## Question

The dump does not match the documented 4G mono RetailOS 3.1.1 (`4,605,440` bytes, SHA-256 `9c959c47…`).
Which build is actually on the device, and can we obtain Apple's stock image for it, so that offsets — ours
or anyone else's — mean something?

Needed: every version-identity signal available (the directory's `vers = 0x500b`, the loader's
`IPOD version: 0x%08x`, anything readable in `aupd`, the model code conventions used by other projects);
whether `iPod_4.3.1.1.ipsw` and the other FamilyID 4 and 10 builds are still fetchable from Apple or a
mirror; and a byte-for-byte comparison of a stock image against
`~/ipod-research/4g-mono/firmware_partition.bin` at base `0x200`, devOffset `0x4400`. Settle the stock
length: `0x356db8` versus the 4-KiB-aligned `0x357000`, and what the 584 bytes in between are."""),
    dict(id=5, label="research", blocked=[],
         title="How far can osos grow on a 4G mono: the boot code's size test and the hibernation tail",
         body="""## Question

The gap before `aupd` is 50,248 bytes. Can a patch set legitimately go beyond it, and what is the ceiling?

On the 5.5G, the reset code near osos+0x308 compares the end of the image against `0x800004`, giving an 8 MB
ceiling, and everything below `0x7F8000` is usable. Find the equivalent test in this image (dump at
`~/ipod-research/4g-mono/`), establish what `load = 0xffffffff` on the osos entry means, whether `aupd` can
be relocated at all, and whether the hibernation area can be claimed or merely survived. This sets the
budget for every feature and every bundle-format decision downstream."""),
    dict(id=6, label="research", blocked=[],
         title="Write and recovery: how a patched image gets onto a 4G mono, and how a bad one gets undone",
         body="""## Question

Reading is proven. What does writing require, and what happens when it goes wrong?

Cover: whether a block-level rewrite of osos with recomputed length and byte sum is sufficient on this
model; whether `aupd`, the disk-mode updater, must be involved at all; whether the volume must be unmounted
during the write and what macOS does to a mounted foreign partition; whether the write must avoid the
hibernation area entirely; and what recovery looks like when the sum or length is wrong — is disk mode still
reachable, does an Apple restore for FamilyID 4 or 10 still work from a modern Mac, and over what cable?
The user confirms the device connects and mounts over USB-C, formatted HFS+ or FAT32."""),
    dict(id=7, label="research", blocked=[],
         title="Album Artists end to end on a 2004 database",
         body="""## Question

The user wants Album Artists as the proof that this effort is viable. The device image contains no
`Album Artist`, `AlbumArtist`, `AART`, `MPAA`, `sort`, `Grouping` or `Compilation` string at all. Is the
feature possible, and if so, where does the work sit?

Establish: the iTunesDB schema version and record structure this firmware reads; whether any reserved or
spare field could carry an album-artist grouping; what iTunes of the era wrote versus what modern managers
write; whether a patch could derive the grouping at import or browse time instead — the route the user
prefers, reading metadata from the files themselves in a Rockbox-esque way; and what the host side would
have to do, given the host database is out of scope unless this ticket forces a re-opening. Deliverable is
a go or no-go **for this model**, plus the cheapest alternative that still proves the pipeline if no-go."""),
    dict(id=8, label="research", blocked=[],
         title="Rockbox coexistence on disk-mode models: what the loader owns and what refusing costs",
         body="""## Question

Decide whether v1 coexists with an installed Rockbox or refuses such devices — and back it with device
evidence, since the user's own 4G mono is already a dual-boot device.

From the dump and Rockbox's sources: where ipodpatcher writes its loader on 1G–5G; how the chain loader
hands off to Apple's OS (the strings `Loading original firmware...` and `Can't load apple_os.ipod:` imply it
loads Apple's image by name from the disk); what a patched osos does under that loader; whether a
patched-stock image can be installed *under* an existing loader instead of replacing it; and how common the
overlap is on a model Rockbox supports this well. iPodFirm refuses outright; is that right when the device
in front of us already boots through a loader?"""),
    dict(id=9, label="research", blocked=[],
         title="Toolchain: building code that runs in place on a PP5020",
         body="""## Question

What does it take to compile hook code that executes inside this osos image at a fixed absolute address?

Pin the compiler invocation and target flags for ARMv4T / ARM7TDMI, no FPU, no MMU, ARM and Thumb with
interworking; the relocation set a hand-rolled linker must resolve; the load-address model (the dump shows
osos loading at `0x10000000` and running at addresses equal to image offsets); and the runtime caveats — on
5.5G, patch code could only see a 32 KiB SDRAM window. Confirm what is actually usable on an Apple-silicon
Mac, and whether the pinned Rockbox GCC 9.5.0 toolchain that Reprise uses is reachable for an ARMv4T target.
Deliver a described compile-and-link spike, not a build system."""),
    dict(id=10, label="research", blocked=[],
         title="How the 4G mono's UI is built: menus, settings and strings without rsrc",
         body="""## Question

The 5.5G's resource signatures `BMap`, `View` and `TCmd` return **zero hits** in this image, while `Str`,
`Menu` and `Type` appear and `Pixo` appears 16 times. So the resource and UI mechanism documented for the
Video does not transfer, even though the transport does. What is this generation's mechanism?

Map the resource blocks in the dump, find the menu and settings tables, establish how a settings item or a
main-menu entry is added on this generation, and how far the 4-level greyscale display constrains what can
be drawn. This is the plumbing every user-visible feature needs — including whatever Album Artists turns
into."""),
    dict(id=11, label="research", blocked=[5, 9, 10],
         title="What an extension ABI would cost on this model",
         body="""## Question

Reprise separates patches (core functionality and bug fixes) from RVX extensions (plugins such as
crossfeed), and the user wants that separation kept. On ~50 KiB of headroom, is a runtime extension ABI
affordable at all, or is everything a patch in v1?

Quantify the resident cost of Reprise's RVX core on the Classic — 224 hook slots, a 161-entry site table, a
loader applying `R_ARM_ABS32` relocations, `RVX_FIRMWARE_ID` as the first four bytes of the OSOS image hash —
what the equivalent weighs here, whether ARMv4T versus the Classic's ARM926 changes the ABI shape, and
whether the catalog's current gate (`firmware_id` plus API major/minor, no model axis) could ever describe a
second model."""),
    dict(id=13, label="grilling", blocked=[4],
         title="Target profile: what identifies a model and its firmware",
         body="""## Question

Define the unit of reuse. What must a target profile carry — image identity and hash, image base, directory
location and block size, load address, where Apple's code ends, where the free space is, `vers` and model
code, screen, RAM, silicon — and where does the boundary fall between profile, injector and patch set?

The dump gives the PP-era shape: two images, no `rsrc`, block size 512, base `0x200`, `vers = 0x500b`, and
one osos carrying both `PP5020` and `PP5022` drivers. Decide whether "OS family" is a real unit of reuse or
whether a profile is always per-model-per-build, and what happens when a second firmware version of the same
model shows up. Resolve the glossary's two-field rule (silicon family versus transport family) against
whatever this ticket concludes."""),
    dict(id=14, label="grilling", blocked=[6, 13],
         title="The injector contract: what a model backend must implement, and what PP-era models share",
         body="""## Question

Write the interface the shell talks to, and no more. Minimum plausible surface: detect and identify, read and
back up, plan a write, write, verify by read-back, restore, refuse.

Decide where the seam sits relative to the shell's state machine; whether one injector serves the whole
disk-mode family (1G to 5.5G, mini, nano 1G) with per-model profiles, or one injector per model; how a
DFU-transport model would fit the same contract later without pretending we support it now; and exactly what
the mock backend must simulate so the shell can be built with no hardware on the desk. The user's hypothesis
is that injector plumbing is reusable across PortalPlayer firmwares — test that against the two-field rule
in `GLOSSARY.md`."""),
    dict(id=15, label="grilling", blocked=[5, 10],
         title="Free-space policy: what a 4G patch set may claim",
         body="""## Question

Given the ceiling that [ticket 5](0005-how-far-can-osos-grow-on-a-4g-mono.md) establishes, decide what a patch
set may use and what it must never touch: the 50 KiB gap only, moving `aupd`, anything under a boot-code
size test, the hibernation area (almost certainly never). Also settle the per-patch budget, what happens
when the budget runs out, and whether a resident payload with hook slots is affordable at all or v1 is byte
patches and small hooks only."""),
    dict(id=16, label="grilling", blocked=[11, 15],
         title="Patch versus extension split for the PP-era set",
         body="""## Question

Which capabilities are patches and which are extensions on this model, given the free-space verdict. Settle
whether v1 ships any extension mechanism at all, what the split means for the bundle format, and how an
extension's compatibility is stated when today's catalog keys on one firmware build's hash with no model
axis."""),
    dict(id=17, label="grilling", blocked=[6, 8],
         title="Backup, refusal and restore promise for a disk-mode device",
         body="""## Question

There is no signature and the only boot-time check is a byte sum, so the installer's own promise is what
protects a user. Decide what must be backed up before any write and where it lives; which conditions cause a
refusal (unknown build identity, boot loader present, low battery, unreadable partition, unexpected
geometry, hibernation area in the way); whether an override path exists and what it costs; what the rescue
story is when a write goes wrong over USB-C on a machine with no FireWire; and what "restore to stock" means
when the stock image has to come from Apple or a mirror."""),
    dict(id=18, label="grilling", blocked=[14],
         title="Shell workflow: the screens and state machine for a device that never enters DFU",
         body="""## Question

Copy Reprise's workflow as far as it fits. Decide the screen ladder for a disk-mode device; the state machine
that replaces `deviceChecks.ts` and `installation.ts`; which of the 18 command names survive unchanged and
which must change; what the mock backend simulates; and how a compatibility failure explains itself when the
model is simply unknown. macOS only for v1 is accepted."""),
    dict(id=19, label="grilling", blocked=[4, 13],
         title="Bundle format and trust: what a package carries when the image is not encrypted",
         body="""## Question

The Classic's bundle ships recipes and rebuilds per device, because identity is personalised and the image is
encrypted on the wire. A 4G mono image is neither. Decide what a bundle contains — a full patched image, a
patch recipe applied to a stock image the user supplies, or both; where the stock image comes from; what is
signed and by whom; and how the shell proves that what it is about to write is what it verified."""),
    dict(id=20, label="grilling", blocked=[13, 14],
         title="Mini 2G as the second profile: what the seam actually costs",
         body="""## Question

The user has a mini 2G in hand and chose it as the second model if the multi-model route is taken. Spec the
second target profile *without shipping it*: which profile fields change, whether the same injector works
unchanged, what the smaller greyscale screen and different resource layout demand, and whether the answer
proves the seam is a profile seam or exposes it as per-model research with shared plumbing. The user's own
hardware makes this testable rather than theoretical."""),
    dict(id=22, label="grilling", blocked=[],
         title="Name the 4G patch set and fix the repo layout",
         body="""## Question

The umbrella work lives in `ipod-multi-model-project`; the 4G firmware will want its own repo, "with a clever
name", and the shell's home is still open. Pick names for the patch set and the shell, and record where the
map, the spec, ADRs, target profiles and injector code each live."""),
    dict(id=23, label="task", blocked=[13, 14, 15, 16, 17, 18, 19, 20, 22],
         title="Assemble the first-target spec and the handoff",
         body="""## Question

Collect the settled decisions into the initial spec the destination calls for: the architecture decision, the
target profile, the injector contract, the free-space policy, the patch/extension split, the safety promise,
the shell workflow, the bundle format, and the first feature with its acceptance test on real hardware. An
initial spec, not a complete one — it may name the research that still has to land."""),
]


def slug(title):
    s = title.lower()
    s = re.sub(r"[?:,!?]", "", s)
    s = re.sub(r"[^a-z0-9]+", "-", s).strip("-")
    return s[:64]


def front(ticket, labels):
    blocked = "[" + ", ".join(f"{b:04d}" for b in ticket["blocked_by"]) + "]"
    parent = f"{ticket['parent']:04d}" if ticket["parent"] else ""
    return (
        "---\n"
        f"id: {ticket['id']:04d}\n"
        f"title: {ticket['title']}\n"
        f"labels: [{', '.join(labels)}]\n"
        f"state: {ticket['state']}\n"
        f"parent: {parent}\n"
        f"blocked_by: {blocked}\n"
        f"assignee: {ticket['assignee']}\n"
        "---\n\n"
    )


written = []
map_ticket = dict(MAP)
map_ticket["parent"] = ""
open(f"issues/{MAP['id']:04d}-{slug(MAP['title'])}.md", "w").write(
    front(map_ticket, MAP["labels"]) + MAP["body"]
)
written.append(f"issues/{MAP['id']:04d}-{slug(MAP['title'])}.md")

for t in CLOSED:
    ticket = dict(id=t["id"], title=t["title"], state="closed", parent=1,
                  blocked_by=t["blocked_by"], assignee=t["assignee"])
    name = f"issues/{t['id']:04d}-{slug(t['title'])}.md"
    open(name, "w").write(front(ticket, [f"wayfinder:{t['label']}"]) + t["body"])
    written.append(name)

for t in OPEN:
    ticket = dict(id=t["id"], title=t["title"], state="open", parent=1,
                  blocked_by=t["blocked"], assignee="")
    name = f"issues/{t['id']:04d}-{slug(t['title'])}.md"
    open(name, "w").write(front(ticket, [f"wayfinder:{t['label']}"]) + t["body"])
    written.append(name)


import glob as globmod, os as osmod
# Second pass: rewrite every (NNNN-....md) link to the real filename for that id,
# because slugs are truncated and hand-written links cannot be trusted.
by_id = {}
for name in globmod.glob("issues/[0-9]*.md"):
    m = re.match(r"issues/(\d{4})-", name)
    if m:
        by_id[m.group(1)] = osmod.path.basename(name)

for name in globmod.glob("issues/[0-9]*.md"):
    text = open(name).read()
    def fix(match):
        target = by_id.get(match.group(1))
        return f"({target})" if target else match.group(0)
    fixed = re.sub(r"\((\d{4})-[a-z0-9-]*\.md\)", fix, text)
    if fixed != text:
        open(name, "w").write(fixed)

for name in sorted(globmod.glob("issues/[0-9]*.md")):
    print(name)

