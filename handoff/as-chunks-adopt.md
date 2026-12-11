# AS-CHUNKS-ADOPT-2 handoff

Branch task/as-chunks-adopt-2 (from origin/next de737ac7d). Role keke:~/w/n2. Work dir keke:~/work/AS-CHUNKS-ADOPT-2
(counts.sh, compare.py, clippy.sh, base1/ base/ head/ counters, hottext-*.count, layout-bins-*.tsv).

## Done
- Premise checked on next de737ac7d: `chunks_exact_to_as_chunks = "allow"` in Cargo.toml [workspace.lints.clippy]
  and crates/boundary/Cargo.toml, clippy msrv 1.95.0. With both removed, clippy lists 117 findings in 57 files (the 108
  of the premise plus sites added on next since).
- Both allows removed. 112 call sites rewritten to `as_chunks::<N>().0.iter()` / `as_chunks_mut::<N>().0.iter_mut()`;
  where the remainder is used the pair is destructured (`let (chunks, rest) = s.as_chunks::<N>()`). The
  `try_into`/`try_from` round trips from a chunk back to an array are gone (`*c`); refutable slice patterns
  became irrefutable; closures and helpers taking `&[T]` get `&[T; N]` (tls.rs, s27_dynlink.rs, sync.rs
  `named_entries`) or a closure wrapper (boot.rs `writable_load`/`rela_entry`, tzif.rs `type_record`).
- Kept `chunks_exact` with a local `#[allow(clippy::chunks_exact_to_as_chunks)]` and its reason: the five rt
  start.rs program-header walks (`program_words`, `relro_at`, `bias`, `relro_pieces`, `read_only`) and
  kernel auxv.rs `Auxv::iter` (already there). Both were measured costlier by CLIPPY-MSRV-195-2 and were not re-tried.
  The rt start.rs test at line ~476 is converted (test code).
- No new tests, no behaviour change intended; no plants (the brief names gate and counts only).

## Counts (keke, AMD EPYC 7551; next de737ac7d vs head; 5 counted runs; separate RAM trees)
- startup_instr_c 2108 = 2108; printf 60292 -> 60154; setloc 55623 -> 55488; wctype 56102 -> 55968 (two head runs
  and two base runs, the same values within 3).
- hot_text_products (NIJI_FULL_PROFILE): dynamic empty main 12605 -> 12576 of bound 12803; every other COUNT line
  equal; 44 passed on both sides.
- 180 cbench_hot/memref rows, base2 vs head2: 164 within 0.5, 7 lower, 9 higher by 0.6..3.3 instr: the
  getenv/setenv/putenv/unsetenv *_2000 rows and wcsstr_miss_4k. None of their code changed (environ.rs,
  boundary process.rs, strz.rs untouched), glibc's column moved the same way (+1.3..+18), and base against itself
  (base1 vs base2) moves 17 rows by the same size. The 64k rows that were higher in run 1 were lower in run 2.
- startup_kinstr_c (user+kernel) swings thousands between runs on both sides (noise, as CLIPPY-MSRV-195-2 found).
- layout-bins: bin 0 unchanged; bins 1-8 move by a few sections (tzif, intl, nscache sizes).
- Run 1 on head failed on COUNT-SPREAD for cbench_memref/memcmp_64_mix (42.4 to 44.6 across runs), with the gate
  running beside it on the host. memcmp code is untouched; the rerun (head2) passed.

## Open
- None for this story. The rt start.rs and Auxv::iter allows stay until someone finds an `as_chunks` form that
  costs nothing there.

## Do not redo
- The site list and conversion; the env-row investigation above.

## Exact next step
- Land through the train.
