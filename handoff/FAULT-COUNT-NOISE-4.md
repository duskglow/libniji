# FAULT-COUNT-NOISE-4: the fault probes' report keeps the traced start-up set (train 1294 release red)

Branch task/fault-count-noise-4 (FAULT-COUNT-NOISE-3's head 911089dac plus this fix). Role keke:~/w/r2.
Head: code 3503f23eb (later commits touch handoff/ only). Earlier records: handoff/FAULT-COUNT-NOISE.md (cause, train
1283), -2.md (fault_count::series, pinning), -3.md (one major-fault rule).

## Cause of the red (train 1294, release step, WINDOW-BIN-BYTES)

* Step 0: clippy and static green on the inherited head 911089dac (keke).
* Reproduced on keke: `NIJI_FULL_PROFILE=1 cargo xtask so` on 911089dac gives the train's five lines (float 2/1,
  locale 3/2, tool 3/2, true 2/1, fork 1/2).
* Traced sets compared: the release `hot-text.signatures` of 911089dac against a green train's (a later train
  without this branch) differ in exactly one key: `render_simple<false,false,ToStream>` was run by locale, strings,
  tool and now also by float, localtime, localtime_mktime, mktime, rebind and true.
* Why: libniji's printf writes a format of one conversion on its own short path (`format_planned` -> `render_lone`)
  and any other simple format through `render_simple` (7.8 KB). The report line `"faults %ld major %ld\n"` has two
  conversions where the old `"minflt %ld\n"` had one. Every mode traces its report, so the planner's true group
  outgrew the head bin and moved the heap into bin 1, so the window counts moved.
* Not the cause: the extra `getrusage(RUSAGE_CHILDREN)` (same functions), the inline `NIJI_MAPS` scan (no call),
  `fault_count_maps` (warm-up runs only, never traced), the stream plan cache (made on the 8th formatted call of a
  stream; the probe makes 2 on stderr).

## Fix

`fault_count_report` prints the same line in two calls of one integer conversion each (`"faults %ld"`,
`" major %ld\n"`), so it runs the path the old line ran. Comment there says why. Output bytes unchanged (harness
`fault_count::parse`, `results/test-bounds-audit/measure.py` read the same line). The extra stderr write is after
every count.
* Release, keke, `fault-count-noise-4-release2` on the final code (the train's release step: `NIJI_FULL_PROFILE=1 cargo xtask so` then
  nextest hot_text_products): rc 0; windows per mode float 1/1 fork 2/2 forkmt 2/2 forkmt-parent 2/2 locale 2/2
  localtime 2/2 localtime_mktime 2/2 mktime 0/0 rebind 0/0 strings 0/0 tool 2/2 true 1/1; 14 contracts ok;
  hot_text_products 46 passed, 19 skipped; product cache stored. Release signatures (first run, `-release`)
  byte-identical to the green train's. Gate `fault-count-noise-4-gate2` (direct tier, fast): affected ok, rc 0.
* No re-plan and no budget change: the set did not legitimately change (fork's "improved" was this re-plan).

## Second defect found on the way: the product cache key missed fault_count.h

The plants build printed `so: product cache: not stored: the build read 1 tree file(s) outside the product cache
key: crates/core/tests/oracle/fault_count.h`. The trace compiles page_faults.c, which includes the header, so the
header decides the traced sets; the read watcher refused to store, so every build of the FAULT-COUNT-NOISE branches
was a product cache miss (safe, slow). `xtask/src/so_cache.rs`: `FAULT_COUNT_H` is a KEY_FILES entry and
`the_key_takes_what_the_build_reads` names it.

## Readers of the probes (checked after the change)

fault tests (hot_text_products fast in the gate and release above; heap_meta_products in the gate), the layout trace
(regen.sh: phase-mode parse still finds `f1 - f0`, warm-up still ends at the first getrusage; signatures identical),
the layout contracts (release clean), measure.py (same line). heap_meta_faults.c and heap_first_faults.c are not
traced (probe_text.sh and regen.sh trace page_faults.c only).

## Plants

handoff/FAULT-COUNT-NOISE-4-plants.txt (3; `--timeout 1800` because the first builds the release products; it
needs `layout:traced`: plants build ungrouped otherwise, and the first run, without it, let it survive). The
major-count value plant was not repeated: its expression is unchanged and keke's plants copy is on tmpfs, where the
eviction test skips (FAULT-COUNT-NOISE-3 caught it on mei). Result `fault-count-noise-4-plants2` (keke, head 3503f23eb):
3 of 3 CAUGHT (report-two-conversions: WINDOW-BIN-BYTES BROKEN mode true; report-half: unexpected output;
key-no-header: the key test names fault_count.h).

## Open / not here

* The direct-tier gate cannot see this class of red: the fast profile's window counts are a non-blocking report
  (D-X.145), so a probe change that grows a mode's traced set is first seen in the train's release step. A
  profile-independent check (each mode's traced set against the base's signatures) would catch it per story.
  Recommendation in the report; not built here.
* Earlier open items stand (STARTUP-FAULT-ROWS-EXACT, HEAP-META-BOUNDS-EXACT).

## Next step

Land after the gate and plants named in the report are green.
