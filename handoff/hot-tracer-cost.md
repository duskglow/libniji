# HOT-TRACER-COST-2: where one trace_gdb.py run's 26 G instructions go, and the cut

Branch task/hot-tracer-cost-2, base origin/next f05720426. Code: one change, `step: so/trace-at-build` and
`step: so/trace-at-build-ldso` lines in `cargo xtask so` (xtask/src/so.rs; the brief's step 2). Measured on shiki
(Skylake-SP) in jobs `hot-tracer-cost-2-counts-2` (build side + profile), `hot-tracer-cost-2-int3-2` (prototype
check). Scripts in the story's scratch directory and in its job directory on shiki (run.sh, gdbwrap.sh,
mkprof.py: the instrumented copy of the tracer, mkint3.py: the prototype). Neither tracer copy is in the tree.

## Verdict in one paragraph

The cost is gdb creating the 8,042 one-shot breakpoints, and it grows faster than quadratically with their number.
In one `page_faults true` trace run as hot_text_products.rs runs it (`HOT_TEXT_CLASSES=host`: ONE run of the
program), `gdb.Breakpoint(...)` takes 15.2 of the gdb process's 17.0 CPU-s (89%). The 97 stops take 1.7 s
(`continue` 1.28 s, disabling the hit breakpoint 0.38 s). Python's own work is about 2% (perf: 94% of samples are in
gdb's binary). A prototype that writes the one-shot `int3` bytes itself after `starti` (no gdb breakpoint per
function; the per-call entries stay gdb breakpoints) gives **byte-identical names and addresses** on every mode it
covers and cuts **19-23× user instructions** (true: 25.91 G → 1.13 G; CPU 17.4 s → 0.53 s). It passes the rule
for the modes it covers. The modes with syscall redirection, fork-follow and the interpreter are not covered yet, so
the story is briefed with that proof as its gate: `handoff/hot-tracer-cost/HOT-TRACER-INT3.md`.

## Decision rule (the brief's, fixed before the counts)

A follow-up gets a story only if it cuts trace instructions ≥ 5× with the same traced function set: byte-identical
names and addrs output on the 4 modes of the test and every build mode. A candidate that changes what is traced needs
a RULING (GATE-HONEST-METRICS #8133).

## Step 1: the profile (page_faults true, as the test traces it; shiki)

| run | instructions:u | instructions:k | task-clock |
|---|---|---|---|
| plain: gdb runs the probe, no tracer | 0.457 G | 0.052 G | 0.17 s |
| trace_gdb.py (twice: repeatable to 0.001%) | 25.915 G | 0.43-0.44 G | 17.3-19.5 s |
| trace_gdb.py, mode fork | 26.13 G | 0.67 G | 19.1 s |

(perf stat counts gdb and its inferior.) Premise on keke: 26.0-27.4 G per trace; it holds.

**Where (instrumented scratch copy of the tracer, CPU of the gdb process per phase, ms):**

| phase | ms | share |
|---|---|---|
| breakpoint creation, 8,042 `gdb.Breakpoint("*0x..", internal=True)` (arm) | 15,201 | 89.5% |
| `continue` × 97 stops (gdb's per-stop work) | 1,278 | 7.5% |
| `bp.enabled = False` at the 97 stops (on_stop) | 376 | 2.2% |
| `run` to the first stop | 293 | 1.7% |
| `set(POOL)` at every stop, nm + names, clean-up | 29 + 41 + 36 | 0.6% |
| total of the Python-timed phases | 16,985 | |

**Growth with the number of breakpoints (HOT_PROF_LIMIT: first k one-shot addresses):**

| k | creation CPU | whole trace instructions:u |
|---|---|---|
| 1 | 0.2 ms | 0.98 G |
| 1,000 | 133-150 ms | 1.48 G |
| 3,000 | 1.38-1.52 s | 4.61 G |
| 6,000 | 7.75-8.49 s | 14.89 G |
| 8,042 (all) | 15.2-16.7 s | 25.93 G |

Creation grows about as k^2.3 (1,000 → 8,042: ×114 for ×8). The per-stop cost grows with k too (`continue` 1.1 ms
per stop at 1,000, 13 ms at 8,042), so gdb walks every breakpoint at each stop and each enable change.

**perf record -g** (instructions:u, the test's trace): 94.1% of samples in the gdb binary, 87% under the one
Python → gdb call path of the breakpoint constructor; libpython itself ~2%. gdb on the build hosts is stripped and
no debug symbols are installed, so gdb's own functions have no names (installing them needs root: not asked, not
needed: the phase timing above names the call).

**Variants measured (none passes):**
* `always-inserted off`: creation still 13.4 s; `continue` 1.28 → 6.17 s, kernel instructions 0.43 → 10.1 G.
  Insertion is not the creation cost, and `on` is right.
* Pool made after `starti` (a process exists): creation 16.7 s (no gain), and the first function (`_start`, at
  the stop pc) is lost: 93 addresses, not 94.

## Step 2: the build side (cargo xtask so, NIJI_SO_CACHE=0, shiki, the build's tracer wrapped per process)

| step | wall |
|---|---|
| so/trace-at-build (regen.sh: links, canon_host.sh, 25 probe traces, lists) | 236.4 s |
| so/trace-at-build-ldso (4 interpreter traces) | 4.0 s |
| so/total | 481.3 s |

The trace is 49% of an uncached product build. Per tracer process (each 4 CPU classes; the test's are 1):
25 probe traces, 30.0-61.7 G user instructions each (p_cold 61.7, p_nss 46.9, page_faults rebind 49.0, most
33-40), **967 G user instructions and 1,023 CPU-s in all**. The interpreter's 4 traces are 2.3-2.5 G each (a few
hundred functions). Note the 4 classes add little: a 4-class trace is 34 G against the 1-class 26 G, because
the cost is paid once per gdb process at creation (the pool is reused across classes, TRACE-BP-POOL).
The trace cache (XTASK-SO-PRODUCT-CACHE) skips this when the pre-group archive is unchanged; the CI train never
reads that cache (`NIJI_TRAIN`), so every train product build pays it.

## Step 3: the verdict per candidate

| candidate | cut (instructions:u) | same traced set | verdict |
|---|---|---|---|
| A. one-shot set as tracer-written `int3` bytes, after `starti` | 19-23× measured (10 runs) | byte-identical on 5 modes × {host, 4 classes}; redirect, fork, interpreter not yet | **PASS for the modes covered; briefed** (the story proves the rest) |
| B. `always-inserted off` | worse | yes | FAIL (measured) |
| C. make the pool after `starti` | none | no (loses `_start`) | FAIL (measured) |
| D. drop the per-stop `set(POOL)` | ≤ 0.2% | yes | FAIL (< 5×); A removes it anyway |
| E. fewer breakpoints (only some sections) | would be large | **no** | not pursued: needs a RULING and A makes it pointless |
| F. a tracer without gdb (own ptrace) | unknown | yes | not pursued: A gets ≥ 19× keeping gdb's register, syscall-catch and fork handling |

**A in numbers** (shiki, job hot-tracer-cost-2-int3-2, `page_faults` linked as regen.sh links it):

| mode | test form (1 class): before → after | build form (4 classes): before → after | output |
|---|---|---|---|
| true | 25.91 → 1.13 G (22.9×) | 33.68 → 1.65 G (20.4×) | identical |
| strings | 26.22 → 1.14 G (22.9×) | 35.23 → 1.72 G (20.4×) | identical |
| float | 26.16 → 1.14 G (22.9×) | 34.97 → 1.70 G (20.5×) | identical |
| mktime | 26.97 → 1.24 G (21.8×) | 38.90 → 2.06 G (18.9×) | identical |
| rebind | 28.23 → 1.30 G (21.7×) | 45.01 → 2.34 G (19.2×) | identical |

How the prototype works: after `starti`, the tracer reads each one-shot address's first byte and writes `0xcc`.
The per-call entries (CPU, clock, topology) stay gdb breakpoints. At a stop that is not a gdb breakpoint stop, with
pc-1 armed, it writes the byte back, sets pc to pc-1 and counts the function. `handle SIGTRAP nopass` keeps the
trap from the program. gdb reports such a stop as a plain `StopEvent`, not a `SignalEvent`: found by a probe, and the
first prototype run counted nothing because of it (job hot-tracer-cost-2-int3, superseded).

Projected effect (not measured, labelled): the products test's 4 traces (81 s of its 99.8 s wrapped run on keke)
→ about 4-6 s; trace-at-build 25 × ~2 G instead of 967 G of tracer instructions, so the 236 s step mostly goes
(its links, compiles and canon_host.sh remain). Both are for the story to measure.

## Not to redo
* The profile and the growth table above; the phase timing instrument is mkprof.py (scratch), reusable.
* A's output identity on true/strings/float/mktime/rebind in both class forms.

## Open questions
* None for a ruling: A keeps the traced set by construction and the story's gate is byte-identity.

## Exact next step
Submit `handoff/hot-tracer-cost/HOT-TRACER-INT3.md`.
