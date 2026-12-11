# BUILD-PGO-BOLT-PROBE: do PGO, BOLT and per-CPU kernel tuning pay off for libniji?

Planning story (owner 12-10, "7 needs measurement"). Measurement and a recommendation; no product change.

## 0. Decision rule (written and committed before any measurement)

Measured on the shipped profile (`NIJI_FULL_PROFILE=1`, fat LTO), dynamic products, against the same head built
without the candidate. Deterministic columns only: user instructions and page faults (address randomisation off,
each program proved to run under the measured loader). Time is advisory on a build host.

A candidate (PGO, BOLT) is recommended for implementation only if **all** hold:

1. **Gain.** Either the geometric mean of user instructions over the workload rows falls by at least 3 %, or the
   median user instructions per start (`<prog> --version`) fall by at least 3 %, or page faults per start fall by
   at least 1 in the median.
2. **Ratchet.** No workload row's instructions and no program's start-up instructions rise by more than 1 %, and no
   start's page faults rise by more than 1 (the start-up fault bounds are count + 1, D-X.53).
3. **Reproducible.** Two clean builds from the same committed profile are byte-identical (`libc.so.6`, `ld.so`,
   `libc.a`), and nothing at package build time reads the build host (the profile is a file in the tree).
4. **Build cost.** The profile-use (package) build takes at most 25 % longer than today's; the deliberate
   regeneration (instrumented build plus training) fits in 60 minutes on one build host.
5. **Coexists with the layout contracts.** `cargo xtask so`'s own checks (start-up group, windows, contracts) pass
   on the candidate build, or the candidate replaces what they protect with a measured equal or better count.
6. **Clean room.** The profile comes from libniji's own workloads only.

A candidate that passes 1 only on its own training rows (the same workloads) and not on rows it was not trained on
(the per-call bench rows, start-up of programs) is reported as over-fitted and not recommended.

Per-CPU kernel tuning is recommended only if, for one kernel family, a measured per-CPU-class choice beats today's
hand choice by at least 5 % on a row that a workload spends time in, with no row worse, and the choice can be stored
as committed data keyed by CPU class and selected at run time (CPUID), never measured on the package build host.

## 1. Method

The build host (AMD EPYC 7551, Zen 1, a VM, 60 vCPUs shared with other roles' gates: build times below are
wall times under that load). Head 9b818d928 (origin/next). rustc 1.99.1 (LLVM 23.1.1); `llvm-profdata` of the same
LLVM major from a nightly toolchain's `llvm-tools` (the pinned toolchain does not have the component). BOLT: Debian
trixie `bolt-19` from the local mirror, unpacked into an unprivileged root (`mmdebstrap --mode=unshare`), never
installed. Scripts and raw rows stay in the build role's work directory for this story (not in the tree).

* Workloads: the 30 rows of `validation/wl_workloads.sh` (the nightly set) on the release dynamic kit (coreutils,
  sed, grep, gawk, tar, gzip, make, bash, diff), whose interpreter and `libc.so.6` paths were rewritten in place to a
  same-length symlink, so one kit runs every variant. Training set = this set (the over-fitting check is the
  per-call rows and the start-ups, which are not training).
* Counts (`meas.sh`): every kit program and probe binary first proved to start under the variant's loader
  (`validation/loader_proof.c`); `setarch -R`; `perf stat` instructions:u and page faults. Start-up: each program's
  `--version`, median of 5. Workloads: median of 3. Per call: the `validation/percall` harness (11 specs, 94 cases),
  dynamic, (I(N) - I(0)) / N, medians of 3. Base is measured twice (two jobs) as the noise check.

## 2. PGO (rustc `-Cprofile-generate` / `-Cprofile-use`)

What it took (each item is work an implementation must do):
1. **The profiling runtime is not in the product.** `cargo rustc --crate-type staticlib` leaves `profiler_builtins`
   out of `libc.a`, so the instrumented `libc.so.6` linked with `__llvm_profile_instrument_memop` undefined (every
   program: exit 127). Linking the toolchain's `libprofiler_builtins-*.rlib` into the shared-object link with
   `-u __llvm_profile_runtime` fixed it (its constructor sits in `libc.so.6`'s `DT_INIT_ARRAY`; the write at exit runs
   through libniji's own `atexit` and stdio).
2. **Only `libc.so.6` can be instrumented as products are split today.** `libresolv.so.2` (and `libm.so.6`) are built
   with the same flags and need the runtime from `libc.so.6`, which does not export it: `xtask so` stops there. The
   probe trained `libc.so.6` only; `ld.so` and libm were not trained (they still build with `-Cprofile-use`, with no
   data for their functions).
3. **Training**: 209 s for the 30 workloads; 7.6 MB of raw profiles; merged profile 2,694,608 bytes
   (sha256 513a8d26...). It is committed-data sized, but its keys are mangled function names plus CFG hashes: any code
   change makes entries go stale silently (`plan/layout-rethink.md` 2(b)).
4. **Build**: base clean release build 1,071 s; instrumented build 1,030 s; the two PGO builds ran side by side in
   two directories, 1,880 / 1,897 s each. That is two builds sharing the host, so the profile-use cost itself is
   **not measured** (criterion 4 open).
5. **Reproducible: yes, for what was built.** The two PGO builds (role tree and a RAM copy, same profile file) gave
   byte-identical `libc.so.6`, `libc.a` and `libm.so.6`.
6. **The PGO build fails `xtask so`'s own checks**: D-10.68, "8 partial-register merge(s) on libm hot paths"
   (`sinf+0x1ac`, `tanf+0x1ac`: `cvtsi2sd` merging into a register not written on that path). PGO changes code
   generation outside the trained library (libm had no profile data, yet its hot code changed), so `ld.so` was not
   produced. Criterion 5 fails as built.
7. **Layout**: trace-at-build ran on the PGO build and grouped it (98 start-up keys, 461 hot-text keys, as on base),
   so the two coexist mechanically. But the start-up group grew from **11 to 13** 64 KiB window bins (bin 0: 106
   sections in 64,072 bytes on base, 55 sections in 64,040 bytes with PGO): PGO inlines more into the start-up
   functions. `libc.so.6` `.text` 3,711,945 -> 3,818,761 bytes (+2.9 %); `libc.a` 47.0 -> 48.2 MB.

### 2.1 Counts (PGO `libc.so.6`, base `ld.so` and libm, against base)

Job `build-pgo-bolt-probe-counts` (base and PGO in one job; base also measured by `build-pgo-bolt-probe-counts-base`).
Noise (base against base, the two jobs): start-up and workload instructions 0.00 % / -0.01 % geomean, 0 faults at
start; per call one row moved (`readdir`, +22 %, file-system dependent), every other row within 1 %.

| rows | n | instructions geomean | median | best | worst | rows > +1 % | faults |
|---|---|---|---|---|---|---|---|
| start-up (`--version`) | 18 | -0.22 % | -0.23 % | -0.39 % (sed) | -0.01 % (diff) | 0 | median **+3**, max +4 per start |
| workloads (training set) | 30 | +0.00 % | +0.00 % | -0.88 % (sed-utf8) | +1.03 % (cut-tr-uniq) | 1 | median +4 per run (printf-loop: +3 x 20,000 starts) |
| per call (not trained) | 94 | -0.23 % | +0.00 % | -12.5 % (`iswalpha_l` CJK) | +5.66 % (`mbrtowc` ASCII) | 13 | - |

Per-call rows that moved by more than 3 %: regexec -7.6 % / -4.7 %, backreference regex -3.2 %, `printf` short -3.6 %,
`mktime` -3.4 %, `localtime_r` -3.1 %; against `mbrtowc` +5.7 % / +4.4 %, `opendir`/`closedir` +4.6 %, `wcwidth`
+4.0 %, `fwrite` short +3.2 %. Example start-ups (instructions, faults): sed 332,333 / 82 -> 331,022 / 86; ls
253,638 / 84 -> 253,013 / 86; bash 417,055 / 106 -> 416,374 / 107.

Reading: PGO trades start-up page faults (the start-up group grew from 11 to 13 windows) for no aggregate instruction
gain. The hot kernels (string, memory, scanning) are assembly in `csys`, which PGO does not touch. The Rust code it
does reach moves both ways by a few per cent per row and nets to zero.

## 3. BOLT (post-link, `libc.so.6`)

Not measured end to end: no optimised library could be produced on this host. What was found:
1. **Input**: BOLT needs the link's relocations (`--emit-relocs`). With them, `xtask so`'s check of load-time
   lookups misreads the static relocations ("235 functions the object defines are still looked up at load time") and
   fails. The probe linked each shared object twice (once with relocations kept, saved as BOLT's input). The kept
   copy's loaded bytes equal the product's. The RAM-directory rebuild's `libc.so.6` and `libc.a` were byte-identical
   to the role build's.
2. **Instrumentation** (`llvm-bolt -instrument`): crashes (SIGSEGV after 4 s). Before the crash it reports
   `niji_machine_restorer` in conflict with its FDE, a symbol in the middle of a function, and references into the
   middle of instructions in three functions (a vDSO lookup, the regex DFA, `niji_hot_strstr_slow`).
3. **Plain rewrite without a profile**: works (6 s; two functions skipped).
4. **Sampled profile** (Zen 1 has no LBR, so `perf record -e cycles:u` and `perf2bolt -nl`): `perf report` puts 75 %
   of a workload's samples in libniji's `libc.so.6`, but `perf2bolt` maps none of them: "out of range samples
   recorded in unknown regions: 6609 (100.0%)", one of 5,000 functions profiled, with or without build ids. Cause
   **not found**. The text segment is mapped the ordinary way (r-x at file offset 0x20000 = vaddr 0x20000).
5. **Interaction with trace-at-build (by construction, not measured)**: BOLT's function reordering rewrites
   `libc.so.6`'s text order and by default moves hot code to a new segment. That **replaces** the grouped start-up
   layout in `libc.so.6` (order, cluster alignment, TEXT-PREFIX, the windows the fault bounds count) and cannot reach
   `libc.a`, where the layout contracts are defined (static links). It would need its own dynamic contracts, or
   trace-at-build would have to feed it the order (`-reorder-functions=user`), which duplicates what the link already
   does. It also rewrites the whole shipped object with a second toolchain: a large trust and debugging step for a C
   library.

## 4. Per-CPU kernel tuning (memcpy / memset, the `rep movsb` crossover)

Not measured here. The build host's CPU does not report ERMS, so libniji never takes the `rep movsb` path on it and
there is no choice to tune. Timing requires a booked timing host. From the records:
* Today's hand choice (D-4.14): `rep movsb` / `rep stosb` from 1,280 bytes on every ERMS CPU, measured on one
  i9-14900KF (FSRM): loops 9.0 against ERMS 9.8 ns at 1 KiB, 15.0 against 10.6 ns at 1.5 KiB. The non-AVX2 ERMS
  classes (Ivy Bridge, N100) already have a measured policy (MEMCPY-POLICY, -NONAVX2-THRESHOLD). The register lists
  FSRM P-cores (Ice Lake+, Zen 3+) and 64 KiB to 1 MiB as **not measured**
  (`docs/saturation/03-memory-and-string-kernels.md`).
* So the most a per-class threshold can win is the gap between the two kernels inside the crossover band of each
  class, only for calls whose sizes fall in that band. On the one measured CPU that gap is 8 % one way at 1 KiB and
  29 % the other way at 1.5 KiB. Elsewhere it is 0.
* FFTW/ATLAS-style tuning at build or install time measures the build or install host. That breaks reproducible
  package builds and makes the product depend on the machine that built it, so it is ruled out by the constraints.
  The form that keeps builds reproducible is **committed data**: a small table, CPU class (vendor, family/model or
  feature set: ERMS, FSRM, AVX2) -> threshold, read by `boundary::cpu` at start-up. It would be regenerated
  deliberately from booked timing-host sweeps, the way the bench limits are. The tunable
  (`niji.cpu.rep_movsb_threshold`) stays the override.

## 5. Verdict against the rule (section 0)

* **PGO: rejected.** It fails criterion 1 (start-up -0.22 %, workloads +0.00 %, per call -0.23 %: nothing near 3 %),
  criterion 2 (+3 page faults per start, against a bound of +1; 13 per-call rows over +1 %, up to +5.7 %) and
  criterion 5 (the PGO build stops at `xtask so`'s D-10.68 check in libm, which was not even trained; `ld.so` is not
  produced). It passes criterion 3 (`libc.so.6`, `libc.a`, `libm.so.6` byte-identical from one profile in two
  directories). Criterion 4 is not measured alone. No brief: the counts give no reason to fix the build path.
* **BOLT: not recommended.** Criteria 1 and 2 cannot be measured: BOLT 19 crashes instrumenting `libc.so.6`, and its
  sampled path maps no samples. Even if both were fixed, it replaces the start-up layout of `libc.so.6` instead of
  coexisting with it, cannot reach `libc.a`, and needs a link mode that today's checks reject (3.1, 3.5). No brief.
* **Per-CPU tuning: no build- or install-time tuning** (it breaks reproducible builds). A committed per-class
  threshold table is the reproducible form; whether it beats the hand choice by 5 % is unmeasured. The measurement
  brief is `handoff/build-pgo-bolt-probe/MEMCPY-CLASS-TABLE.md` (booked timing hosts, FSRM and non-FSRM ERMS classes).
* **Better use of the same goal ("the build finds the efficient path itself")**: trace-at-build already does this
  for layout, from libniji's own probes, reproducibly. Per-call speed comes from kernel work measured per row
  (the saturation register). Neither PGO nor BOLT reached a measured gain here that would justify a second profile
  pipeline beside it.

## 6. cargo-pgo (coordinator note, 12-11, after the measurements)

`cargo-pgo` 0.3.0 (crates.io; MIT, compatible; minimum Rust 1.85; not installed on the build hosts). Its
documentation describes a wrapper around `cargo build` that adds the `-Cprofile-generate` / `-Cprofile-use` flags,
merges with `llvm-profdata` and drives `llvm-bolt` (not run here). For libniji it would replace two scripted
steps (the flags and the merge). It would not address what the probe met: the products are linked by `xtask so`,
not cargo; the staticlib leaves out the profiling runtime; libresolv needs that runtime; and the BOLT failures are in
`llvm-bolt` and `perf2bolt` themselves. The verdict rests on what PGO did to the code (section 2.1), which does not
depend on the tool that sets the flags. Worth adopting only if PGO or BOLT is reopened.
