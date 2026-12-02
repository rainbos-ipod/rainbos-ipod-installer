#!/usr/bin/env python3
"""Regenerate the open map's Children section from the ticket files.

The map is the open issue labelled `wayfinder:map`, and its children are the open tickets whose `parent:` is the
map's id. The frontier is derived, never typed: title, state and blocking edges come from each ticket's
frontmatter, so the list cannot drift from the tickets. Run this after changing any `state:` or `blocked_by:`
field.

    python3 tools/map_children.py
"""
import pathlib
import re

ISSUES = pathlib.Path(__file__).resolve().parent.parent / "issues"

# One line of judgement per open ticket, beyond what its title says. Keyed by ticket number; a ticket with no
# entry is listed by title alone.
NOTES = {
    "0039": "M0, emulator E0: CPU, memory map and simulated boot, checked against clicky's traces.",
    "0040": "M0, emulator E1: the main menu and a library, as the development player's board revision.",
    "0041": "M0, emulator E2: the testing features that make it the everyday loop.",
    "0042": "disk images with libraries of any size; 0033's per-track measurement needs them.",
    "0043": "research: how a menu action's bytecode reaches native code; Album Artists needs it.",
    "0032": "the installer's firmware format and injector, enough for M1 to reach the player and come back.",
    "0033": "M1: proves build, write and recovery end to end, and takes the first heap measurements.",
    "0034": "research: what a menu entry, a string and a setting cost; Album Artists needs all three.",
    "0035": "M2: the loader, hooks and API, proved by one visible trivial extension.",
    "0036": "M3: the first feature a person sees.",
    "0037": "M3: the first fix, chosen from 0033's numbers rather than in advance.",
    "0038": "research: whether the Classic's audiobook-length bug is here too.",
    "0044": "research: one mechanism for menu items to run extension code, chosen before any is built.",
}


def frontmatter(path: pathlib.Path) -> dict[str, str]:
    body = re.match(r"^---\n(.*?)\n---\n", path.read_text(), re.S).group(1)
    return {k: v.strip() for k, v in re.findall(r"^(\w+):[ \t]*(.*)$", body, re.M)}


def ids(field: str) -> list[str]:
    return [b.strip() for b in field.strip("[]").split(",") if b.strip()]


def main() -> None:
    tickets = {p: frontmatter(p) for p in sorted(ISSUES.glob("[0-9]*.md"))}
    maps = [p for p, f in tickets.items() if "wayfinder:map" in f["labels"] and f["state"] == "open"]
    if len(maps) != 1:
        raise SystemExit(f"expected exactly one open map, found {len(maps)}")
    map_path = maps[0]
    map_id = tickets[map_path]["id"]
    open_ids = {f["id"] for f in tickets.values() if f["state"] == "open"}

    lines = ["<!-- one line per open child, leading with its blocking edges -->", ""]
    frontier = []
    for path, f in tickets.items():
        if f["state"] != "open" or f.get("parent") != map_id:
            continue
        frontier.append(f["id"])
        edges = [f"[{b}]" for b in ids(f["blocked_by"]) if b in open_ids]
        prefix = f"blocked by {', '.join(edges)} — " if edges else ""
        note = NOTES.get(f["id"], "")
        lines.append(f"- [{f['title']}]({path.name}) — {prefix}{note}".rstrip())

    text = map_path.read_text()
    block = "## Children\n\n<!-- children -->\n" + "\n".join(lines) + "\n<!-- /children -->\n\n"
    text, n = re.subn(r"## Children\n.*?<!-- /children -->\n\n", block, text, flags=re.S)
    if n == 0:
        raise SystemExit("map has no `## Children` block between the markers; refusing to guess where it goes")
    map_path.write_text(text)
    print(f"{map_path.name}: {len(frontier)} open children: {', '.join(frontier)}")


if __name__ == "__main__":
    main()
