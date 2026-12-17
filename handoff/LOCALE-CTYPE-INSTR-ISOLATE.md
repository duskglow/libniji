# LOCALE-CTYPE-INSTR-ISOLATE handoff (owe #793)

Branch `task/locale-ctype-instr-isolate`, from origin/next `457151f63`. No code change: decision row D-7.28 only.
Role shiki sh3. Scratch `shiki:~/work/LOCALE-CTYPE-INSTR-ISOLATE/`: `stepper.c` (ptrace single-step, exact per-address
user instruction counts, ASLR off), `attr.py`/`dd.py` (per-function diffs, en minus C), `trace.sh`, `counts.sh`,
products `base-so` (2d5c75336, LOCALE-LAZY-CTYPE-3's merge base), `lazy3-so` (884847086, its merge), `next-so` (457151f63).

## Result: named; nothing to remove

LOCALE-LAZY-CTYPE-3 alone (base -> lazy3), single-step counts of the ls en_US start:
`Host::load` 2223 -> `open_image` 2211 (13 calls, -12: the pread is gone), `niji_sys_syscall` -10, vDSO -11,
`catalog_of` +48 (code generation, about +4 per lookup), trust path `open_judged` -143 / `locale::Glue` +78
(inlining moved), loader `link` +18 en / -213 C (symbol lookup, layout). Total en +22, C -178.
Base's own en run differs by 33 between two passes (the vDSO time path), so its earlier perf medians had spread too.

perf stat instructions:u, setarch -R, 7 runs (0.00% spread), job `locale-ctype-instr-isolate-counts`:

| | ls C | ls en | sed C | sed en | bash C | bash en |
|---|---|---|---|---|---|---|
| base 2d5c75336 | 532883 | 621629 | 698733 | 771541 | 601443 | 684895 |
| lazy3 884847086 | 532740 | 621659 | 698839 | 771591 | 601497 | 684907 |
| next 457151f63 | 531866 | 618790 | 698365 | 768147 | 601508 | 683119 |

The C rows (no catalog code) move as much as the en rows. The suspect `load_text` is cheaper, not dearer. Current
next is below both on every en row.

## Open (informational)

* lazy3 -> next, single-step counts show en-only +2000 in `open_image` and +1176 in `catalog_of` (CATALOG-MAP-FALLBACK-2 /
  TIME-GETTIMEOFDAY-COST code), yet perf's instructions:u totals for next are 1.8k-3.4k lower on en rows. The stepper
  counts each rep-string iteration and the two builds differ in inlining; not resolved. Next step if anyone cares:
  `perf stat` a C probe that calls `dcgettext` for a missing domain 1000 times on lazy3-so and next-so.
* Tooling: no valgrind on shiki; `stepper.c` is a cheap exact substitute (about 20 s per start).

## Not to redo

The attribution above; the fault maps of LOCALE-LAZY-CTYPE-3.

## Exact next step (refresh)

handback-check red: D-7.28 was inserted into the generated view plan/07-decisions/s07-locales-and-message-translation.md. Restore it (`git checkout $(git merge-base HEAD origin/next) -- plan/07-decisions/s07-locales-and-message-translation.md`), then `cargo xtask records new decision D-7.28` (id already issued) with the row text from commit 62f2bcfa1, regenerate the view, commit, push, sync, rerun `ops handback-check LOCALE-CTYPE-INSTR-ISOLATE --head <sha> --jobs "shiki:locale-ctype-instr-isolate-counts"` until 0.
