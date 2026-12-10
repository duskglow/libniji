# CODE-HEALTH-BASELINE: measuring how clean libniji's code is, so cleanliness can be ratcheted like speed

Story CODE-HEALTH-BASELINE (planning, 2026-12-10). Premise (owner 12-10): "code that works but is incomprehensible is
not good code, it's just code that works. And it's too much for me to review manually." Speed has measured rows,
bounds and a ratchet. Cleanliness has none, so nothing stops it eroding.

The measurement is `handoff/code-health-baseline/measure.py` (Python prototype; reads the tree, builds nothing,
about 60 s). It ran on next at 7a52806b3 (this branch adds only files outside the scanned `crates/` and `xtask/`). The
proposed production tool is `cargo xtask health` (brief CODE-HEALTH-TOOL).

## 1. Premise check

| claim in the brief | measured on 7a52806b3 (non-test library code) |
|---|---|
| `strz` idiom, 317 sites | 325 call sites of `strz(` (301 of the `strz::strz(` / `strz(` form in 24 files; the rest via re-exports) |
| `strz_n` head shortcuts, 17 sites | 22 call sites. Also `strz_opt` 67. The wide twin has the same shape: `wcsz` 120 / `wcsz_n` 21 |
| two integer parsers for one grammar | confirmed: `niji::num::parse::parse_i64` (12 call sites) and `parse_i64_short` (1, via `num_compat::strtol_short` and a `STRTOL_HEAD` cap). Its doc comment names one program's pattern as the reason ("bash's `legal_number` probes names") |
| tiers and memos in front of structures | 316 tier-named functions in the library (math 106, boundary 108); 22 memo statics (boundary 16, legacy 5) |

The premise holds. The counts differ slightly from the brief's (counting method), not in direction.

## 2. The signals

Rule used to keep a signal: a reviewer looking at the flagged sites agrees that most of them are harder to read than
their unflagged neighbours. Each kept signal was checked by reading its top sites. Three prototype bugs were found
that way and fixed: exports read as unreferenced, in-file `#[cfg(test)]` modules counted as library code, and
generated callers not counted as references.

### Kept, gated as a count (no branch makes it worse in any crate)

| signal | definition (prototype) | why it tracks comprehensibility |
|---|---|---|
| long functions | body > 80 code lines | a reviewer cannot hold the function on one screen. Every top-20 site is a real multi-phase routine (`ld::link::link` 179 lines, 73 decisions) |
| branchy functions | > 25 decision points (`if`/`while`/`for`/`loop`/match arms/`&&`/`||`) | the number of paths to check. The list overlaps long functions but adds dense short ones (`regex/parse.rs::token_at`, 49 lines, 66 decisions) |
| deep nesting | brace depth >= 6 inside a body | the reader tracks that many open conditions at once |
| renamed copies | 12 consecutive significant lines equal after names and constants are abstracted, at 2+ places | logic written twice drifts apart. The type-1 (exact) count is reported beside it |
| long lines | > 120 characters, outside generated files | reviewers read diffs. 3 525 library lines are wider than the 120 the comments already wrap at, and xtask has lines of 2 498 characters |
| huge files | > 2 000 code lines | a module nobody reads end to end. A ceiling, not a count (8 files today, 5 of them in xtask) |

Gated per function, not only per crate: a function already over a threshold may not grow (lines or decisions). A
crate count alone would let the 179-line `link` become 250 lines while a split elsewhere keeps the total flat.

### Kept, gated per site (each new site carries a reason, in the code)

| signal | today | rule |
|---|---|---|
| `#[allow]`/`#[expect]` without a reason (same line, a comment on the 2 lines above, or `reason = "..."`) | 55 of 1 659 library sites, 56 with xtask (`non_upper_case_globals` 17, `dead_code` 11, `too_many_arguments` 5) | zero new; the 56 are fixed (MSRV 1.95 takes `reason = "..."`) |
| tier functions: names marking a second path for the same job (`_fast`, `_short`, `_head`, `_quick`, `_cold`, `_slow`, `_onepass`, `_cached`, `_small`, ...) | 316 in the library | each new one carries `// TIER(<engine it fronts>): <why; the measured row>`. The name alone cannot separate a sound split (`getc` inline beside `getc_slow`, which delegates the refill) from erosion (`parse_i64_short`, which re-implements the grammar's common case), so a reviewer judges the tag, and the tool keeps the count |
| memo statics (`static` named `*CACHE*`, `*MEMO*`, `*LAST*`, `*PREV*`, `*SEEN*`, `*HINT*`) | 22 | each new one carries `// MEMO(<the inputs it is keyed on>): <why>`, which also makes the file-trust rule (validity keyed on inputs) visible |
| shortcut beside an idiom: helper `X_n`/`X_opt`/`X_head`/... used at under a quarter of the sites of `X` | 15 pairs. Top: `strz` 325 / `strz_n` 22 / `strz_opt` 67; `wcsz` 120 / `wcsz_n` 21; `cplx` 124 / `cplx_fast` 25 / `cplx2` 8; `elem32_onepass` 18 / `elem32_onepass2` 2; `parse_i64` 12 / `parse_i64_short` 1; `strtod` 10 / `strtod_head` 1 | reported per branch: a branch that adds a pair, or call sites to the rare side, is red without a reason. EFFICIENT-BY-CONSTRUCTION pillar 1 retires the `strz` family; this rule keeps new pairs from appearing meanwhile |

### Reported, judged by a reviewer (the tool lists, a person decides)

| signal | why not gated |
|---|---|
| name twins: one function name with >= 8-line bodies in 2+ crates (140) | most are benign (`finish`, `insert`). The real second implementations are found here (`digits_dots`: 64 lines in boundary, 15 in legacy), but only a reader can tell |
| second implementation of one grammar | no tool decides "same grammar". The twin list, the renamed-copy list and the tier tags are the reviewer's leads |
| special cases keyed on one program, CPU or size | measured near zero in code: CPU-keyed 0 in the library (4 hits, all bench tooling), program-keyed 1 (the `ld.so` name when `argc == 0`). The real cases are in comments that justify a shape (`parse_i64_short`, "bash's `legal_number`"), so the TIER tag's reason is where a reviewer meets them |
| unreferenced functions by name (25 library, about 8 real: `fs/dir.rs::next_named`, `unicode::full_case`, `ld/reloc.rs::known_properties`, `native` `entry_into`/`name_into`), test-only library functions (168, mostly `boundary/selftest.rs`) | name matching gives false positives (trait methods). rustc's `dead_code` already covers private items; the `allow(dead_code)` reason rule covers the escapes |
| history narration in comments (dated owner/coordinator quotes, story ids): 1 474 library lines, 1 210 xtask | debatable: the house cites decisions (`D-x.y`, 2 313 library lines) on purpose. Recommendation: comments state the present rule and cite the `D-` record; the story history belongs to the record. A style rule for reviewers, not a gate |

### Dropped

| candidate | why |
|---|---|
| crate dependency direction | Cargo already enforces the crate graph, and the measured graph matches the intended layering: no library crate depends on `niji-boundary`, and only the product crates do. A tool adds nothing. The real gap is module direction inside the two 50 k-line crates (boundary, core), and a tool can only check that against a module map that does not exist yet (EFFICIENT-BY-CONSTRUCTION pillar 2's "boundary cannot loop over input" is the first such rule) |
| comment density | 50 k comment lines to 154 k code lines. The ratio says nothing about whether a comment helps |
| raw function count, file count | vanity numbers: splitting a function raises one and improves the code |
| `unsafe` sites | already audited per site (`unsafe-audit`, categories and SAFETY comments). Counted by the tool for the panel, not a new gate |

## 3. Baseline (next 7a52806b3, non-test, non-generated code; 58 generated files skipped)

| crate | code lines | fns | long fns | branchy | deep | long lines | renamed-copy lines | exact-copy lines | allows (no reason) | tier fns | memo statics |
|---|---|---|---|---|---|---|---|---|---|---|---|
| boundary | 53 255 | 6 710 | 10 | 14 | 8 | 1 579 | 1 183 | 154 | 1 207 (34) | 108 | 16 |
| core | 38 786 | 2 425 | 20 | 46 | 26 | 839 | 68 | 234 | 133 (7) | 36 | 0 |
| legacy | 16 750 | 1 430 | 2 | 9 | 5 | 338 | 38 | 9 | 23 (4) | 24 | 5 |
| math | 16 568 | 1 278 | 0 | 9 | 0 | 238 | 186 | 124 | 179 (2) | 106 | 0 |
| ld | 8 557 | 592 | 1 | 8 | 5 | 216 | 32 | 0 | 56 (3) | 19 | 0 |
| rt | 5 706 | 463 | 2 | 3 | 2 | 74 | 0 | 0 | 17 (0) | 12 | 0 |
| mathtools | 5 458 | 339 | 2 | 4 | 0 | 111 | 0 | 20 | 8 (2) | 11 | 1 |
| locale | 4 084 | 202 | 6 | 6 | 3 | 73 | 0 | 0 | 9 (0) | 0 | 0 |
| kernel, native, abi, mem, small crates | 4 832 | 414 | 1 | 1 | 0 | 57 | 36 | 38 | 27 (3) | 0 | 0 |
| **library total (no xtask)** | **153 996** | **13 853** | **44** | **100** | **49** | **3 525** | **1 543** | **579** | **1 659 (55)** | **316** | **22** |
| xtask (tooling) | 41 744 | 2 000 | 33 | 71 | 20 | 4 100 | 28 | 226 | 8 (1) | 13 | 0 |

The exact per-crate numbers, every list and the thresholds are in the job log of `code-health-baseline-measure` and
in `health.json` (one run of measure.py). The production tool's first run on next becomes the committed baseline.

Rates (library): 0.29 long and 0.65 branchy functions per 1 000 lines; renamed copies 1.5 % of significant lines;
0.36 allow sites without a reason per 1 000 lines. By these numbers the library is not badly eroded. The erosion
sits in a few named places (section 4) and in the tooling.

## 4. Hot spots by crate

- **boundary** (C boundary, 53 k lines): (a) the C-string idiom: `strz` 325 sites beside `strz_n` 22 and `strz_opt`
  67, `wcsz` 120 beside `wcsz_n` 21. Every entry measures before it works, and the fixed heads are the patch.
  (b) Entry wrapper variants for libm: `mathret.rs` has `elem`, `elem_fast`, `elem_fast_cold`, `elem32_onepass`,
  `elem32_onepass2`, `elem32_onepass_cold`, `cplx`, `cplx2`, `cplx_fast`, `cplx_fast_cold`, `sincos_fast`, with
  15 tier-named functions in one file. (c) Logic in the boundary: `netaddr.rs::digits_dots` (64 lines) beside
  `legacy/inet_compat.rs::digits_dots` (15). (d) Renamed copies in export families (`posix/s17_users.rs` 42
  windows: the `*pwent`/`*grent`/`*spent` families; `s05_ctype.rs`: 12 classes x 3 entries; `s16_nameservices.rs`,
  `s04_strings.rs`, `netdb.rs`). Mostly thin export boilerplate, so low harm each, but they could be generated from
  a table. (e) 16 memo statics (`conv.rs`, `options.rs`, `report.rs` x5, `thread.rs` CACHE, `ld/tls.rs`).
  (f) Loader: `ld/link.rs::link` (179 lines, 73 decisions) and `finish` (123), `ld/dlopen.rs::load_set` (170) in a
  2 607-line file.
- **core** (39 k): (a) number grammar: `num/parse.rs` `parse_i64` + `parse_i64_short` + `parse_float_head`.
  (b) `strftime` written twice: `time/fast.rs` (the "fast lane", `directive` 64 decisions) beside `time/format.rs`
  (`convert` 69, `direct` 65), 7 shared exact windows. (c) printf: `printf.rs` 2 396 lines, `parse_from` 169 lines /
  67 decisions, `field` 119 / 60, `render_simple` 130, plus `printf/walk.rs::walk` 133. (d) `pattern/regex_oracle/`:
  a frozen verbatim copy of the regex engine (about 540 lines shared with `pattern/regex/`), kept as a test oracle.
  It is test code (classed so), but a reviewer should decide whether a frozen copy is the right oracle. (e) Deep
  nesting: 26 functions at depth >= 6 (`charmap::parse`, `iconv::convert_with`, `fs/walk.rs::walk_in`).
- **math** (16.6 k): tier proliferation, 106 tier functions (`fast64/quick.rs` 26, `quick_log.rs` 16,
  `trig/quick.rs` 8, `fast_special.rs` 8, `fast32.rs` 7): the "tiers in front of structures" the brief names. No long
  functions, so the cost is the number of paths, not their size.
- **legacy** (16.8 k): `stdio_compat.rs` 2 169 lines; 5 memo statics in `intl.rs` (`MEMO`, `MEMO_NAME`, `R_LAST`,
  `R_PREV`).
- **ld** (8.6 k): `elf.rs` 2 378 lines; 12 tier functions in `symbols.rs` (lookup tiers).
- **locale** (4 k): 6 long functions out of 203 (the highest rate in the library): `collate.rs::parse` (153 lines,
  depth 9), `prog.rs::body`, `collate.rs::write_tables`.
- **xtask** (tooling, 42 k, read by every agent every run): `affected.rs` 7 199 code lines, `so.rs` 4 331, `bench.rs`
  and `plants.rs` 2 600 each; functions of 329 lines / 134 decisions (`bench.rs::run`), 319 / 141
  (`headers/rows.rs::build`), 276 / 113 (`plants.rs::run_copy`); 4 100 long lines, 50 over 400 characters
  (`main.rs` 2 498, the static check list on one 1 824-character line); 1 210 comment lines of history narration
  (`affected.rs` 302). Tool code is not shipped, but agents pay for it in tokens on every run (goals E1 and E3).

## 5. Enforcement in the pipeline (brief CODE-HEALTH-RATCHET)

- **Base-relative, not a hand-kept bound.** `cargo xtask health --base <merge-base>` measures the branch and its
  merge base (the base from `git archive` into a temporary directory, so seconds, no checkout) and compares them.
  It is red when, against the base:
  1. a crate's count of a gated signal rises (long, branchy, deep functions, renamed-copy lines, long lines);
  2. a function already over a threshold grows (functions are matched by path and name, not line number);
  3. a file crosses 2 000 code lines, or a file already over it grows;
  4. a new per-site exception has no reason: an allow without a reason, a tier function without `TIER(...)`, a memo
     static without `MEMO(...)`, a new shortcut pair or new call sites on its rare side.
  A red names each new site and its fix ("split `x` (now 96 lines)", "add `reason = ...`").
- **Written reason, kept in the tree.** When the worse number is right (a new parser that is inherently long, say),
  the branch adds a row to `validation/code-health-accepted.tsv`: signal, site fingerprint, reason, story. The
  reviewer reads that file's diff, so the owner reads reasons, not code. The same shape as `partial_write`'s accepted
  findings.
- **Improvements tighten by themselves.** The comparison is against the merge base, so a landed improvement is the
  next branch's base. No bound file to edit, nothing for parallel branches to conflict on: ALWAYS FORWARD without a
  manual step. The train also writes `validation/code-health.tsv` (a train-owned generated view: per crate and
  signal, the value at each landing) as the trend record the panel reads.
- **Where.** A new `precheck` check `health` (cheap: the Rust tool is token-level like the policy audits) and a clause
  of `cargo xtask static` that, without a base, checks only the per-site rules (so static stays base-free).
- **Rollout.** Week 1: report-only in precheck (a note, not a red) while the thresholds are checked on real branches;
  then red. Fix the 56 reasonless allows in the tool's own story (they are mechanical).
- **Not by a tool (reviewer).** Whether a TIER/MEMO reason is good, name twins, second grammars, program-keyed
  justifications, comment style. These go to the review step that already reads every diff: the reviewer is shown
  the tool's new-site list for the branch, and only that.

## 6. The owner's view (brief CODE-HEALTH-PANEL)

A code-health panel on the status page: one row per kept signal (library total, xtask apart), the value at the last
landing, the change over 7 and 30 days with an arrow, a sparkline per landing from `validation/code-health.tsv` on
next, the five worst sites of the signal, and **this week's accepted exceptions with their reasons** (the rows added to
`code-health-accepted.tsv`). The direction is visible without reading code, and the reasons are the part to read.
A signal rising for 7 days raises one trend alert through `ops/trend.py`, like the gate-time trend.

## 7. Briefs and the feed to EFFICIENT-BY-CONSTRUCTION

Briefs (valid headers) in `handoff/code-health-baseline/`: `CODE-HEALTH-TOOL.md` (the measurement in xtask),
`CODE-HEALTH-RATCHET.md` (precheck and static, stacks on the tool), `CODE-HEALTH-PANEL.md` (the status page, ops).
The hot spots, each with the pillar that retires it, are in `handoff/code-health-baseline/EBC-FEED.md`.

## 8. Limits of the prototype (labelled)

Token-level on comment- and string-stripped text, with brace matching: no macro expansion (`export!` bodies count as
code, macro-generated functions are invisible), `impl` blocks are not resolved (name matching for references), C
functions found by a heuristic. Thresholds are first choices (80 lines, 25 decisions, depth 6, 12-line windows,
120 characters); the tool's story checks each threshold's precision on the top sites again before the ratchet turns
red.
