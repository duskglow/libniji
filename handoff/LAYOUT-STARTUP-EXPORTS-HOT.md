# LAYOUT-STARTUP-EXPORTS-HOT: which libc.so.6 functions a dynamic start runs, and where they sit (evidence only)

Branch `task/layout-startup-exports-hot`, from origin/next af9a58a2f. No code change: this run measured the brief's
"check first" step, found the premise too narrow and flagged it (#10379, challenge). Decisions in force: none new.

## Finding (Skylake-SP role host shiki, release products of af9a58a2f, `NIJI_FULL_PROFILE=1 cargo xtask so`)

libc.so.6's hot group (offsets 0x20000-0xafa4e, 574 KiB, from `layout-bins.tsv`) is the order of
`hot-text.list`, which `tools/hottext/regen.sh` traces from **static** probes only. Nothing traces a dynamic start
against libc.so.6 (`ldso_trace.sh` traces the interpreter's functions, not libc's). So every function only a
dynamic start runs is placed by object order, wherever unrelated code puts it. That covers exported entries and
internal functions alike:

| start (dynamic, libniji loader) | libc.so.6 functions run | outside the hot group: exported / internal | 4 KiB pages outside | 64 KiB windows outside |
|---|---|---|---|---|
| empty main | 40 | 2 / 6 | 7 | 4 (0x0b, 0x21, 0x2c, 0x2d) |
| printf --version | 170 | 6 / 9 | 12 | 7 |
| bash --version | 188 | 10 / 12 | 18 | 11 |
| sort --version | 202 | 17 / 24 | 28 | 17 |
| ls --version | 212 | 15 / 40 | 38 | 15 |
| tar --version | not counted | 17 / 39 | 38 | 14 |
| ls /usr (LC_ALL=C) | not counted | 20 / 44 | 40 | 16 |

The empty main's outside set is the dynamic start itself: `start_under_niji_ld`, `carry_initial_words`, `map_thread`
(internal), `__niji_libc_early_init`, `__cxa_finalize`, `niji_link_alloc_family`, `niji_link_fpu_control`. The
premise's `__cxa_atexit` (0x2c85c0) is one of 39 exported entries outside the group that some start runs:
`__cxa_atexit __cxa_finalize __niji_libc_early_init exit fileno __freading __fsetlocking getdelim fopen realloc
reallocarray statfs sysconf access strstr putc_unlocked fwrite_unlocked __ctype_b_loc __ctype_toupper_loc fcntl
_setjmp __sigsetjmp statx __memset_chk sigaction signal clock_gettime gettimeofday closedir opendir readdir qsort
sigaddset sigemptyset sigismember getegid geteuid mblen ttyname`. Exported-only would leave the internal ones,
`carry_initial_words` among them (the function whose shrink moved `__cxa_atexit` in #9843 runs at every dynamic
start itself).

## Base per-start table (af9a58a2f, release; 11 runs, median; ASLR off; every dynamic row's loader proved)

Instructions:u / page faults from the exec on. Every one of the 11 fault counts was identical in every row.

| row | instr | faults | row | instr | faults |
|---|---|---|---|---|---|
| empty main, static | 2772 | 8 | empty main, dynamic | 132944 | 56 |
| sort | 913260 | 226 | ls | 624198 | 136 |
| wc | 313837 | 102 | md5sum | 831600 | 217 |
| cut | 296751 | 99 | tr | 290462 | 100 |
| uniq | 292606 | 100 | seq | 294895 | 99 |
| printf | 288996 | 98 | du | 337178 | 99 |
| sed | 772114 | 144 | bash | 684976 | 140 |
| grep | 528150 | 118 | gawk | 2059191 | 202 |
| diff | 382431 | 107 | tar | 1326581 | 154 |
| gzip | 217985 | 78 | make | 428932 | 139 |
| ls /usr (C) | 549581 | 124 | bash -c : | 1007342 | 175 |
| printf '%s %d\n' a 1 | 246755 | 88 | | | |

The 18 programs are the host's own glibc-built binaries (the drop-in case), each copied with its PT_INTERP rewritten
in place to a short path linking libniji's ld.so and started with `LD_LIBRARY_PATH` naming the products. The
counter is a static program, so that variable reaches only the counted program (perf_event_open on the child,
enable-on-exec, personality ADDR_NO_RANDOMIZE). `validation/loader_proof.c` (built static) proves each row once. The
workload kits (`validation/wl_prep.sh`) cannot be built on shiki: it has no validation build trees, so wl_prep stops
at "no link command for sort". So there is no static 18-program row here. The static start-up rows are
hot_text_products and cbench_startup.

## Method and tools (not in the tree; on shiki in the story's work directory, work/LAYOUT-STARTUP-EXPORTS-HOT)

`dyntrace.py` + `dtrace.sh`: gdb stops at the loader's first link-map event (libniji's ld.so implements r_debug),
puts a counting breakpoint on every function of the mapped libc.so.6 (`nm`, 6213 offsets), and records first-touch
order. The first hit is `__niji_libc_early_init`, so nothing of libc ran before the breakpoints. `measure.sh` +
`cnt.c` + `setinterp.py`: the table above. `analyze.py`: hot-group extent from `layout-bins.tsv`, the per-trace
outside list. `snap_measure.sh <tag>`: snapshot the role's release products, then measure and trace them.
Results: `base.counts.tsv`, `base.analysis.txt`, `base.tr/`.

## The ruling (#10379, answered 21:47Z): re-scope accepted

The coordinator briefed LAYOUT-DYN-TRACE, stacked on HOT-TRACER-INT3 (cheap traces first). The added traces must not make the
uncached build slower than today. This story hands back INCOMPLETE with the base table and tools. The design
recommended in the flag:


Recommended design: a dynamic trace at build. Link an ungrouped libc.so.6 from `hot-text.pre-group.a`. Trace a
dynamic empty main and a tool-shaped probe against it with this tracer's method, adapted into `trace_gdb.py`'s
virtual CPU and clock, which fix the trace. Merge the names into `hot-text.list`: the dynamic start's functions in
the startup tier, program-called exports in the tool tier. Exported entries keep 64 (D-4.33). Unknown costs to
measure: build time (trace-at-build is already 265 of 1367 s, and the gate-time trend alert is open), and window-bin
0's headroom (312 B after STARTUP-ALIGN-16), which static programs share.
Estimated gain, not measured: up to -4 of 56 faults for the dynamic empty main and up to -16 of 124 for ls /usr.

## Not done

Brief steps 1 (code), 2 (before/after table) and 3 (SHADOW-PROBE-FROM-HASH on top): they wait for the ruling.

## What not to redo

The base table and traces above, made on af9a58a2f. A newer next needs them re-run: `snap_measure.sh` after a release
`cargo xtask so` in the role, about 15 min.

## Exact next step

None in this story: LAYOUT-DYN-TRACE takes it over. For that story: implement the dynamic trace in
`tools/hottext/regen.sh` / `xtask/src/so.rs` (`trace_layout`), build release, run `snap_measure.sh branch`, and
compare with `base.counts.tsv`.

## LAYOUT-STARTUP-EXPORTS-HOT-2 (continuation, closed without work)

Branch `task/layout-startup-exports-hot-2`, inheriting 9f1fa7e4e. The dispatcher opened this continuation after
run 1's INCOMPLETE hand-back. Its remaining work had already moved to LAYOUT-DYN-TRACE (rulings #10379 and #10382),
so this story was a duplicate. I flagged that (#10403), and the coordinator answered: hand back DO NOT LAND with
no work; LAYOUT-DYN-TRACE owns it. On keke, clippy and `cargo xtask static` were clean on the inherited head. No
code changed.

For LAYOUT-DYN-TRACE: next moved past af9a58a2f (to 9b818d928 when this ran) with loader and runtime code changes
(`crates/ld/src/elf.rs`, `crates/boundary/src/ld/*`, `crates/boundary/src/process.rs`,
`crates/boundary/src/runtime.rs`). The offsets, windows and base counts above are therefore stale; re-run
`snap_measure.sh` on its own base before comparing.
