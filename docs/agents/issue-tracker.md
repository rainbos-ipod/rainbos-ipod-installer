# Issue tracker

This repo uses a local Markdown tracker.

## Layout

- `issues/NNNN-slug.md`: one issue per file, numbered sequentially.
- The map is the issue labelled `wayfinder:map`.
- Tickets are child issues with `parent: NNNN` in frontmatter.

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

- **Map**: the open issue with `wayfinder:map`.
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
