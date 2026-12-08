# HEADER-CHECK-PROBE-CACHE handoff

Branch task/header-check-probe-cache. Role keke:~/w/n1. Decision D-X.202 (records/decisions/D-X/D-X.202.toml).
Code gated at 02a8dd659 (the later commit adds only this note, the report and the plants results).

## What changed
- spec/tools/unit_cache.py: `object_run(cmd, post)` caches a `-c -o OBJ` compile together with its listing (`nm -S OBJ`).
  The key is D-X.192's key plus `-c`/`-o <output>`, the assembler gcc runs and the listing program. Each of those two
  programs is keyed by its content and by every library `ldd` lists for it. A hit writes no object. A listing that fails
  or writes to stderr is never stored. The cache is off wherever D-X.192's is off (NIJI_TRAIN=1 included).
  `--self-test` has new object steps: a header change that changes the object's size must miss, one that fails the unit
  must miss, putting the header back must hit, and another `as` or `nm` on PATH must miss.
- spec/tools/header_checks/form.py: the type and enumeration probes go through `object_run`. New `problems_title =
  "form macro probe"` and NIJI_FORM_HEADERS=h1,.. (the inventory of those headers only), so a test can run the probe on
  one header through header_check.py. form.py run alone never caches.
- spec/tools/attr_probe.py: the independent compile sets now run at once in threads and are merged in serial order. In
  `results` those are the 4 units; in `check`, the reference and libniji; in `table`, the corpus, nn_sets and wur_off.
  At most `cpu_budget()` gcc/nm processes run at once (the job's CPUs, no extra slot). Header errors are now kept per
  unit (they were a global list).
- s12 `header_check_cache_follows_its_inputs` is extended with the form probe on <sys/vlimit.h> through header_check.py:
  - uncached, cold and warm runs print the same output;
  - a warm run starts no compiler and has no refused run beyond the run without the probe (NIJI_FORM_PROBE=0: one clang
    probe on hosts with clang);
  - a planted `INFINITY 2147483647L` misses, FAILs `form INFINITY <sys/vlimit.h>`, and prints what an uncached run prints;
  - after the header is put back, the run passes from the store.
  The test went from 70 s (6 CPUs) to 137 s (4 CPUs, measured one commit earlier): 8 more short header_check runs.

## Before / after (keke, 4-CPU gate slot, before-tree = base 40a524793 and after-tree = this code, frozen copies; the two
## jobs ran at the same time in separate slots; median of 3; logs ~/logs/header-check-probe-cache-{before,after,attr}.log)
| row (wall s) | before | after |
|---|---|---|
| header_check uncached (1 run) | 666.8 | 663.8 |
| header_check cold store | 767.5 (743.5/814.6/767.5) | 758.3 (756.8/787.0/758.3) |
| header_check warm store | 394.6 (394.6/418.8/387.6) | 316.9 (316.9/306.6/320.7) |
| header_check after one header changed (string.h, comment appended) | 399.8 (399.8/398.8/411.1) | 367.5 (382.2/329.6/367.5) |
| warm runs the cache cannot serve | 18,645 | 11,453 |
| attr_probe check (s19 diagnostic_attributes_match_the_reference) | 161.3 (159.6/161.3/180.0) | 101.0 (101.0/105.2/96.9) |
| attr_probe table --columns nonnull (s19 nonnull test) | 139.8 (138.9/158.7/139.8) | 134.1 (133.4/135.8/134.1) |
Byte identity: stdout and `--list` of every cold, warm and one-header run (9 per tree) match that tree's uncached run.
The nonnull table copy is unchanged in all 6 runs.

## Premise check
The premise said ~16k form -c/nm/readelf runs. Measured: form makes 7,192 of them (3,596 compile+nm pairs, now cached).
The other 11,453 refused runs per warm header_check come from other code: nm 4,155 (2,835 s CPU), readelf 3,783
(1,432 s), `-E` 1,432 (1,907 s), `-c` 864 (1,276 s), clang-19/clang++-19 1,216 (646 s); after-warm stats, NIJI_HEADER_CHECK_CACHE_STATS=1.
The next object-cache users are the nm/`-c` pairs; readelf and `-E` would need their own listing keys (`object_run`'s
`post` already takes any listing program). The nonnull table gains little because its
two sets are unequal and its serial `declared`/`pointer_typedefs` part is untouched.

## Jobs on the final code (keke)
header-check-probe-cache-gate4 rc 0 (1935 s); header-check-probe-cache-plants4 6/6 CAUGHT (handoff/HEADER-CHECK-PROBE-CACHE-plants.txt).
Superseded: plants (a plant survived; the test now counts refused runs), gate/gate2/gate3/plants2/plants3 (stopped:
stale heads, or started before a BUSY sync).

## Open / next
- The cold store is unchanged within noise (storing costs about what the object runs save).
- next: the remaining 11,453 refused runs per header_check (other modules' nm/-c pairs, readelf, -E; find their callers
  with NIJI_HEADER_CHECK_CACHE_STATS=1), and s19's serial `declared()` part.
