# PRINTF-LOOP-START: attribution of the dynamic printf-loop excess (no libc cut)

Branch `task/printf-loop-start`, base next dc4cb6ded. Verdict: no code change. The brief's premise is stale on current
next, and what is left is loader-side, so it goes to DYN-START-INSTR-PROFILE (coordinator note on #10338: accepted;
stop with the attribution because the libc part is under 20k).

## Measurements (mei, Skylake-SP, release products of dc4cb6ded, ASLR off, `env -i`)

`printf` is the dynamic kit's coreutils binary (kit 7a20d91cd), re-pointed byte-for-byte (same-length path) at the
dc4cb6ded `libc.so.6` / `ld.so`. glibc is the kit's glibc build. static is the 7a20d91cd static kit (old, reference
only). Env `wl` = the workload run env (`LANG=en_US.UTF-8 LC_CTYPE=C.UTF-8`); env `c` = no locale variables.

Per start, instructions:u / page faults, median of 11 (job `printf-loop-start-counts-base`):

| env | form | glibc | libniji dyn | ratio | static |
|---|---|---|---|---|---|
| wl | `printf '%s %d %x\n' a 12345 12345` | 243,119 / 73 | 243,734 / 86 | 1.003 | 62,847 / 49 |
| wl | `--version` | 319,601 / 73 | 283,512 / 97 | 0.887 | 102,588 / 60 |
| c | format | 165,764 / 60 | 201,941 / 75 | 1.218 | 18,239 / 33 |
| c | `--version` | 166,037 / 60 | 202,932 / 80 | 1.222 | 19,301 / 36 |

The same binary on products of b9eea78 (12-10 00:20, before LD-ELF-VIEW-ONCE-2 landed) measured 285,835 (wl format)
and 244,055 (c format) (job `printf-loop-start-early`). About 42k has gone since then; it fits LD-ELF-VIEW-ONCE-2
(946af9646), but this was not bisected.

Exact split of one format start by object, Intel PT (`perf record -e intel_pt//u`, `perf script --itrace=i1i`; totals
within 1% of perf stat; job `printf-loop-start-pt`). glibc is split per object only:

| env | object | glibc | libniji dyn | delta |
|---|---|---|---|---|
| c | ld.so | 149,581 | 182,906 | +33,325 |
| c | libc.so.6 | 15,091 | 16,980 | +1,889 |
| c | program | 2,811 | 2,728 | -83 |
| wl | ld.so | 150,761 | 183,428 | +32,667 |
| wl | libc.so.6 | 91,121 | 58,245 | -32,876 |

The printf-loop row's command shape, 2,000 iterations, workload env, median of 5 (job `printf-loop-start-row`):
glibc 262,967 instr / 73.0 faults per iteration, libniji dyn 262,092 / 86.0 (instructions 0.997, faults 1.178),
static 81,359 / 49.0.

## What this means

- The printf-loop instruction excess in the 12-10 nightly (611a2680a, 1.367) is gone on current next: 0.997 on this host.
- What is left of the dynamic start excess is the fixed loader cost: +33k instructions per start in ld.so in both
  envs. It is the same for `--version` and for a formatting start. `--version` only looked at parity because, in the
  workload env, libniji's locale and message path costs about 33k less than glibc's, which hides the loader excess.
  libc.so.6 is +1.9k with no locale and -33k with the workload locale: there is no libc cut to make (decision rule).
- Faults: +13 per start (wl) and +15 (c). Not this story's; these are the DYN-START-FAULTS line's.

## For DYN-START-INSTR-PROFILE (the numbers it was asked to get)

libniji ld.so, one bare-env format start, 182,906 instructions. Top functions by exact PT count:
`reloc::quick_target` 53,640 (29%); `ld::image::ProcImage` (one routine) 26,705; `elf::Dynamic::hashed_string`
17,806; `reloc::fill_wants` 7,884; `elf::GnuHash::symbol_count` 6,207; `elf::Dynamic::versym_versions` 5,507;
`symbols::Object::version_name` 4,420; `ld::link::finish` 3,912; `reloc::Loads::inside` 3,302;
`ld::image::image_spans` 2,854; `bootstrap::relocate_self` 2,738; `ld::link::link` 2,715. Relocation target lookup
and symbol/version hashing make up most of the +33k. The method (same-length re-point of a kit binary, PT per object
and function) needs no rebuilt kit and gives exact, deterministic counts. mei's `perf_event_max_sample_rate` is 4000,
so a `perf record -e instructions:u` profile of short starts there is throttled and its split is biased; use PT.

## Not to redo

- Do not look for the printf-loop excess in libc (setlocale, printf, number conversion, exit flush): it is not there
  on current next.
- The nightly's `--version` vs format comparison in the workload env does not separate loader from libc; use env `c`.

Next step: none for this story. DYN-START-INSTR-PROFILE owns the ld.so +33k. The next nightly should show printf-loop
dynamic instructions at about 1.0.
