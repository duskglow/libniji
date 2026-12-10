# PRECHECK-WASTE-CHECKS: precheck fails a branch that adds a whole-input measure, a tail-dependent cost or a single-thread locked operation

Id: PRECHECK-WASTE-CHECKS
Kind: code
Priority: 72
Size: M
Host: -
Model: opus
Effort: high
BUDGET: 130 tool calls / 200k
Premise: PERF-PATTERN-AUDIT found 15 instances of 4 patterns by reading the code and counting long-tail inputs (handoff/perf-pattern-audit/INVENTORY.md). The bench could not see any of them: its inputs are short ("12345"), and instruction counts cannot see a locked operation. Owner 12-10: "piecemealing fixes instead of getting at the root". Three of the patterns can be detected mechanically; this brief makes `cargo xtask precheck` detect them, so a branch adding a new instance fails before review.

Overlap: EFFICIENT-BY-CONSTRUCTION pillar 1's enforcement is a lint over `strz()` sites with a written reason each.
If its implementation brief carries that lint, part 1 below is dropped and this brief keeps parts 2 and 3; the
coordinator decides when both briefs exist.

## The change

1. Source lint (pattern a, whole-input measure): in crates/boundary, every call of an unbounded reader (`strz`,
   `strz_opt`, `strz_mut*`, `wcsz*`, `strz::len`, `CText::text_at`) must appear in an allow-list file (one line per
   site: function, reader, reason, e.g. "strdup: copies the whole string"); a new site without a line fails with the
   site and the reason format. Seed the list from handoff/perf-pattern-audit/measure-sites.tsv (464 sites); seed
   reasons for the known instances read "INSTANCE: <brief id>", which the fixing brief removes. Selftest-only uses
   (`cfg!(feature = "selftest")`) are exempt.
2. Tail-slope counts (patterns a, b, f): the audit's harness (handoff/perf-pattern-audit/kit/tailcost.c) becomes a
   counted bench program; for each row, libniji's T = 4000 minus T = 0 per call must not exceed a recorded limit
   (initially today's value; the fixing briefs lower it to glibc's slope + 2). A row that grows fails. Rows: every
   function in the inventory plus every entry point that parses or searches a C string (the lint's list gives them);
   a new parsing export without a row fails.
3. Locked operations (pattern d): the fixed single-thread rows (malloc/free 64 B and 256 KiB, getc, fputc, sprintf,
   strerror, localtime_r, rand, setlocale query) count locked operations per call with a calibrated raw event (AMD:
   event 0x25, unit masks 0x04 + 0x08; Intel: MEM_INST_RETIRED.LOCK_LOADS), calibrated by a row of exactly one locked
   add (must read 1.00 +- 0.05, else the check reports "no locked-op counter" and is skipped with that reason). A row
   whose count rises fails.

Patterns c (per-call set-up) and e (allocation) are not mechanical; they go in the review checklist
(INVENTORY.md, "Review checklist lines").

## Decision rule and bar

- Plants: each check must fail a planted instance (a new `strz` site without reason; a row made to measure its whole
  input; a planted atomic on the 64-byte malloc path) and pass the unchanged tree.
- Precheck stays cheap: the counted program runs under 10 s and is cached by the products' hash like the other
  cached checks; report its added wall time.
- No library code changes.

**JOBS:** gate, plants.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
