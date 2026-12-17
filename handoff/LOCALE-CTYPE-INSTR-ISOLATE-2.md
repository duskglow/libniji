# LOCALE-CTYPE-INSTR-ISOLATE-2 handoff (owe #793, review CR-LOCALE-CTYPE-INSTR-ISOLATE-R1)

Branch `task/locale-ctype-instr-isolate-2` (record commit 0120dc1dd; gate locale-ctype-instr-isolate-2-gate green on it), on `task/locale-ctype-instr-isolate` (2c2f1c46e). No code change:
D-7.28 (`records/decisions/D-7/D-7.28.toml`) rewritten so its numbers add up. Role shiki sh3. Scratch
`shiki:~/work/LOCALE-CTYPE-INSTR-ISOLATE-2/` (`reps.py`, `full.py`, `same.sh`, `base2.sh`, their outputs), using the
previous run's `stepper` and products in `shiki:~/work/LOCALE-CTYPE-INSTR-ISOLATE/`.

## Blocking finding 1: fixed

Fresh single-step, two passes each, ls --version en_US.UTF-8, base (2d5c75336) vs lazy3 (884847086):
pass 2 vs 2 = +33; pass 1 vs 1 = 0 (vDSO -33; passes of one build differ by 22 base, 11 lazy3, vDSO only).
Full per-function list (`full.py`, every row, the rest summed): Host::load -2223, open_image +2211, open_judged -143,
Glue::map +78, catalog_of +48, ld search_in +21, ld expand +21, ld link +18, niji_sys_syscall -10, ld io::c_string +9,
rest +3 = +33. The old list missed the three loader rows because `dd.py` shows only rows whose en delta differs
from C. search_in/expand/c_string (+51) come from the measurement itself: `--library-path .../lazy3-so` is one byte
longer than `.../base-so`. The record now gives the total, every component with its sign, says "code generation and
layout", and its headline covers both halves of LOCALE-LAZY-CTYPE-3.

## #13471: resolved, perf is right

On the same product files (`same.sh`): stepper minus perf is constant (lazy3 en 1959, next en 1972, C 2002/2011);
the rep-string steps are 3288 in every run (all `niji_machine_fill_erms`), so rep counting does not explain it.
Fresh next ls en is 620762 single-step (old `t-next-a` trace: 625182, not reproducible); lazy3 -> next en -2856
(perf -2869), open_image 0, catalog_of -180 (next 1176 vs base 1308). No per-call regression; nothing to flag.
Why the old next traces differed is unknown (the next-so libc mtime predates them; possibly replaced by a later copy).

## Not to redo

The attribution and the lazy3 -> next check above. stepper caveats: it counts rep iterations, and the vDSO rows
move by up to 33 between passes; compare pass pairs, and keep product directory names the same length.

## Exact next step

None: hand back. A gettext per-call bench row (review note 1) was not run; on current next catalog_of is below base.
