# LAYOUT-JITTER: why start-up fault counts still move with unrelated code, and how to make them stable

Planning document (LAYOUT-JITTER-PLAN). It covers owner ruling #4347 (amended 11-13) and the two stories it holds:
HEAP-PARK-RELEASE-3 and the LOCALE-LAZY-CTYPE-2 catalog follow-up. Measured on the Skylake-SP build host,
fast products, next 73f10066a. The owner decides; this document recommends.

## Summary

* **Trace-at-build fixed what it was designed for.** Code that a traced mode runs is grouped from this build's
  own trace, including functions the compiler newly outlines. The jitter that is left comes from **text that
  the measured programs run but no trace groups.** That text lies in the cold tail in archive-member order, so any
  size change anywhere moves it. For the dynamic `true` row, this is 3 of its 6 libc.so.6 text windows:
  the exit path `__cxa_finalize`, `exit_handlers::finalize` and `fork::forget_dso`.
* **The `.niji_ro_lead` slack does not cause it.** On current next the heap change takes the lead from 0x2000
  to 0 and no count moves.
* **The `getenv` signature change is real codegen, not a tracer defect.** gdb, run independently of the
  tracer, shows the change makes rustc stop inlining `process::getenv` into `runtime::start`. Developer flow §9's
  sentence "a changed signature in a mode your change does not touch is a tracer defect" is wrong in this
  case. Section 2.4 proposes new wording.
* **HEAP-PARK-RELEASE-3 no longer moves any start-up count on current next.** Dynamic `true` is 46 with and
  without the change, static `true` is 10, and hot_text_products passes. It can be unheld now (section 4).
* **Recommended fix: trace what is measured** (design B: the measured programs' real exit and shell-like start
  paths). Second, **judge layout separately from own code** in the start-up rows (design D). Then a **guard band**
  for the bins (design A). Pinning the inliner (design C) comes last.

## 1. Measurements (current next)

Method: section 5. Two variants were built on the same role and host, back to back:
- A: next 73f10066a.
- B: next plus HEAP-PARK-RELEASE-3's code change (`crates/rt/src/heap.rs`, 08de4d432..6cc2363dc), which
  applies cleanly to next.

Jobs: `ljp-measure`, `ljp-measure2` (Skylake-SP build host).

| | A (next) | B (next + heap) |
|---|---|---|
| hot_text_products: DYN_TRUE_BOUND (exact 46) / TRUE_BOUND (exact 10), fast | 46 / 10, pass | 46 / 10, pass (whole test rc 0) |
| libc.so.6 `.text`+`.plt` end | 0x3edc20 | 0x3efde0 (+8,640 B) |
| `.niji_ro_lead` | 0x3ee000, 0x2000 | 0x3f0000, 0 |
| `.startup_ro` | 0x3f0000 | 0x3f0000 |
| text-symbol bytes in libc.so.6 | 3,999,656 | 4,007,243 (+7,587, of which ~2.2 kB is heap code) |
| static bin plan: bins, sections; planned windows of `float` | 9, 568; 1 | 9, 566; **2** |
| libc.so.6 bin plan: bins, sections; planned windows of `dyn-true` | 9, 607; 2 | 9, 606; 2 |
| dynamic probe, perf fault map, true / locale / tool (3 runs each, every run identical) | 56 / 59 / 63 | 56 / 59 / 63 |
| dynamic `true`: libc.so.6 text windows | 0x20000 0x30000 0x40000 **0x270000 0x2a0000 0x3b0000** | 0x20000 0x30000 0x40000 **0x1f0000 0x260000 0x320000** |
| static `true` calls the out-of-line `process::getenv` (gdb) | 0 | 1, from `runtime::start` |

The perf map counts every fault after the probe's `exec` (the kernel's exec-time faults included). The
test harness counts 46. The two methods differ by a constant, so the map is used for differences and
attribution, and hot_text_products for the bound.

**Size churn from a 2.2 kB change.** The largest per-function deltas in libc.so.6 are in code the change
does not touch: `Cursor::next` instances +1,445 / +1,105 (new), `stdio::fopen` -1,209 (part of it now outlined as
`stdio::with<fopen closure>`, +931), `printf::render_simple` +908 / +848, `Host::map_names` -1,113 (inlined away),
`getttyent` -883 (inlined away), `_dl_find_object` +865. In the fast profile (codegen units > 1), rustc
repartitions the crate when any function changes, so inlining choices and member order shift together.

**The faulting functions** (exact fault addresses resolved against `nm -n`). Dynamic `true` touches six libc.so.6
text windows:
- three are bins of the group: `set_sysinfo_ehdr`, `__niji_libc_early_init`, `sync::mark_group_first`;
- three are cold-tail text: `__cxa_finalize`, `exit_handlers::finalize<..>` and `fork::forget_dso`.

These three run at exit: the dynamic probe links the compiler's `crtbeginS.o`, whose destructor calls
`__cxa_finalize`. In A they sit at 0x2a8c40, 0x272e80 and 0x3bb600; in B at 0x26c500, 0x1f1500 and 0x324d00.
Each takes a window of its own, wherever the cold tail's member order puts it. The count of 46 holds in both
builds only because no two of them share a window and none straddles a boundary. That is luck, re-rolled by
every build.

HEAP-PARK-RELEASE-3's own measurement (base 08de4d432: 47 against 48) is the same re-roll on an older base:
there, the head's placement cost one more window. On current next the same change costs nothing.

## 2. Why jitter survives trace-at-build

### 2.1 The `.niji_ro_lead` slack: not a cause

The lead (D-X.288) pads from the text's last page to `.startup_ro`'s 64 KiB alignment and is never touched. Text
growth shrinks the lead, and `.startup_ro` does not move until the text end crosses its 64 KiB boundary. When it
does cross, `.startup_ro` and everything after it move by exactly 64 KiB, so the fault-around phase is kept.
LAYOUT-DYN-PHASE (D-X.133) measured libc.so.6 and ld.so padded by k = 0..16 pages with a flat count. B uses up
0x2000 of lead with no change in count.

A byte of growth turns into a page only if it moves a page that a measured program touches. The lead page is not
such a page, but the `.plt` page at the text end is one: `.plt` follows the text, so each start's PLT page moves
with every text size change. Here it shares a window with other touched text in both builds.

### 2.2 The bin boundaries: re-planned from scratch on every build

A bin holds at most 64 KiB and starts on a window boundary. Growth inside a bin that still fits costs nothing.
But the planner (D-X.103, D-X.274) re-plans greedily from the new sizes on every build. A few hundred bytes moving
between groups (here, `getenv` joining bin 0) can send a group to another bin. On current next that took the
static plan's `float` windows from 1 to 2. The measured `float` count stays under its bound of 3, but the plan,
which is what decides the count, moved for a mode the change does not touch. Nothing keeps the previous plan:
there is no hysteresis.

### 2.3 Untraced and partly traced text: the cause that remains

- **Dynamic `true`:** the measured program's exit path, `__cxa_finalize` → `exit_handlers::finalize` →
  `fork::forget_dso`, is not grouped. That makes 3 of its 6 text windows cold-tail luck (section 1). The
  libc.so.6 trace is evidently not of the program the row measures, or it stops before exit; LT-6's dynamic
  trace needs to be checked against the measured program.
- **ls, sed and bash starts** (LOCALE-LAZY-CTYPE-2): heap growth, stdio `fopen`/`fileno`, `statfs`,
  `getopt_long`, integer `snprintf` (`render_simple<ToBuffer>`, 8.6 kB), `gettimeofday`, `geteuid` and `ttyname`
  run outside every traced mode. They took 17-29 windows per start, and adding one traced probe re-rolled them
  by -3 to +2.
- **The expected cost of this class:** k untraced functions of total size S each cost one window, plus one more
  with probability of about S/64 KiB (a straddle), minus the windows they happen to share. The count's spread
  therefore grows with k and S. It reaches 0 only when the text is grouped.

### 2.4 The tracer's signatures: the `getenv` case is real

In B, a gdb breakpoint on every `*getenv*` function of the static probe (no tracer involved) hits
`process::getenv` once in `true`, called from `runtime::start`. A has no such call: there `runtime::start`
inlines it. The trace recorded exactly this. Repartitioning the codegen units made rustc outline `getenv`, and
the trace-at-build list placed the new section in bin 0, as designed. The `fork_locks`, `after_fork_child` and
`codec_named` rows changed the same way, through inlining in modes the change does not touch.

**Proposed wording for developer flow §9:** "a changed signature in a mode your change does not touch is either
compiler outlining or inlining (check it: break on the function in the static probe of base and head, and the
call appears or vanishes) or a tracer defect (the call is there in both builds, but the signature differs):
report the second."

## 3. Designs, ranked

Effect on stability is counted against the two cases above. Start-up cost is in faults per run.

| rank | design | what it stabilises | start-up cost | work |
|---|---|---|---|---|
| 1 | **B. Trace what is measured** | the untraced class (2.3): dynamic `true`'s 3 exit windows; ls/sed/bash start text | about -2 faults expected for dynamic `true` (3 cold windows → bins with room or 1 bin), estimate; hot group +10-20 kB | M |
| 2 | **D. Judge own pages apart from layout** | every residual class, as a verdict rather than as a count | 0 (CI time: one base product build per start-up red, or the train's cached next products) | M |
| 3 | **A. Guard band with hysteresis** | bin re-plans (2.2) and the PLT/lead edge | 0 faults; up to G bytes of padding per bin (G = 2-4 KiB: 18-36 kB of file, never touched) | M |
| 4 | **C. Pin start-up inlining** | outlining churn in start-up callers (2.4) | ±0; possibly a few instructions per start | S, but recurring |

**B. Trace what is measured (rank 1).** The trace set must be the programs the rows measure, run to their
exit:
- link the dynamic trace probe exactly as `dyn_startup_program` links it (crtbeginS/crtendS, so
  `__cxa_finalize` runs);
- trace through exit;
- add a shell-start probe (LOCALE-LAZY-CTYPE-2's `p_shell.c`, extended with fopen/fileno, statfs,
  getopt_long and heap growth) at tier `tool`, so its text joins the hot group ahead of `extra`.

Add a check that every row's measured program is in `$work/traced` (LT-1's coverage check, extended to the
dynamic probe and the probe set). Stability: the three exit functions join bins and stop moving with member
order. Estimate: dynamic `true` 6 → 4 text windows. Measured: none yet; the code story measures it. Risk: hot
group growth pushes another mode's bins. Bound it with the plan's windows/bound output, already printed per mode.

**D. Judge own pages apart from layout (rank 2).** For a start-up red:
1. Build the merge base's products on the same host. The train already holds next's products, so the
   build can be cached.
2. Fault-map both (section 5).
3. Classify every window the head faults in that the base does not:
   - **own** if it holds a function whose bytes or callees the diff changed (compare function bytes by name
     between base and head);
   - **layout** if every function in it also ran in the base build, unchanged.

Only own windows are red. Layout windows are reported, and recorded as a per-row allowance (section 4). This
removes a story's dependence on luck without loosening any bound for own code. Its cost is CI time, not
start-up cost.

**A. Guard band with hysteresis (rank 3).**
- Each bin keeps G bytes free at plan time. Today only the head bin keeps any (HEAD_ROOM, 0x400).
- `so` keeps the previous plan's bin assignment as long as every bin still fits within its band, and re-plans
  only when a band is used up. That re-plan is printed and becomes a reviewed event.
- The text end gets the same treatment: `.plt` is placed at a fixed position, so the PLT page no longer moves.

Keeping a plan carries names across builds, which LT's principle excludes; the key would be the trace's key,
and a missing key re-plans. Gain: stops the 2.2 re-plans (here `float` 1 → 2). It does nothing for 2.3.

**C. Pin start-up inlining (rank 4).** Mark the small helpers that start-up functions call (`getenv` in
`runtime::start`, the fork hooks) `#[inline(always)]` or `#[inline(never)]`, enforced by a static check on the
`true` mode's keys. This stops one source of section churn in start-up bins. But it does not touch untraced text,
it has to be maintained for every new helper, and trace-at-build already places outlined code correctly.
Lowest value.

## 4. The rule change for #4347

#4347's premise ("until trace-at-build is the default") is met, and jitter remains. That is not because trace-at-build failed:
the measured programs run text that the trace does not cover. Recommendation:

1. **Amend #4347 to:** "until design B lands, a story whose change touches no start-up code and moves a start-up
   exact row hands back the fault-map attribution of section 5 (base and head, same host). If every added window
   is *layout* (design D's rule), it lands with a recorded per-change allowance. The row's `=` value is re-based
   to the head's count in the merge, with a `LAYOUT-JITTER` history line naming the windows. The allowance is
   capped at +1 per row per change and is owed back by design B's story. Any *own* window stays red." This
   keeps the bounds, never accepts own-code cost and ends the holding.
2. **After design B lands:** the allowance ends and #4347's no-waiver rule returns, applied to *own* windows
   (design D's classifier in the test), because layout luck is then removed by construction.
3. **Held stories:**
   - **HEAP-PARK-RELEASE-3:** on current next it moves no start-up count (A = B: 46 / 10, hot_text_products
     green). It needs no allowance. Merge next, rerun its gate and land.
   - **LOCALE-LAZY-CTYPE-2 catalog follow-up:** its ls/sed/bash rows are ruling #12940's landing test, not a CI
     bound. Recommend landing the catalog change without the probe commit (bash +1 as an accepted, recorded
     layout cost). Design B's shell probe then delivers the probe with the windows grouped.

## 5. Measurement method for the code stories

- **Fault map, per window and per function** (extend `tools/hottext/faultmap.py`, today static-only, rather than
  adding a tool):
  1. `setarch -R perf record -e page-faults -c 1 -d -- env LD_LIBRARY_PATH=<stage> <probe> <mode>` (an
     `LD_LIBRARY_PATH` given to perf itself loads the products into perf);
  2. `perf script -F event,addr --show-mmap-events --show-task-events`;
  3. keep only events after the probe's `PERF_RECORD_COMM exec`;
  4. map each address through the mmap events to object, file offset, section and function (`nm -n`).
  3 runs per mode; every run must be identical.
- **Pair base and head** on one role and host, built back to back. Report:
  - the hot_text_products counts (the bound's harness);
  - the map's text windows per object;
  - the windows outside the group, with their functions.
  For ls/sed/bash, use the LOCALE-LAZY-CTYPE-2 rows (`--version`, C and en).
- **Design B is done when:**
  - dynamic `true` shows no libc text window outside the bins;
  - the three exit functions are in `layout-bins.tsv` with a `dyn-true` signature;
  - a cold-text pad sweep (0x10000 + d, d = 0, 4 KiB, 32 KiB, in a crate the loader does not link) leaves every
    start-up row unchanged.
  The pad needs a sanctioned injection point: this run's `global_asm!` pad in niji-boundary is refused by the
  crate's `unsafe_code` lint, so the sweep was not measured here.
- **Design D is done when:** the classifier, fed this document's A/B maps, reports 0 own and 0 layout windows for
  dynamic `true`. Fed HEAP-PARK-RELEASE-3's old base and head, it reports 0 own and 1 layout.
- Code briefs: `handoff/LAYOUT-JITTER-PLAN/LAYOUT-TRACE-MEASURED.md` (design B) and
  `handoff/LAYOUT-JITTER-PLAN/LAYOUT-JITTER-JUDGE.md` (design D).
