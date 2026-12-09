# LD-START-TABLE-WALKS: stop walking libc.so.6's whole tables at each dynamic start

Branch `task/ld-start-table-walks` from origin/next f67e895ae; role keke `~/w/r1` (Zen 1 host, AMD EPYC 7551).
Brief: ~/state/briefs/LD-START-TABLE-WALKS.md. Code is FINAL at 5bdf53427 (A, B, C committed and pushed).

## What is done (do not redo)
- A (1162e6f63) `GnuHash::symbol_count` from the last non-empty bucket + branch-free range check, else the scan.
- B (a7e20ed09) `Versions::each_name` (elf.rs): version names as fixed LE records when `Object::vers` is Some,
  with every iterator check; any anomaly -> the old iterator walk in `fill_wants` (reloc.rs).
- C (a7e20ed09, 5bdf53427) `Verdefs::hashes` / `has_hashed_in`: the provider's (vd_hash, offset) list once per
  requirement entry (<= DEF_HASHES 64, stops where has_hashed stops); `check_versions_live` uses it.
- Tests: elf_tables `gnu_symbol_count_in_any_bucket_order`; reloc
  `reloc_quick_versions_needed_and_defined_map_each_index_to_its_name`; `reloc_version_check_hashes_never_change_the_answer`
  extended (provider with 70 definitions). All passed with clippy -p niji-ld clean (job `ld-start-table-walks-dev-abc`,
  on the tree before the 5bdf53427 one-line type fix; counts-head2 reran clippy -p niji-ld on 5bdf53427: clean).
- Plants file `handoff/LD-START-TABLE-WALKS-plants.txt` (12 plants, 2 marked equivalent with reasons).
- Decision record `records/pending/LD-START-TABLE-WALKS-1.toml` (D-NEW, series D-27).

## Measurements (keke kit `~/work/ld-start-table-walks/`, stc median of 31, ASLR off, every run identical +-2)
| row | base f67e895ae | head 5bdf53427 | delta | glibc 2.39 | gap before -> after |
|---|---|---|---|---|---|
| printf '%s %d %x\n' a 1 1 | 250,526 / 87 faults | 224,475 / 87 | -26,051 | 150,551 / 59 | +99,975 -> +73,924 |
| ls --version | 645,015 / 135 | 599,902 / 134 | -45,113 | 345,235 / 78 | +299,779 -> +254,667 |
| empty main (n0) | 170,165 / 65 | 147,992 / 65 | -22,173 | 96,355 / 50 | +73,810 -> +51,637 |
| printf LANG=C.UTF-8 | 250,526 / 87 | 224,475 / 87 | -26,051 | 327,173 / 78 | -76,647 -> -102,698 |
Logs: keke ~/logs/ld-start-table-walks-counts-base2.log, -counts-head2.log (rc 1 only from its profile step: a
relative output path; the profile was rerun as job ld-start-table-walks-prof-head).
Per-phase (perf -F 6000, 10,000 printf starts, instructions/start by ld.so function), base -> head:
symbol_count 11,159 -> 4,747; fill_wants 6,405 + Verdefs::next 6,333 + Vernauxes::next 3,774 + Verneeds::next 1,482
-> fill_wants 4,612 + Vernauxes::next 2,165 + Verneeds::next 1,245 (Verdefs::next gone from the top 40);
has_hashed 6,606 -> has_hashed_in 4,927; check_versions 2,240 -> 3,376 (hashes() inlined into it); versym_versions
5,350 -> 1,712 (sampling attribution; not changed); ld.so total 221,074 -> 186,078. Untouched and the bigger item:
quick_target 71.8k, hashed_string 17.9k, pass1 17.8k (LD-SYMBOL-INDEX-MEMO's).
Left for later (not this story): has_hashed_in's 4.9k is mostly first_name_is's `Dynamic::string` byte scan;
an in-place compare (as the strtab compare helper near hashed_string does) would cut it.

## Running at refresh (keke): `ld-start-table-walks-startup1` (fast so + hot_text_products init_dynamic_empty_main,
then NIJI_FULL_PROFILE so + same; prints "dynamic empty main (fast|release, model): N ... ratio R/10000 (bound B)")
and `ld-start-table-walks-plants2` (dir /dev/shm/claude/ld-start-table-walks/plants-2). SUPERSEDED: so-a (killed in
the queue), counts-head (compile error, fixed in 5bdf53427), plants (started on the broken tree; ended at once).

## Exact next steps
1. `~/bin/jobwait ld-start-table-walks-startup1` (expect the test to FAIL with "more than 10% under ... tighten":
   fast ~148.6k/96.0k = ~15,480 < 18,070-1,807). Read the two "dynamic empty main" lines.
2. Lower every DYN_START_RATIO row in crates/core/tests/data/hot_text_bounds.tsv (`*`, Zen 1, Haswell-EP, Skylake-SP;
   value is fast/release, ten-thousandths): new = old - floor(gain * 10000 / that host's reference), gain = the
   test's own old level minus new level per profile (old levels in the block comment: Zen 1 170,771 fast; take the
   release old level as release bound*ref/10000 - (old headroom) only if no measurement: better, the gain is
   CPU-independent in count, so use (old Zen 1 row - new Zen 1 measured ratio) - keep the same headroom over the
   new level as the old row had over its level). Simplest honest rule: new Zen 1 row = measured ratio + the old
   row's margin over its old level (fast: 18,070 - 17,787 = 283); other rows lowered by the same count gain over
   their own reference (Skylake 101,873, Haswell 98,341). Add a history comment `# LD-START-TABLE-WALKS (...)`
   in the DYN_START_RATIO/* block with the measured levels. Commit, push, sync.
3. Final jobs on the synced head: gate `cargo xtask affected --run` (developer-flow 4) and §9 start-up checks
   (`cargo xtask test`; `NIJI_FULL_PROFILE=1 cargo xtask so && NIJI_FULL_PROFILE=1 cargo test -p niji --test
   hot_text_products`), plus `cargo xtask precheck`. Diff `target/product/fast/layout-bins.tsv` against the base
   (§9; ld.so has no traced layout yet: loader fault deltas are not this story's). Wait for plants2; fix any LIVE.
4. Report handoff/reports/LD-START-TABLE-WALKS.json (impact: perf printf -26,051 instr/start, ls --version -45,113,
   n0 -22,173, all measured), `ops handback-check`, hand-back with JOBS: dev-abc is superseded by the final gate.
