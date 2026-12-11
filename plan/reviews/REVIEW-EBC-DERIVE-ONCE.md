# REVIEW-EBC-DERIVE-ONCE: is chain EBC-DERIVE-ONCE a rabbit hole?

Independent review (dispatcher tripwire, 2026-12-11). Members: EBC-DERIVE-ONCE, -2, -3, -4 (run), -5 (ready, not
run). Read: GOALS.md, the LOG tail, `ops status/owes/digest`, `ops log` of every member, briefs 1 and 5 in full and
2-4 by results, the four hand-off reports on their branches, the three code reviews, the counts logs of legs 1 and 2,
and the sibling review REVIEW-EBC-MODE-TYPES (branch `task/review-ebc-mode-types`).

**Verdict: not a rabbit hole in its product work, which is done, approved and measured. About 40% of its hours went
into a sub-thread that is one: making a lexical scanner (memo-sites) precise. The last leg is merge-only. Leg 1's diff was never code-reviewed. Read now (section 5),
it is correct, but its compile-time enforcement is not what brief 1 asked for. Continue, with the changes in
section 4.**

## 1. Premises that look false

**1a. "No measured gain recorded in runs.impact" is false.** The gain was measured but never entered.

| row (cbench_time, instr/call) | leg 1 base (Zen 1, `ebc-derive-once-base-counts`, 00:20) | after leg 2 (Skylake-SP, `ebc-derive-once-2-counts3`, 08:24, verified rc 0) | glibc 2.39 |
|---|---:|---:|---:|
| `strptime_iso` libniji | 4179.1 | **1328.3** | 475.6 / 475.4 |
| `strftime_iso` libniji (control) | 746.8 | 742.6 | 1331.4 / 1313.0 |

That is -68% instructions per call; the ratio to the reference goes from 8.79 to 2.79. Attribution: both runs
measure code on the same base, `1ff4cfa16` (the chain has never merged next). The glibc column and the strftime
control are flat. The code change on that path is `strptime` reading the encoding, eras and alt-digits facts from
the locale record (`crates/core/src/time/parse.rs`) instead of deriving them on every call. Caveat: the before and
after numbers come from different hosts (Zen 1 and Skylake-SP). Instruction counts transfer well, as both control
rows show, but a same-host pair should be on record before anyone quotes this as landed.

Why it is missing: leg 1's report has `after: "counts2 pending"`, and counts2 died at the layout check before the
bench ran. Leg 2 handed back PENDING JOBS with `after: null, measured: false`, and the verifier passed counts3
without writing its numbers back. Legs 3 and 4 only reported scanner corrections. This is the same defect as the
sibling review's 1a: a continuation never restates an ancestor's gain. It is now the second chain in a day.
Flagged as #10995.

**1b. "3 failure reds".** Four reds: verify (layout bin), code review R1, code review R2 (ruled by the coordinator
at the cap), and a CI CONFLICT. The tripwire leaves the CI CONFLICT out of the red count but counts the story it
created (-5) toward "5 stories >= 5". Same as sibling 1b. The cost threshold ($21.55 >= $20) was crossed on its
own.

**1c. The original brief's numbers were already stale when it ran.** The brief said strptime costs "4870
instructions", but the base run measured 4179.1. It said "14 `*Memo`/`*Cache` types and 10 memo statics", but
leg 1's mechanical rule found 12 types, 4 statics, 13 once cells and 11 raw item reads (#10582). None of this
changed the work, but it shows inventory numbers being carried into briefs without a recount.

**1d. EBC-DERIVE-ONCE-5's premise line is unreadable.** Every number carries "(to recheck on current next)" four
times, once per generation. The marker also lands inside "design analysis section 5 (...)" and inside "6/6". The
sibling review reported the same defect (its 1c) at 11:22. -5 was generated at 13:54 and still has it, so the
generator is unfixed and every new continuation copies the noise forward.

**1e. "This run only merges" (-5) understates the merge.** The branch is 264 commits behind next, with 15 next
commits on the same files (xtask `main.rs`/`precheck.rs`/`plants/reach.rs`, `locale/mod.rs`, `time/parse.rs`).
XTASK-SPLIT-4 (running) also rewrites `xtask/src/plants.rs` and adds `plants/*`, next to this chain's
`plants/reach.rs` -> `rustlex.rs` extraction. It is still a mechanical merge, but not a one-line one.

## 2. Cost vs gain

| leg | hours | what it did | red |
|---|---:|---|---|
| 1 | 3.3 | locale facts record, readers switched, `cpu::ready` emptied in libc, memo-sites check (40-row baseline) | layout: start-up `.data1+.bss` bin +8 B over a zero-headroom bin |
| 2 | 2.8 | facts moved to a first-use cell (the coordinator's correct redirect: no start-up cost); scanner split fix | R1: scanner false rows (`use` trees, fragments) |
| 3 | 3.4 | scanner rewritten on a shared Rust lexer (`xtask rustlex`); baseline 42 -> 39 rows | R2: `,` inside `<...>` ends a part |
| 4 | 1.1 | generic-comma fix; R3 APPROVE | CI CONFLICT, `xtask/src/main.rs` (one-line check array) |

- **Product gain: measured** (1a), -68% strptime instructions per call, on an approved change (R1 already called
  the record "sound"). It has not landed, so users do not have it yet.
- **Cost of the scanner sub-thread:** legs 3 and 4 and part of leg 2, about 4.5-5.5 of 10.6 agent hours. Measured
  return: 3 false rows removed from a baseline (42 -> 39) and one false row per generic once. Nothing reaches a
  user, and the remaining limits are documented (`<` before `,` in literals and match arms, alias imports). This
  is what makes the chain look like a rabbit hole, and it is systemic (3b).
- **Not measured, still owed by the original acceptance:** the first-read cost of the record now that it is filled
  on first use. Brief 1 asked for the setlocale/newlocale record-build cost; `newlocale_free` is 12222.9 after, but
  there is no before. The wide-numeric paths (R1 note 1, #10890) are also unmeasured: no bench row covers wcstod,
  wcstol or wide scanf.
- **Remaining strptime gap:** 1328 vs 475 (2.79x). That is STRPTIME-SETUP-ONCE's (running, stacked on this
  chain) and #506's (STRPTIME-INPUT-CURSOR).

## 3. Processes due for a rethink

**3a. A gain measured by an ancestor leg never reaches runs.impact** (1a). Two chains in one day. The fix belongs in
the ops batch with the tripwire accounting (sibling 3d): either the verifier writes a counts job's rows back to the
run's impact entries, or the continuation template asks the last leg to restate and re-measure its ancestors'
impact rows. The first is better, because it needs no agent to remember.

**3b. Four lexical allow-list scanners in one day, each refined by code review.** memo-sites (this chain),
mode-reads (EBC-MODE-TYPES), measure-sites (PRECHECK-WASTE-CHECKS) and text-reads (TEXT-CURSOR, withdrawn as a
duplicate, #10490). Each is a token matcher with its own baseline TSV and its own line in `static_list()`. Each
review round finds another hole of the same family. Here that was R1 (`use` trees, fragments) and R2 (generics);
the sibling chain had aliases and spacing. PRINCIPLES item 5 says to enforce in code: types, crate boundaries,
lint. The tree already has the strongest form for most of memo-sites. `clippy.toml` holds `disallowed-methods`
with `#![deny(clippy::disallowed_methods)]` in each library crate root (S8, fallible allocation).
`disallowed-types` would cover memo-sites' `once` kind (13 rows) and most of its `static` kind (4 rows) through
resolved paths. That means no lexer, no false rows from generics or `use` trees, and no `static_list` line. Each
allowance would be a `#[expect(clippy::disallowed_types, reason = "...")]` at its site, where reviewers see it.
The `raw-item` kind (10 rows) is what brief 1 asked to fail compilation; visibility does that, and a scanner does
not. The `type` kind (12 rows, `*Memo`/`*Cache` names) is a naming heuristic that a rename defeats, so it should
be advisory at most. Owed #475 (DYLINT-MEASURE-SITES, owner-approved "one lint") is the natural home for what
clippy cannot express. I have not built a disallowed-types spike: one short run decides it (build the tree with
OnceCell/OnceLock disallowed, count the sites).

**3c. Code review blocks product work on scanner false positives.** R1 and R2 each had one blocking finding, and
both were false rows in a baselined check. A false row costs one allow-list line, not a wrong product. The
coordinator's ruling at the round-2 cap was defensible, because the module doc claimed the opposite of what the
code did. But the rule that would have saved legs 3 and 4 is: a false positive in a baselined scanner is a note
plus a follow-up, unless it hides a true positive. R2's case did not hide one.

**3d. The one-line `static_list()` array conflict was predicted 10.5 hours before it hit.** Leg 1's report
(03:12) raised it as a ruling: "memo-sites and PRECHECK-WASTE-CHECKS both extend static_list() ... the second
resolves the one-line array". The answer was "whichever lands second resolves" (#10579), and that turned into a
full continuation story and this review. XTASK-CHECK-REGISTRY (#491) is the structural fix, but it waits on
XTASK-SPLIT-4, itself in its 4th leg. A cheap interim exists now: one check per line, sorted, in `static_list()`
and the `mod` block. git then merges insertions at different places without a conflict, and CI's `merge_next`
rejects only the shape it already flags ("mod lines not one block"). The same applies to the other stories
queued behind EBC-MODE-TYPES-5 and XTASK-SPLIT-4, which edit the same line.

**3e. Leg 2's eras-fact plant needed `rm -rf target/test-locales` to stop timefmt_products printing "SKIPPED: no
localedef"** under the mutant in a plants copy (#10748, #10821, #10891; cause not found). Rule 4 allows a skip
only when the capability is truly absent. A test that skips under a mutant can hide an uncaught plant across every
story that plants locale code. It is routed as a debt but not owned by a story yet.

## 4. Recommendation

**Continue, with named changes.**

1. Release EBC-DERIVE-ONCE-5 as merge-only, Size S, scope frozen (LOG 12-09 practice, #9806). Add one counts job
   on the merged head (cbench_time and cbench_locale), with the base on current next on the same host. Its report
   restates leg 2's strptime gain as re-measured, so the gain is on record when the chain lands. Whether -5 merges
   before or after XTASK-SPLIT-4 lands makes one conflict either way. Do not hold it for the split.
2. Freeze memo-sites at the approved head: no further precision rounds. The follow-up is the disallowed-types or
   dylint replacement (3b), not more lexer rules. R2's three open notes and the documented limits go to that
   story, not to a leg of this chain.
3. Ops batch: verifier writes counts rows to runs.impact, or the template restates ancestor gains (3a). Make the
   brief generator idempotent (1d). Same tripwire fixes as the sibling review (1b).
4. Route the unmeasured items as a counts debt: record first-read cost, and wide-numeric paths (one bench row:
   wcstod or wide scanf in a non-C locale).
5. Follow-up story (not -5): make the raw-item rule a compile error, as brief 1 asked (section 5). Give
   `langinfo` a typed key, and narrow `table`/`data`.

Not stop: the product change is approved, measured and small (about 360 lines in crates). Not a RETHINK of the
record design: R1 found it sound and leg 2's first-use placement keeps start-up untouched. A rethink is due for
the enforcement idiom (3b), across the four scanners, not for this chain.

## 5. Whole chain against next: what no code review saw

Each review was incremental. R1's base was `origin/task/ebc-derive-once`, R2's was leg 2's branch, and R3's was
leg 3's. Leg 1's own diff never had a code review: the `cpu::ready` change, the `langinfo` accessors, the boundary
call sites, the bench row and the release note. I read the whole chain from `1ff4cfa16` to `task/ebc-derive-once-4`
outside the files R1 covered.

- **Wide numeric accessors: equivalent, edge cases included.** Old `wradix`: a word that does not fit `i32`, or a
  bytes item, gives `.`. New: `facts.wradix.map_or(0x2E, try_from.unwrap_or(0x2E))`, the same. `wthousands`: a
  nonzero unfit word gives `([0], 1)` both before and after. scanf's wide word: bytes give 0 both before and after.
  A hostile locale file gets the same results as before.
- **`cpu::ready` is empty under the `runtime` feature, which only `crates/libc-so` enables.** It is correct.
  `cpu::decide` runs in `runtime::start` for both PIE and non-PIE `__libc_start_main`, and scans before that run
  the SSE2 default, which is correct but slower. Being an empty `#[inline]` fn, it costs nothing by construction,
  which meets brief 1's "or show it is free". One behaviour change is unmeasured: in a dynamic program, the
  shared objects' constructors run before `__libc_start_main`. Their libc scans now always take the SSE2 kernels,
  where before the first scan decided the paths. The start-up rows passed their limits in counts3, but no row
  isolates a constructor-heavy library (C++ static initialisation). Low risk, so a note only.
- **The compile-time half of brief 1's enforcement is not met as written.** "Reading a raw locale item outside
  the record module fails to compile (show the error)" fails for three reasons:
  - `Locale::item`/`string` are `pub(crate)` across the whole `niji` crate, not `pub(in <record module>)`.
  - `pub fn langinfo`/`langinfo_string` (`crates/core/src/locale/mod.rs:340-348`, added in leg 1) are public
    aliases of them. Only memo-sites' name match holds them back.
  - Two public raw routes are not matched at all: `Locale::table(cat)` -> `Tab::get`/`item`, and
    `Locale::data(cat)` -> `File::item`/`string` (`locale/file.rs:175,195`).

  No raw read through those routes is in the tree today. But the guard is a lexical list of method names, the same
  weakness as 3b, and no review looked at it. The fix belongs to the record's follow-up, not to -5. Give the C
  interfaces (`nl_langinfo`, `localeconv`, `rpmatch`) a typed item key, so `langinfo` cannot be used to derive a
  fact, or move their item glue into the locale module. Then narrow `table`/`data` to what boundary and legacy
  use them for (identity checks: `same`).
- **The rest is mechanical:** the renames in `boundary/src/locale.rs`, `printf.rs`'s `outdigit`, the fuzz
  targets, the `hot_text_products` symbol name (R1 saw it), and an accurate release note. One small point: the
  comment on the new `strptime_iso` bench row describes libniji's implementation in a file that measures both
  libraries. The comment rule asks for what the row measures.

## 6. Not tracked yet (E5)

- The strptime gain itself (1a): not in runs.impact, nowhere in owes.
- The `static_list()` one-entry-per-line interim (3d): not in owes; #491 covers only the structural fix.
- A disallowed-types or dylint replacement for memo-sites and mode-reads (3b): #475 covers measure-sites only.
- The test-locale skip under a mutant (3e): findings #10821 and #10891 exist, no story yet.
- Raw locale item reads are guarded only by name (section 5): `langinfo` aliases, `table`/`data` routes. No
  finding or owed item yet.
- Coordinator note (13:58Z): the premise is refuted (CHR-3), and the tripwire defect is friction item 12.
  Sections 1a and 3a are covered there.
