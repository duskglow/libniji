# Differences from glibc: one file per row

[docs/differences-from-glibc.md](../differences-from-glibc.md) lists every deliberate difference from glibc 2.39. Each
of its table rows is a file in this directory, and the document is generated from them (D-X.194): two branches that
each add a difference add two files, never touch the same line, and merge in either order. Read the document as
before; never edit it.

| Path | Holds |
|---|---|
| `layout.md` | Everything in the document that is not a table row: the title, the prose, the headings, each table's header and separator line, and after them a marker `@rows <table>: <key> <key> ...` that stands for that table's rows. |
| `<table>/<name>.md` | One row of table `<table>` (the directory is the marker's name: `behaviour`, `user-facing`, `utilities`, `iconv`, `cleanup`, `libm-*`, `libmvec`). |
| `README.md` | This file. |

## Adding a difference

Create `docs/differences.d/<table>/<name>.md`. `<name>` is a short slug of the row's first cell (lower case letters,
digits and `-`, for example `function-in-the-case.md`); it only has to be new in that directory.

```markdown
---
order: 3270
---
area: `function` in the case that differs
libniji: What libniji does, and what it gains, in neutral words.
glibc: What the reference does.
decision: D-<section>.<n>
clauses: `<clause id>`, `<clause id>`
```

* `order` places the row in its table: rows are sorted by `order`, then by file name. To append, take the highest
  `order` in the directory plus 10 (`grep -h '^order:' docs/differences.d/behaviour/* | sort -k2 -n | tail -1`); to
  put a row between two others, pick a number between theirs. Two branches that pick the same number still merge
  cleanly (the file names break the tie).
* After the front matter, one `<key>: <cell>` line per column, with exactly the keys of the table's marker in
  `layout.md`, in that order (`behaviour`: `area libniji glibc decision clauses`). An empty cell is the key and a colon
  alone (`decision:`).
* A cell is Markdown on one line. A `|` in it, even inside a code span, is written `\|` (a bare one ends the cell);
  the check rejects a bare one.
* Ids are real: reserve a `COMPAT-N` or decision id before you write it (precheck rejects a pending id here as in the
  document). Every row names a clause ID, or says `no clause ID` (`cargo xtask trace` checks the fragments).
* Prose, a new section or a new table: edit `layout.md` (a new table also needs its marker and its directory).

## Seeing the result

`cargo xtask records-gen` renders the document under `target/records-views/docs/differences-from-glibc.md` (with every
other generated view); a malformed fragment is named there with its line. The tracked document is train-owned, like
the decision tables: the merge train regenerates it after composing (`records-gen --in-place`), the static check
`records-gen` fails on the train when it is stale, and CI and `cargo xtask precheck` hold a branch that edits it.
