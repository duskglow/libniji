# LIBM-LD-DD-CORE(-2): handoff (stage 2 for `expl` done in the FMA build; booked Skylake-SP timing left)

Branch `task/libm-ld-dd-core-2` (role keke:~/w/r5). Code head 335176b72, with origin/next merged (LIBM-LD-HEAD-SLIM
included). Report: `handoff/reports/LIBM-LD-DD-CORE-2.json`. Stage-1 record: `handoff/reports/LIBM-LD-DD-CORE.json`
and `docs/plans/LIBM-DESIGN-ANALYSIS.md` section 4.5.

## Decisions in force
* D-10.139 (ruling #12979): the double-double E/L core is for the FMA build only; SSE2 keeps `wide_int_el`.
* D-10.140: the slim head (`mathret::elem87`) is used unchanged; the envelope is not touched.
* **D-10.141 (this run):** `expl`'s in-place tier in the FMA build is `niji_math::wide_dd_core` (entry
  `wide::fma_build::exp_any_mxcsr`, chosen by `hot::expl_any` on D-10.50's byte). It reuses the integer tier's E1
  reduction (`wide_int_el::exp_reduce`, split out of `exp_fix`, same code) and its rounding test
  (`wide_int::round_within`, `ERR = 2^32 + 4`, bound `2^-96`, proved `2^-99.5` for ANY rounding direction, proof
  D0-D6 in the module doc). Final rounding is the integer test, not an x87 `fadd`: independent of x87 precision
  control (an `fadd` under the caller's word rounds to 53 bits at PC 53) and needs no asm. Undecided operands go on
  to the integer kernel, then the switched envelope.
* Table `WD_EXP2T` (128 double-doubles) and `WD_E3..WD_E9` come from `cargo xtask tables` (ld_explog_tables.rs).

## Measured (keke, Zen 1, `cargo xtask bench --compare --counters`, unbooked; job libm-ld-dd-core-2-ldddc2-counts)
Before = the same head with `GLIBC_TUNABLES=glibc.cpu.hwcaps=-FMA` (the SSE2 build runs the integer kernel, the code
next runs for `expl`). No merge-base run was taken.
| row | FMA build (dd core) instr / ns | SSE2 build (integer) instr / ns | glibc instr / ns |
|---|---|---|---|
| expl | 420.6 / 151.44 | 511.5 / 160.46 | 82.8 / 50.6 |
| expl_upward | 419.8 / 165.28 | 512.9 / 158.34 | 83.5 / 78.6 |
| logl (control) | 439.5 / 141.12 | 439.3 / 141.85 | 47.8 |
| sinl (control) | 570.7 / 166.45 | 570.6 / 166.14 | 1084.9 |
Zen 1 ns are unbooked and noisy (ranges in the log overlap); they are not a verdict.
The dd path is 420 instructions against the prototype's ~176 for the kernel: about 200 are the head, `exp_special`,
the `Num` conversion and the rounding test, shared with the integer path.

Per-phase split of one FMA `expl` call (leg 2; callgrind on keke of the release `cbench_libm`, `CBENCH_ROWS=expl`,
2048 calls; per call, by source file of the inlined code; job libm-ld-dd-core-2-ldddc2-prof):
| phase | instr/call |
|---|---|
| dd core (`wide_dd_core.rs`, `fma.rs` intrinsics, `dd.rs`) | ~144 |
| E1 reduction, integer (`wide_int_el::exp_reduce`) | ~51 |
| rounding test (`wide_int::round_within`) | ~41 |
| `exp_special` and decode (`wide.rs`, `float.rs`) | ~40 |
| head and envelope (`mathret`, `hint`, `fpu`, `fpregs`, `hot`, export, `expl` symbol) | ~97 |
| integer bit helpers (`uint_macros`, spread over the above) | ~23 |
glibc's whole call is ~83. Only the head (D-10.140, not ours to touch) and the core's own phases are left to cut:
a dd-native E1 reduction (no `u128` round trip) and a rounding test on the dd value are the next targets.

## Jobs (final head 335176b72)
keke:libm-ld-dd-core-2-ldddc2-gate2 (rc 0), keke:libm-ld-dd-core-2-ldddc2-plants2 (4 CAUGHT, 1 EQUIVALENT),
keke:libm-ld-dd-core-2-ldddc2-counts (rc 0). Superseded: ldddc2-gate (static red: arch tags, record paths),
ldddc2-plants (margin plant survived; fixed with the refusal test, `--release` dropped from plant commands).
Leg 2 (head c0d3d393a, code as 335176b72): keke:libm-ld-dd-core-2-ldddc2-stage2 (rc 0, staged tar),
keke:libm-ld-dd-core-2-ldddc2-prof (rc 0, callgrind). Superseded: ldddc2-stage (rc 1, bench takes `--only`).

## Not done / open
* **Timing on Skylake-SP (booked)**: staging fixed in leg 2 (the first try lacked the tarball argument; `bench
  --stage` takes `--only <bench>`, `bench --compare` takes the bench name as a positional and no `--staged`).
  Staged tar of c0d3d393a: keke and mei `~/work/LIBM-LD-DD-CORE-2/stage.tar` (job ldddc2-stage2). time.sh on mei uses
  `--tunables glibc.cpu.hwcaps=-FMA` for the SSE2 build (dry-run on keke rc 0, expl 511.9 instr). Booking 205 waited
  06:06-06:57Z behind a priority-82 story on mei and was cancelled unused: no drain plus run fitted the deadline.
* Not retired: `wide_dd.rs` and the integer tier's FMA-build use for `expl` stay until the Skylake-SP timing shows
  no slower row (D-10.139).
* Not moved yet: exp2l, exp10l, expm1l (the core takes `c, cs` already; they need `*_any_mxcsr` heads first), the
  logs (an L core), M1's hyperbolics.

## Exact next step
1. Book early (mei drains 30-60 min behind higher-priority work): `ops timing-book mei 40 --story <id>`. The code
   is unchanged since c0d3d393a, so the staged tar (keke and mei `~/work/LIBM-LD-DD-CORE-2/stage.tar`) still
   applies if the next story's role is keke:~/w/r5 or the tar is copied with tools/lab_copy.sh under the new story
   id. Then: `ssh mei 'setsid nohup ~/bin/timing <label> bash ~/work/LIBM-LD-DD-CORE-2/time.sh
   ~/work/LIBM-LD-DD-CORE-2/stage.tar >/dev/null 2>&1 &'`. Land only if expl and expl_upward are no slower on
   Skylake-SP; otherwise revert the FMA routing in `hot::expl_any` and record the negative row.
2. The profile is done (table above): cut the dd path's own phases (dd-native E1 reduction, rounding test on the dd
   value), then the next family (exp2l, exp10l, expm1l need `*_any_mxcsr` heads first).
