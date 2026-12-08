# Issue tracker

This repo uses a local Markdown tracker.

## Layout

- `issues/<group>/NNNN-slug.md`: one issue per file, numbered sequentially across all groups, so an id is unique
  wherever the file lives.
- Groups are directories: `initial-research/` holds the installer decisions, the firmware direction and the
  RainbOS 4G map with its tickets; `features/` holds research for features after Album Artists, and the RainbOS 4G
  MVP map (0065) with its emulator and player tickets;
  `installer-app/` holds the tickets that build the installer app; `distribution/` holds the tickets that prepare
  and publish the repositories and releases (from 0130).
- A map is an issue labelled `wayfinder:map`. Its children list is kept by hand.
- Tickets are child issues with `parent: NNNN` in frontmatter; a ticket outside any map leaves `parent` empty.

## Frontmatter

```yaml
---
id: 0001
title: Short title
labels: [wayfinder:map]
state: open          # open | closed
parent:              # map id for tickets; empty for the map
blocked_by: []       # list of issue ids
assignee:            # dev driving the ticket; empty = unclaimed
---
```

## Labels

Wayfinder issues carry exactly one `wayfinder:` label:
`wayfinder:map`, `wayfinder:research`, `wayfinder:prototype`,
`wayfinder:grilling`, `wayfinder:task`.

## Wayfinding operations

- **Map**: an open issue with `wayfinder:map`.
- **Frontier**: open child issues with every `blocked_by` id closed and
  `assignee` empty.
- **Claim**: set `assignee` before working.
- **Resolve**: append `## Resolution`, set `state: closed`, and add one line
  to the map's `## Decisions so far`.
- **Block**: list the blocker ids in `blocked_by`; a ticket is unblocked when
  all are closed.
- **Create-then-wire**: create all tickets first, then fill `blocked_by` with
  real ids in a second pass.

Never add triage labels to wayfinder issues.
