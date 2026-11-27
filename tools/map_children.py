#!/usr/bin/env python3
"""Regenerate the map's Children section from the ticket files.

The frontier is derived, never typed: title, state and blocking edges come from each ticket's frontmatter, so
the list cannot drift from the tickets. Run this after changing any `state:` or `blocked_by:` field.

    python3 tools/map_children.py
"""
import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parent.parent
MAP = ROOT / "issues" / "0001-map-patched-stock-ipod-firmware-beyond-the-classic.md"

# One line of judgement per open ticket, beyond what its title says. Keyed by ticket number; a ticket with no
# entry is listed by title alone.
NOTES = {
    "0009": "research, resolve in session: a toolchain that emits ARMv4T code placeable where we choose, proved on hardware.",
    "0010": "research, resolve in session: whether a menu item can be added at all, and what string and layout changes cost.",
    "0011": "what a loadable extension would cost with no upstream extension point to hook into.",
    "0012": "the key a profile is built on: family id, build id, image checksum, or something else.",
    "0013": "the seam between shell and per-model code: which operations, what vocabulary, how a new model is added.",
    "0014": "what a patch set may claim, how a feature pays for it, and what is never touched.",
    "0015": "what is compiled into the image versus shipped beside it.",
    "0016": "what we promise before touching a 21-year-old drive, and when we decline.",
    "0017": "the user's sequence through detect, inspect, choose, install, recover, on macOS.",
    "0018": "what a model's patch set ships as, and how it is verified before write.",
    "0019": "what multi-model commits us to before the second model exists.",
    "0020": "the artifact: patches plus injector plus shell plus docs, and where it lives.",
    "0021": "spec assembly, once every branch above is closed.",
}


def frontmatter(path: pathlib.Path) -> tuple[str, str, list[str]]:
    body = re.match(r"^---\n(.*?)\n---\n", path.read_text(), re.S).group(1)
    title = re.search(r"^title:\s*(.+)$", body, re.M).group(1).strip()
    state = re.search(r"^state:\s*(\w+)", body, re.M).group(1)
    blocked = re.search(r"^blocked_by:\s*\[([^\]]*)\]", body, re.M).group(1)
    return title, state, [b.strip() for b in blocked.split(",") if b.strip()]


def main() -> None:
    tickets = sorted(p for p in (ROOT / "issues").glob("0*.md") if p.name[:4] != "0001")
    open_ids = {p.name[:4] for p in tickets if frontmatter(p)[1] == "open"}

    lines = ["<!-- one line per open child, leading with its blocking edges -->", ""]
    frontier = []
    for path in tickets:
        title, state, blocked = frontmatter(path)
        if state != "open":
            continue
        num = path.name[:4]
        frontier.append(num)
        edges = [f"[{b}]" for b in blocked if b in open_ids]
        prefix = f"blocked by {', '.join(edges)} — " if edges else ""
        note = NOTES.get(num, "")
        lines.append(f"- [{title}]({path.name}) — {prefix}{note}".rstrip())

    text = MAP.read_text()
    block = "## Children\n\n<!-- children -->\n" + "\n".join(lines) + "\n<!-- /children -->\n\n"
    text, n = re.subn(r"## Children\n.*?<!-- /children -->\n\n", block, text, flags=re.S)
    if n == 0:
        raise SystemExit("map has no `## Children` block between the markers; refusing to guess where it goes")
    MAP.write_text(text)
    print(f"{len(frontier)} open children: {', '.join(frontier)}")


if __name__ == "__main__":
    main()
