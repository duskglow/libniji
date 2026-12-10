# PERF-PATTERN-AUDIT handoff

Branch task/perf-pattern-audit, from next 9b818d928. Planning: no library code. Jobs on keke (role n2, Zen 1):
`perf-pattern-audit-counts`, `perf-pattern-audit-counts-2` (counts on 9b818d928; this branch adds handoff files only).

## What is here

- `perf-pattern-audit/INVENTORY.md`: 15 measured instances, file:line, users, the pillar that would have prevented each,
  the root cause (coordinator item 7), what is clean, the review checklist lines (item 6).
- 7 ready briefs (Kind code, strict headers checked): PRINTF-LITERAL-SPAN (70), PRECHECK-WASTE-CHECKS (72, item 5),
  PERF-NUM-PARSE-CURSOR (66, carries the long-tail bench rows, step 3), PERF-WIDE-CURSOR (64), PERF-SPAN-CURSOR (62),
  STRPTIME-SETUP-ONCE (58), HEAP-LARGE-MODE (56).
- `kit/`: tailcost.c (the harness), run.sh (the job), cmp.py (tables), scan_measure.py (site inventory);
  `counts-instructions.md`, `counts-locked.md`, `measure-sites.tsv` (464 unbounded-measure sites).

## Decisions in force

- Coordinator notes 22:24Z and 22:36Z: every instance brief fixes through an EFFICIENT-BY-CONSTRUCTION pillar (cursor,
  one engine, derive once, mode as type), never with a `strz_n`-style head. The cursor/mode briefs do not exist yet,
  so the instance briefs say "Blocked on" in prose and carry no `Stacks-on:`; the coordinator sets it.
- Measured method: one source linked against glibc (dynamic) and libniji's libc.a (static); instructions per call,
  min of 3 x 2000, baseline subtracted; drift 0.00. Locked operations: AMD event 0x25, masks 0x04 + 0x08, calibrated
  by a one-locked-add row (0.91 + 0.09 = 1.00).

## Root cause in one line

The boundary's only general reader of C text is `strz()` -> a measured slice (F1 + engines taking `&[T]`), wide text
has no scanner at all, the printf engine's input has no span search, and the thread mode is invisible to rt: each
past fix was a local shortcut beside the idiom (STRTOL_HEAD, the strtod window, Chunks, SHORT-1, strz_n heads).

## Open questions

- PRECHECK-WASTE-CHECKS part 1 overlaps EFFICIENT-BY-CONSTRUCTION pillar 1's lint: keep one (coordinator).
- Not briefed (fixed gaps, cause unknown): fputc on fmemopen +140, setlocale query +43, rand/random +25.
- Pattern e (allocation) has no black-box count for libniji; checklist only.

## Do not redo

The scans and counts above; SCANF-INPUT-WINDOW's sscanf is flat (glibc grows 76 per 1000 bytes), and signed strtol,
strstr, strcmp, getenv and localtime_r are clean.

## Next step

Coordinator: review with EFFICIENT-BY-CONSTRUCTION's design (#429), set `Stacks-on:` for the cursor adopters, submit
PRECHECK-WASTE-CHECKS and PRINTF-LITERAL-SPAN first (largest reach), copy the checklist lines into rules/.
