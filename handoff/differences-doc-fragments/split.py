#!/usr/bin/env python3
"""One-shot split of docs/differences-from-glibc.md into docs/differences.d/ (DIFFERENCES-DOC-FRAGMENTS).

usage: split.py <repo root>

Writes docs/differences.d/layout.md (every line that is not a table row, plus one `@rows <table>: <keys>` marker line
where each table's rows were) and docs/differences.d/<table>/<slug>.md (one per row: front matter `order: <n>`, then
one `<key>: <cell>` line per column). Cells are split as a Markdown renderer does: a '|' inside a code span or
escaped as '\\|' does not split. Two repairs, each printed:
  * a '|' inside a code span is written escaped ('\\|'): GitHub's table syntax splits the cell there otherwise;
  * a row of "Candidates for cleanup" with the five columns of the Behaviour table goes to the end of that table
    (its order after the last Behaviour row): the four-column table drops its fifth cell when rendered.
Anything else that does not fit (another cell count, cells with outer spaces) stops the split (exit 1).
"""
import os
import re
import sys

# The tables in the order they appear, with the keys of their columns.
TABLES = [
    ("behaviour", ["area", "libniji", "glibc", "decision", "clauses"]),
    ("user-facing", ["area", "libniji", "glibc", "decision", "clauses"]),
    ("libm-exact", ["case", "libniji", "glibc", "decision"]),
    ("libm-elem", ["case", "libniji", "glibc", "decision"]),
    ("libm-elem-ld", ["case", "libniji", "glibc", "decision"]),
    ("libm-special", ["case", "libniji", "glibc", "decision"]),
    ("libm-special-ld", ["case", "libniji", "glibc", "decision"]),
    ("libm-float128", ["case", "libniji", "glibc", "decision"]),
    ("libm-complex", ["case", "libniji", "glibc", "decision"]),
    ("libmvec", ["case", "libniji", "glibc", "decision"]),
    ("iconv", ["case", "libniji", "glibc", "clauses"]),
    ("utilities", ["area", "libniji", "glibc", "decision", "clauses"]),
    ("cleanup", ["behaviour", "now", "decision", "clauses"]),
]
MOVE_FROM, MOVE_TO = "cleanup", "behaviour"


def split_row(line):
    """(cells, escaped): the cells of `| a | b |`, each with a '|' inside a code span written as '\\|'."""
    assert line.startswith("| ") and line.endswith(" |"), line[:60]
    s = line[1:-1]
    cells, cur, i, tick, escaped = [], [], 0, 0, 0
    while i < len(s):
        c = s[i]
        if c == "\\" and i + 1 < len(s) and s[i + 1] == "|":
            cur.append("\\|")
            i += 2
            continue
        if c == "`":
            n = len(s[i:]) - len(s[i:].lstrip("`"))
            tick = n if tick == 0 else (0 if tick == n else tick)
            cur.append(s[i:i + n])
            i += n
            continue
        if c == "|" and tick == 0:
            cells.append("".join(cur))
            cur = []
        elif c == "|":
            cur.append("\\|")
            escaped += 1
        else:
            cur.append(c)
        i += 1
    cells.append("".join(cur))
    for x in cells:
        assert x.startswith(" ") and x.endswith(" ") and x == " " + x.strip() + " ", repr(x[:60])
    return [x.strip() for x in cells], escaped


def slug(text):
    s = re.sub(r"[^a-z0-9]+", "-", text.replace("`", "").lower()).strip("-")
    if len(s) > 60:
        s = s[:61]
        s = s[: s.rfind("-")]
    return s or "row"


def main():
    root = sys.argv[1]
    doc = open(os.path.join(root, "docs/differences-from-glibc.md"), encoding="utf-8").read()
    assert doc.endswith("\n") and "\r" not in doc
    lines = doc[:-1].split("\n")
    keys_of = dict(TABLES)
    rows = {name: [] for name, _ in TABLES}
    layout = []
    tables = iter(TABLES)
    i = 0
    while i < len(lines):
        line = lines[i]
        if line.startswith("| ") and i + 1 < len(lines) and lines[i + 1].startswith("|---"):
            name, keys = next(tables)
            head, _ = split_row(line)
            assert len(head) == len(keys), (name, head)
            layout += [line, lines[i + 1], f"@rows {name}: {' '.join(keys)}"]
            i += 2
            while i < len(lines) and lines[i].startswith("|"):
                c, esc = split_row(lines[i])
                to = name
                if len(c) != len(keys):
                    assert name == MOVE_FROM and len(c) == len(keys_of[MOVE_TO]), (i + 1, name, len(c))
                    to = MOVE_TO
                    print(f"repair: line {i + 1}: a {len(c)}-cell row of {name} moved to the end of {to}")
                if esc:
                    print(f"repair: line {i + 1}: {esc} '|' in code spans escaped")
                rows[to].append(c)
                i += 1
            continue
        assert not line.startswith("|"), (i + 1, line[:60])
        layout.append(line)
        i += 1
    assert next(tables, None) is None
    out_dir = os.path.join(root, "docs/differences.d")
    written = 0
    for name, keys in TABLES:
        os.makedirs(os.path.join(out_dir, name), exist_ok=True)
        names = set()
        for n, c in enumerate(rows[name], 1):
            base = slug(c[0])
            s, k = base, 2
            while s in names:
                s, k = f"{base}-{k}", k + 1
            names.add(s)
            body = "".join(f"{key}: {v}\n" if v else f"{key}:\n" for key, v in zip(keys, c))
            with open(os.path.join(out_dir, name, s + ".md"), "w", encoding="utf-8") as f:
                f.write(f"---\norder: {n * 10}\n---\n{body}")
            written += 1
    with open(os.path.join(out_dir, "layout.md"), "w", encoding="utf-8") as f:
        f.write("\n".join(layout) + "\n")
    print(f"split: {written} rows in {len(TABLES)} tables; layout {len(layout)} lines")


main()
