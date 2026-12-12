# EFFICIENT-BY-CONSTRUCTION-DESIGN-ANALYSIS: making the efficient choice the only easy one

Design report (story EFFICIENT-BY-CONSTRUCTION). It changes no product code: the prototypes are patches under
`handoff/efficient-by-construction/proto/`, applied in a scratch copy by the counts job. The premise is the owner's
(12-10): "structure this code so that the agents, as much as possible, *cannot* make the wrong choice", the wrong
choice being "piecemeal one-off fixes that do provide gains but make the code more difficult to follow". The owner's
12-10 notes to this story set the frame. This is ongoing guidance, not a revamp: a pillar is adopted when a story
meets the code it covers, most valuable first, and nothing is frozen. The goal is code that is correct by
construction; readability follows from that. A local gain in the meantime is taken only where something is truly
slow. Enforcement must make the local shortcut the harder path. A right local fix is allowed when it is documented.
The principle covers code, tests and tooling. Each pillar below says what it does to the code-health signals
(duplication, one-off shortcuts, exceptions). Evidence: base `9b818d928`, the census in section 1, PERF-PATTERN-AUDIT's
inventory (`handoff/perf-pattern-audit/INVENTORY.md` on its branch: 15 instances, 464 whole-measure sites), and the
counts jobs `efficient-by-construction-counts-1` (fast profile) and `-counts-2` (shipped profile) on a Haswell build
host (Xeon E5-2697 v3). Pillar 7 (PGO, BOLT, per-CPU kernel tuning) is measured separately in BUILD-PGO-BOLT-PROBE
and is not repeated here.

**Answer in one paragraph.** One-off fixes keep appearing because the easy path forces waste and nothing marks a
shortcut as one. The only general reader of C text measures it whole (`strz`: 293 call sites, plus `wcsz` 108,
`strz_n` 21). The engines take `&[T]`. Grammars exist once per entry shape: three integer parsers in `core`. Facts are
derived again per call, with a memo added after the fact (14 `*Memo`/`*Cache` types). Constants are checked at run
time (21 literal paths scanned for a NUL). Placement is kept in hand lists (`startup-state.list`, 166 entries;
hot-text keys that broke `xtask so` when unrelated code moved). Every lock site asks the thread mode itself (31
`alone()` sites; `rt::heap` cannot ask at all). Each pillar replaces one such idiom with a primitive. Using the
primitive is the short path; working around it takes a compile error, a visibility change or an allow-list row with
a reason, and all three show up in review. The measured prototype for pillars 1 and 2 removes three integer grammars
in favour of one engine that reads C text in place. All six touched test targets pass, and 2035 edge-input results
match the reference library. 13 of the 15 C-text rows are faster, by 15 to 420 instructions per call
(`atoi` drops to 0.50-0.63x the reference). Plain decimal `strtol` stays slower than today's special-cased
head: 211 against 144 instructions, with the reference at 198 (section 9). The pillar-4 prototype turns 16 run-time literal scans into
constants checked at build time. Pillar 1 is fast-tracked as TEXT-CURSOR (owner 12-10). Section 3 reviews its
interface against this prototype, and the other pillars are designed to fit it.

## 0. Decision rule (stated before the measurements)

A pillar is recommended as a rule with enforcement when:
- its prototype, in the shipped profile, makes no measured row slower and at least one real entry point faster (or,
  for a maintenance-only pillar, retires a hand-kept artefact at no measured cost); and
- the wrong way can be made to fail to compile or fail precheck, with an allow-list for reasoned exceptions.

A pillar that meets only the first condition stays guidance. One that meets neither is dropped.

## 1. Census: the idioms that pull toward one-off fixes (base 9b818d928)

Counts over `crates/*/src` (tests excluded) by `handoff/efficient-by-construction/census.sh`. The inventory counts
the measure family a little differently (291 `strz`, 109 `wcsz`, 40 `strz_opt`, 16 `strz_mut*`: 464 sites).

| idiom | sites | what it forces | pillar |
|---|---|---|---|
| `strz::strz(` whole-measure reader | 293 in 23 files (`strz(` any path: 301 in 24) | a length scan before any work, whatever the answer needs | 1 |
| `wcsz(` (wide; a Rust unit loop, no scanner) | 108 in 6 files | 5 instructions per unit before any work | 1 |
| `strz_n(` bounded heads | 21 in 4 files; the shortcut ones: `STRTOL_HEAD = 20`, `STRTOD_HEAD = 64` (s08_numeric.rs:35, 712) | a second path beside the general one, per entry point | 1, 2 |
| integer grammars in `core::num::parse` | 3: `prefix`+`digits` (slices), `parse_i64_short` (the head), `read_integer` (scanf's cursor, D-12.37) | three copies of sign, prefix and overflow rules, and a test that checks they agree | 2 |
| tier-named functions (`*_short`, `*_fast`, `*_quick`, `*_simple`, `*_lone`) | 73 in 31 files (most in libm, where the two-phase tier is the design: LIBM-DESIGN-ANALYSIS) | a second engine per job | 2 |
| `*Memo`/`*Cache` types; memo statics | 14 types; 10 statics | per-site memory of a derived fact | 3 |
| `locale::current()` then a derivation | 83 calls in 20 files | the derived fact is looked up per call; strptime rebuilds its name tables (4870 vs 465 instructions) | 3 |
| run-time scan of a literal path (`KStr::from_nul_terminated(b"..")`) | 21 in 17 files | a NUL scan and a dead error arm per call | 4 |
| hand-kept placement lists | `startup-state.list` 166 entries; hot-text keys (SETLOCALE-C-ROWS: `getopt::next` stopped being its own function, `xtask so` refused, the keys were repaired by hand; DL-LIBC-START-10: merge conflicts in the key lists) | edits far from the code they place | 5 |
| thread-mode checks at each site (`alone()`, `LOCK_ALONE`) | 31 in 5 files; none in `rt` | each lock must remember to ask; the large-block heap path cannot (inventory #14: 4 locked operations per 256 KiB malloc/free, reference 0) | 6 |

## 2. The common shape of every pillar

Each pillar has four parts. The **primitive** is a type, trait or constructor that does the job efficiently by
default. **Enforcement** is a compile error where the type system can carry the rule: visibility, a trait bound, a
`const` evaluation. Where it cannot, a precheck lint takes over. There is one lint family, extending
PRECHECK-WASTE-CHECKS's strz allow-list lint as the coordinator ruled ("extend it, do not add a second"). It has one allow-list, PRECHECK-WASTE-CHECKS's: one line per site (function, reader, reason), seeded from the
inventory's 464 sites. The other pillars add their patterns to the same lint and the same file. The reason comes from the pillar's closed vocabulary,
and the row count is a ratchet that may only fall. The reason `legacy` is accepted only for rows in the baseline taken
when the rule lands. The **escape hatch** is a documented local fix: a `LOCAL(<reason>)` comment at the site and an
allow-list row, with the why in the handoff. It is allowed when the cause really is local, so a bypass is visible,
reasoned and counted. **Migration** happens as stories meet the code: the baseline rows shrink story by story, with
no freeze and no mass rewrite.

## 3. Pillar 1: interfaces that cannot force wasted work

**Design.** Engines read C text through a source, not a slice of known length:
- `niji::text::Source`: today `niji::num::parse::Cursor`, moved and widened. It has `peek` and `bump`, plus bulk
  hooks the source may implement: `digits` (exists), `span(set)` for PERF-SPAN-CURSOR and PRINTF-LITERAL-SPAN, and
  `window()` for a FILE buffer, as in STDIO-ENGINE-DESIGN-ANALYSIS B.
- `strz::ZCursor` (the prototype; final name `strz::Text`) reads in place and never passes the NUL. `bump` advances
  only past a byte `peek` read as non-NUL, so no engine bug can make it read out of bounds. Each byte is read once, and
  the answer agrees with the bytes read (D-4.21).
- A length the caller needs comes out of the same pass: `strto_int` returns `used`, which gives `*endptr`.
- Slices remain one source among others (`SliceCursor`), for text whose length is already known.
- Wide text gets the same type over 32-bit units once the C layer has a wide scanner. That primitive is missing
  today (inventory root cause 2; adopter PERF-WIDE-CURSOR).

`strz()` stays for operations whose answer needs the whole text, each with a reason at the site: copying (strdup,
strcpy), the length as the result (strlen), both ends (strrchr), a hash or a whole-text key, a kernel API that takes a
length. It is renamed `strz::whole(p, Whole::Copy)`, so the reason is a value in the code, visible and countable.

**Enforcement.**
1. Compile-time. Engines in `core` and `legacy` take `impl Source` in their `pub` API; the `&[T]` forms become
   `pub(crate)`. A boundary caller then has nothing to pass a measured slice to unless it states a `Whole` reason.
2. Precheck: the strz allow-list lint (PRECHECK-WASTE-CHECKS). It refuses a `whole(..)` or `wcsz(..)` call without a
   row, and refuses the reason `legacy` outside the baseline. Its baseline is today's sites (section 1).
3. The unsafe audit restricts category `UNSAFE(slice)` to `strz.rs`. A raw byte reader written anywhere else then
   fails the existing `unsafe-audit` static check.

**What a bypass takes.** An agent has to add a `Whole::<reason>` and an allow-list row (both reviewed), or write
`unsafe` outside `strz.rs` (refused). The cursor path needs neither.

**Brief: TEXT-CURSOR** (fast-tracked, priority 92; not briefed again here). Its first adopters are the wide
functions. PERF-NUM-PARSE-CURSOR (the narrow integer family, starting from this prototype), PERF-SPAN-CURSOR,
PRINTF-LITERAL-SPAN and STRPTIME-SETUP-ONCE follow its adoption guide, and each removes its sites' baseline rows.

**Review of TEXT-CURSOR's interface, from the prototype.**
1. **One cursor trait.** scanf already reads through `niji::num::parse::Cursor` (D-12.37). TEXT-CURSOR's cursor should
   be that trait, moved and widened, not a second one beside it. Otherwise pillar 2 starts with two input models.
2. **Bulk hooks belong to the source.** Unit-at-a-time `peek`/`bump` costs bookkeeping per unit. The trait's `digits`
   hook, supplied by the C-text cursor as a raw loop, removes it from the digit loop. It did not close the gap to the
   20-byte head on plain decimal strtol (211 against 144; section 9.1), so per-call overhead matters as much as
   per-unit overhead: keep the generic entry's fixed cost small. TEXT-CURSOR's vectorised reads should surface the same way: `span(set)` and `find(unit)` for
   searches, and `window()` for engines that work on slices (comparisons, the printf literal span). `window()` lends
   the units up to the end of the current aligned block or the NUL, so no engine needs a measured slice.
3. **Safety by construction.** `bump` moves only past a unit read as non-NUL, so an engine bug cannot make the cursor
   read past the terminator. Window reads must keep that property.
4. **The position comes from the cursor.** The prototype counts units in a wrapper (`Counted`). The cursor should
   expose `taken()` (a pointer difference), so `*endptr` costs nothing.
5. **A grammar detail for PERF-NUM-PARSE-CURSOR.** `read_integer` accepted `0b` under base 2 always; strtol's C99
   symbol must not. The prototype moves the rule into `bin`, and scanf's `%b` passes `bin: true`.

**Code-health signals.** One-off shortcuts: the heads (`STRTOL_HEAD`, `STRTOD_HEAD`) and the per-family "measure only
N bytes" paths go. Exceptions: the whole-measure sites become reasoned, counted rows, and that count is the signal.
Duplication: none added. The prototype removes 19 `strz` and 1 `strz_n` sites from s08_numeric.rs.

## 4. Pillar 2: one engine per job

**Design.**
- Each grammar or algorithm lives in one engine, generic over its source (`Source`) and its sink (`Out`, as printf
  already is: PRINTF-ONE-ENGINE), and monomorphised.
- Entry points are adapters: convert arguments, choose the source, call the engine, convert the result.
- A fast path for a common shape belongs inside the engine or in the source's bulk hook, never beside it. The
  prototype tests this rule. Its first build was slower than the 20-byte head on plain decimal `strtol` (212 against
  147). Supplying the bulk digit loop from the source (`ZCursor::digits`) left that unchanged in the shipped profile
  (211 against 144). So the remaining cost is the generic path's fixed overhead, not the per-byte loop. The adopter
  has to find it inside the engine before landing (section 12, decision 5).
- One engine also retires the tests that only check two tiers agree. The prototype deletes `short_path_agrees`
  (s08_numeric_clauses.rs), because its property now holds by construction.

**Enforcement.**
1. Visibility: a grammar's module exports only its engine and result types. Its helpers are `pub(crate)` or private,
   so a boundary shortcut cannot call into the middle of the grammar.
2. Precheck. The existing `purity` check (export bodies: conversions and one call) widens to boundary helper
   functions that receive C text: no `loop`, `while` or `for` over text outside `strz.rs`. The boundary cannot hold a
   parser. A new tier-named function (`*_short`, `*_fast`, `*_quick`, `*_simple`, `*_lone`) in `core`, `legacy` or
   `boundary` needs an allow-list row. libm's quick tiers are rows with the reason `two-phase-design`
   (LIBM-DESIGN-ANALYSIS).
3. This enforcement is weaker than pillar 1's. A copied grammar inside `core` is caught by review and by
   CODE-HEALTH-BASELINE's duplication signal, not by the compiler. The report says so rather than claim more.

**What a bypass takes.** Exporting a second `pub` entry from the grammar's module, or a tier-named function with a
row, or a loop in the boundary (refused). Each is visible in the diff.

**Migration.**
- Integer text: the prototype. `strtol`, `strtoul`, `atoi`, `atol`, scanf's `%d`/`%i`/`%x`/`%b` and the slice parse
  share `read_integer`. This is STDIO-ENGINE-DESIGN-ANALYSIS B's "strtol and scanf share one parser".
- Float text: STDIO-ENGINE-DESIGN-ANALYSIS C (STRTOD-PARSE-CORE) over a `Source`.
- printf: done.

**Code-health signals.** Duplication falls from 3 integer grammars to 1 (the slice front end `prefix`+`digits`,
`parse_i64_short` and `strtol_short` are removed). Shortcuts: the strtol head path goes. Tests: one equivalence test
(21 lines) goes.

## 5. Pillar 3: derive once, by construction

**Design.** Facts derived from stable inputs live in a record built once, at the moment the input is fixed:
- loader: the object record (LOADER-OBJECT-RECORD, landed);
- locale: `LocaleFacts`, built by `setlocale`/`newlocale`. It holds the radix, separators, grouping, class tables,
  and the month and day name tables that strptime rebuilds per call today (STRPTIME-SETUP-ONCE);
- CPU: `CpuFacts`, decided at start. `cpu::ready()`, which runs before every C-layer scan, then has nothing left to
  check.

Code receives `&Facts`. The parsers of the raw inputs (locale data, CPUID leaves, ELF dynamic arrays) are private to
the module that builds the record, so recomputing a fact elsewhere cannot be written.

**Enforcement.**
1. Visibility: raw-input readers are `pub(in <record module>)`; this is a compile error outside it.
2. Precheck: a new `*Memo` or `*Cache` type, a `OnceLock` or a memo static outside a record module needs an
   allow-list row naming its key and why the record cannot hold it. The baseline is the 14 types and 10 statics of
   section 1.

**What a bypass takes.** Widening a reader's visibility, or adding a row. Both are reviewed.

**Migration.**
- STRPTIME-SETUP-ONCE first: 4870 instructions against the reference's 465 (inventory #9).
- Then the locale facts that strtod, printf and the ctype paths read.
- The loader is done.

**Measured precedent (not re-measured here).** LOADER-OBJECT-RECORD's own counts: the first `dlsym` went from 491,766
to 445,873 instructions (faults 153 to 144), and `dlopen` of 52 libraries from 29.78M to 15.99M. A locale prototype
was not built in this run (section 12).

**Code-health signals.** One-off memos fall: each record replaces the memos of its domain. Duplication of derivations
falls. Exceptions become named rows.

## 6. Pillar 4: build time by default

**Design.**
- Anything derivable from constants is a `const` or a generated table, evaluated by the compiler, not at run time.
  The prototype adds `KStr::lit`, a `const fn`: a literal without its terminator, or with an interior NUL, fails the
  build.
- Call sites write `const { KStr::lit(b"/proc/loadavg\0") }`, which has no run-time scan and no `Result` to unwrap.
  The `?`, `.ok()?` and `let Ok(..) else { return false }` arms disappear, and with them a class of untested error
  paths.
- The same applies to locale names compared at run time and to any table a build script can produce. The house
  already generates math and Unicode tables with freshness checks.
- Decisions that depend on the program's shape are made at link time. Precedents: the link-time `realloc` key
  (#10296) and the link-edge words (D-22.16).

**Enforcement.** Precheck refuses `from_nul_terminated(b"` and other run-time constructors called with a literal,
since the `const` form exists. The rule is exact and has no false positives. The 5 sites the prototype left (shapes
that chain `and_then`) migrate by hand.

**What a bypass takes.** Building the bytes at run time on purpose, which review sees.

**Migration.** Mechanical; one story for the 21 sites. The gain is small per call (section 9) but paid on every call
and every start that reaches them: STATIC-MALLOC-PROFILE part L measured 40-60 instructions per static `setlocale`
process for one such literal, plus alignment jitter.

**Code-health signals.** Exceptions fall (dead error arms go). No duplication change.

## 7. Pillar 5: pay for what you use, declared in code

**Design.**
- A phase is written on the code and data it describes: `phase!(startup(<group>); static FOO: ..)`, `#[cold]` for rare
  functions, and the default for first use.
- The macro gives the item a section name that carries the phase. `xtask so`'s placement (coldbss.rs
  `move_startup_state`, the hot-text grouping) collects by that name instead of reading `startup-state.list` or key
  files.
- Laziness follows the same declaration: a `first-use` item is initialised where it is first needed, never at start.
- The existing tests stay as the backstop. `init_startup_data_accesses_are_in_the_data1_cluster` names any start-up
  touch outside the cluster, and the fix becomes an attribute next to the static, not a list line.

**Enforcement.**
1. `startup-state.list` is deleted.
2. Precheck refuses a raw `#[link_section]` outside the phase macro (1 today) and any new placement list in
   `crates/libc-so`.

**What a bypass takes.** Editing xtask's placement code, which review sees.

**Migration.** Do this when the start-up list next has to change, after pillars 1, 6 and 3. It has no instruction
gain; the gain is maintenance (the getopt case: a key list broke a build after an unrelated change).

**Measured.** Not in this run. The brief's acceptance requires the start-up pair rows and faults unchanged, with the
list gone.

**Code-health signals.** Hand-kept artefacts fall by one list (166 entries). One-off fixes such as key repairs and
merge resolutions of lists stop. No new exceptions.

## 8. Pillar 6: mode and capability as types

**Design.**
- Thread mode: `Alone` and `Shared` zero-sized types implement `Mode`, with `M::Lock` guards and `M::atomic` RMW
  helpers. `Alone`'s versions compile to nothing or to plain loads and stores.
- An entry point reads the mode once and calls `engine::<Alone>` or `engine::<Shared>`. Code below the entry never
  asks.
- The mode primitive moves from `boundary` (thread.rs:304) into `rt`, so `rt::heap` can see it (inventory root
  cause 4).
- The right to allocate is a capability token, `Alloc<'_>`. Allocating functions take it. Contexts that must not
  allocate (signal handlers, the fork child, async-signal-safe entries, the loader before relocation) never hold one,
  so calling an allocating helper from them fails to compile. The existing `fork-child-alloc` lint becomes the
  fallback for C-layer paths.

**Enforcement.**
1. `alone()` and `LOCK_ALONE` are private to `rt::thread::mode`. Precheck refuses a read of them anywhere else; the
   baseline is 31 sites.
2. Lock types are constructible only through `Mode`.
3. Allocating constructors require `Alloc`.

**What a bypass takes.** Reading the mode byte directly (refused), or forging an `Alloc` (its constructor is
`unsafe` in `boundary`, under the audit).

**Migration.**
- HEAP-LARGE-MODE first: 4 locked operations per 256 KiB malloc/free pair with one thread; the reference has none.
- Then stdio and sync as their stories touch them.

**Measured.** Not in this run. Note that instruction counts cannot see a locked operation (inventory root cause 5),
so HEAP-LARGE-MODE's acceptance includes timing on a booked host.

**Code-health signals.** One-off shortcuts fall: 31 per-site checks become one dispatch per entry. Exceptions become
rows. No duplication, because the engine is monomorphised, not copied.

## 9. Measurements (prototype; user-space instructions per call; `loop` = the harness's own 12)

Patch `proto/p1-cursor-engine.patch` (pillars 1+2: 6 files, +243/-202) and `proto/p4-const-literals.patch` (pillar 4:
14 files, +31/-16), harness `proto/count.c`, job script `proto/run_counts.sh`, table `proto/table.py`. Before the
counts, the job runs the patched tree's tests. All six pass: `niji --lib num::parse`, `niji` s08_numeric_clauses and
scanf_engine, `niji-legacy --lib`, `niji-boundary` s08_numeric_symbols and s12_stdio_symbols. It then compares value,
end offset and errno for every touched symbol (`strtol`, `__isoc23_strtol`, `strtoul`, `__isoc23_strtoul`, `atoi`,
`atol`) on 55 edge inputs and 9 bases against the reference library. The prototype is identical on all 2035 lines.

### 9.1 Shipped profile (job `efficient-by-construction-counts-2`; medians of 3 interleaved runs)

Prototype = head + both patches; every row's spread over the 3 runs was 0.0.

| row | reference (dynamic) | reference (static) | libniji head | libniji prototype | prototype - head | prototype / reference |
|---|---|---|---|---|---|---|
| loop (harness only) | 12 | 12 | 12 | 12 | 0 | 1.00x |
| strtol_dec5 | 198 | 198 | 144 | 211 | **+67** | 1.07x |
| strtol_space_dec5 | 209 | 209 | 337 | 231 | -106 | 1.11x |
| strtol_base0_hex | 201 | 201 | 336 | 238 | -98 | 1.18x |
| strtol_hex16 | 200 | 200 | 294 | 207 | -87 | 1.03x |
| strtol_dec5_tail200 | 205 | 205 | 145 | 211 | **+66** | 1.03x |
| strtoll_min19 | 481 | 481 | 806 | 482 | -324 | 1.00x |
| strtoul_dec10 | 302 | 302 | 317 | 302 | -15 | 1.00x |
| strtoul_dec5_tail200 | 209 | 209 | 264 | 207 | -57 | 0.99x |
| strtoul_hex1_tail4k | 133 | 133 | 505 | 135 | -370 | 1.02x |
| atoi_dec5 | 203 | 203 | 231 | 128 | -103 | 0.63x |
| atoi_dec4_tail200 | 190 | 190 | 242 | 113 | -129 | 0.59x |
| atoi_dec1_tail4k | 135 | 135 | 488 | 68 | -420 | 0.50x |
| atol_dec13 | 359 | 359 | 399 | 248 | -151 | 0.69x |
| strtod_control (untouched) | 899 | 890 | 288 | 288 | 0 | 0.32x |
| getloadavg_p4 | 72 | 72 | 772 | 772 | 0 | 10.72x |
| nprocs_conf_p4 (`sysconf(_SC_NPROCESSORS_CONF)`) | 476 | 476 | 4946 | 4904 | -42 | 10.30x |

**Pillars 1+2.**
- The head's cost grows with the text wherever it measures. `atoi` goes from 231 to 488 at a 4 KiB tail, and
  `strtoul` from 264 to 505.
- The prototype's cost does not grow: `atoi` is 68 to 128, and `strtoul` 135 to 207.
- The rows the head never special-cased fall by 87 to 324: white space, hex, 19 digits.
- The two plain decimal `strtol` rows rise by 67. The head's 20-byte path there is already below the reference (144
  against 198), and the generic entry is not (211).

**Pillar 4.**
- `sysconf(_SC_NPROCESSORS_CONF)` falls by 42 (the 24-byte literal's scan).
- `getloadavg` is unchanged: the shipped build already folds the scan of its 14-byte literal.
- No row is slower. The gain is small, as predicted. The value is the build-time check and the removed error arms.

**Against the decision rule (section 0).**
- Pillar 4 meets it.
- Pillars 1+2 meet it on 13 of 15 rows. The two plain decimal rows must be closed inside the engine before the adopter
  lands, or the owner rules on a documented local head (section 12, decision 5).
- Pillars 3, 5 and 6 were not measured here.

**Found on the way, outside this story.** By user-space instructions, libniji's `getloadavg` is 10.7x the reference
and `sysconf(_SC_NPROCESSORS_CONF)` 10.4x (the table's last two rows). Neither is in the inventory. Time is
dominated by the system calls; the instructions are libniji's parsing.

### 9.2 First build, fast profile (job `efficient-by-construction-counts-1`; validation run)

Before the source supplied the bulk digit loop:
- Every touched row got faster except plain decimal `strtol`: 147 to 212 for `"12345"` and 148 to 219 with a 200-byte
  tail. Today's special-cased 20-byte head (147) beats the reference (198) there. The generic loop paid per-byte
  `peek`/`bump` bookkeeping.
- The other rows: `strtoll` 19 digits 810 to 496; `strtoul` hex with a 4 KiB tail 506 to 139; `atoi` 233 to 144, and
  490 to 75 with a 4 KiB tail; `atol` 401 to 288. The `strtod` control row was equal (288).

That regression is why the source now supplies the digit loop. In the shipped profile it made no difference to
the two decimal rows (section 9.1), so the gap is fixed overhead in the generic entry.

## 10. Migration order (by measured gain and by the shortcuts each step retires)

| step | pillar | adopter stories | measured gain (instructions per call) | shortcuts retired |
|---|---|---|---|---|
| 1 | 1 (+2) | TEXT-CURSOR (fast-tracked; wide adopters), then PERF-NUM-PARSE-CURSOR from this prototype | section 9.1: -15 to -420 on 13 rows (atoi with a 4 KiB tail -420, strtoul -370, strtoll -324); plain decimal strtol +67 until the adopter closes it | `STRTOL_HEAD` head path, `parse_i64_short`, `strtol_short`, the slice front end, `short_path_agrees`; then `STRTOD_HEAD`'s window |
| 2 | 1 | PERF-WIDE-CURSOR, PERF-SPAN-CURSOR, PRINTF-LITERAL-SPAN | inventory 1-4, 10-13 (for example wcstol 268 to 20,278 over 0 to 4000 units; strspn 127 to 439) | per-family heads that were never added; scanf's `Chunks` window folds into `Source::window` |
| 3 | 6 | HEAP-LARGE-MODE | inventory 14: 4 locked operations per pair, +55 instructions | the per-site `alone()` checks as their files are met |
| 4 | 3 | STRPTIME-SETUP-ONCE | inventory 9: 4870 against 465 | strptime's per-call tables; later the locale memos |
| 5 | 4 | EBC-CONST-LITERALS | section 9.1: sysconf -42, getloadavg 0; part L 40-60 per static setlocale process | 21 run-time literal scans and their error arms |
| 6 | 5 | EBC-PHASE-ATTRIBUTE | maintenance (no instruction gain expected) | `startup-state.list`; hand key repairs |

Implementation briefs for pillars 2-6 are in `handoff/efficient-by-construction/` (EBC-ONE-ENGINE-LINT,
EBC-DERIVE-ONCE, EBC-CONST-LITERALS, EBC-PHASE-ATTRIBUTE, EBC-MODE-TYPES). Pillar 1 is TEXT-CURSOR's. Each takes its
enforcement as an acceptance criterion ("show that the wrong way fails to compile or fails precheck"). The adopter
briefs fit inside them.

## 11. The rule for agents (text for `rules/developer-flow.md`, through the coordinator)

In the handoff (`handoff/EFFICIENT-BY-CONSTRUCTION.md`), as the coordinator applies it to liella-ops.

## 12. Decisions for the owner

1. **One waste lint with one reasoned, ratcheted allow-list** (extending PRECHECK-WASTE-CHECKS), shared by the
   pillars that need a lint. Recommend yes.
2. **TEXT-CURSOR's interface: the review points of section 3.** They are: one cursor trait, shared with scanf;
   bulk hooks in the source; `taken()`; and the reason for a whole read written at the call site (for example
   `strz::whole(p, Whole::Copy)`) as well as in the allow-list. Recommend the coordinator passes them to TEXT-CURSOR as
   a note.
3. **The thread mode moves from `boundary` into `rt`** (a crate-boundary change, so `rt::heap` can see it). Recommend
   yes, with HEAP-LARGE-MODE as the first adopter.
4. **Pillar 5 after 1, 6 and 3.** No instruction gain; it removes a hand-kept list. Recommend yes, in that order.
5. **The fixed-head question.** If no source design beats the 20-byte head on plain decimal `strtol` (section 9),
   keep the head as a documented local fix (`LOCAL(strtol-decimal-head)`, one row), or accept the difference. The rule
   says the former; the numbers decide.

## 13. Limits of this report

- Pillars 3, 5 and 6 have no prototype measured in this run. Pillar 3 cites LOADER-OBJECT-RECORD's own counts.
- Counts are instructions: one CPU model and one profile per table. Locked operations and timing are not visible to
  them, and the timing sweep judges the rows.
- The census counts with regular expressions. Its counts differ slightly from the inventory's, and both are given.
- The prototypes are patches. Their enforcement (lints, visibility) is specified in the briefs, not built.
