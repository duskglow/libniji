# HEAP-CLASSES-1K-4K: eight size classes per doubling from 1 to 4 KiB (design C), measured, not adopted

Branch `task/heap-classes-1k-4k`, stacked on HEAP-RELEASE-EMPTY (base c5f9de361). Measurement only: no code change
lands. The variant is local commit fef5e8772 on scratch branch `scratch/heap-classes-1k-4k-variant` (not pushed):
`CLASSES` 1152..4096 in eighths (64 classes), `NCLASSES` 64, `CACHE_WORDS` 560, `class_for`'s index formula
eight steps per doubling up to e = 11.

Decision rule (from the brief): adopt only if no kit row gets more faults and the fill rows improve. Verdict: NOT
ADOPTED. Fill rows improve; 53 of 58 kit rows get more faults. Record: `records/saturation/SR-89.toml`.

## Evidence (keke, Zen 1, same host and inputs for both sides)

- Kits: `validation/wl_kits.sh` jobs `heap-classes-1k-4k-kits-base` (c5f9de361) and `heap-classes-1k-4k-kits-variant`
  (fef5e8772), both rc 0; tables in `~/wl/kits/<sha>-release/`. Faults: +2 per process started (the thread cache
  grows 3968 to 4480 bytes; the first two caches, packed from a page-aligned chunk, now span 3 pages). printf-loop
  +40030/+40109 (20000 starts), ls -lR/ls -l +30/+31 (10 starts: +1 per start beyond the constant), du +21/+22.
  instructions:u 0.995 to 1.0004 of base. task-clock advisory (unbooked host), mixed both ways.
- Probe: `heap-classes-1k-4k-probe` (hp.c from HEAP-DESIGN-ANALYSIS; `~/work/HEAP-CLASSES-1K-4K/probe.sh`), faults,
  RSS, instructions:u, cycles:u, cycles:k for stock / base / variant. Fill 2100: 1037 / 1268 / 1148; fill 1100:
  1050 / 1211 / 1091; sizes whose class does not change: +2; spread +3/+4; churn 16..4016: +194 faults with
  14% fewer instructions:u. cycles:u/k are from an unbooked host: advisory, mixed.

## Open / not to redo

- Do not rerun this variant as is: the rule fails on the per-process constant alone.
- Untried follow-up (only if the owner wants design C again): lay out the cache so the new class lines sit in a
  page touched only when those classes are used (removes the +2 per process). Even then `ls` (+1 per start) and
  the mixed churn (+194) show a per-class cost, so the rule likely still fails; measure before building it.

Next step: none for this story (close).
