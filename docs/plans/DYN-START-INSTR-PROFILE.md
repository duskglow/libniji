# DYN-START-INSTR-PROFILE: where a dynamic start's surplus instructions go

Measured on the Zen 1 build host, release products of next 611a2680a (the nightly kit's), the workload kit's
programs (`validation/wl_kits.sh`: the same sources linked against libniji's `libc.so.6` and loader, and against the
installed glibc 2.39). `<prog> --version`, user instructions (`instructions:u`), median of 9 unless stated.

## 1. The ratio depends on the environment, not on the program

| program | no locale variables (`env -i PATH=...`) | `LANG=C.UTF-8` | `LANG=en_US.UTF-8` |
|---|---|---|---|
| gzip | 166,112 vs 238,873 (1.438) | 340,820 vs 253,909 (0.744) | 186,680 vs 289,857 (1.552) |
| printf | 159,887 vs 220,154 (1.376) | 337,183 vs 235,093 (0.697) | 302,647 vs 309,625 (1.023) |
| gawk | 454,012 vs 640,898 (1.411) | 564,420 vs 655,096 (1.160) | 587,036 vs 764,597 (1.302) |
| bash | 293,982 vs 447,029 (1.520) | 471,348 vs 462,159 (0.980) | 452,344 vs 533,012 (1.178) |

(glibc vs libniji, ASLR on as the kit runs it; with ASLR off, `setarch -R`, every value moves by under 0.2%.)

With no locale variables every program pays the same kind of surplus (+60k printf, +73k gzip, +153k bash, +187k
gawk). Under `en_US.UTF-8` the coreutils programs call locale-dependent code whose cost is higher in the reference
than in libniji, which hides the loader's surplus: printf's 0.99 in the nightly table is that, not a program without
the surplus. gzip shows the surplus because `gzip --version` does little locale work. The nightly table's own values
(gzip 206,113 / 300,174, printf 322,867 / 319,961) match none of the environments above exactly; they lie closest to
`LANG=en_US.UTF-8` with the larger environment of a job (28 variables). Probable cause (inferred, not proven): the nightly runs from a timer, whose session
passes `LANG` and no `LC_CTYPE`, while an interactive session here also passes `LC_CTYPE=C.UTF-8` (which gives gzip
264k / 291k). Rows of that table compare only under one stated environment.

Current next (dc4cb6ded, after LD-ELF-VIEW-ONCE-2), the kit on the Zen 1 host in a job environment with
`LANG=en_US.UTF-8` and `LC_CTYPE=C.UTF-8`, median of 3: gzip 265,858 vs 275,071 (1.035), gawk 648,824 vs 748,233
(1.153), bash 471,115 vs 519,461 (1.103), printf 339,284 vs 294,689 (0.869). In that environment next 611a2680a gave
gzip 264,229 vs 291,024: LD-ELF-VIEW-ONCE-2 took about 16k from each start.

## 2. Split by object (no locale variables)

| program | libniji: loader / libc.so.6 / program (exact, single-step trace) | reference: loader / libc.so.6 / program (sampled) |
|---|---|---|
| gzip | 219,859 / 15,878 / 1,251 (total 236,988) | ~123k / ~42.5k / ~0 (total 166,107) |
| printf | 197,878 / 20,042 / 392 (total 218,312) | not separable (22% of samples unattributed) |
| gawk | 479,473 / 106,422 / 48,167, libm 239 (total 634,301) | ~222k / ~148k / ~42k, libm ~25k (total 454,009) |

The exact trace (`sstep`, LD-LOOKUP-RETHINK's kit: every user instruction from exec to exit) sums to perf's count
within 0.2% (gzip 236,988 against 238,873 by `perf stat` in the same environment with ASLR on). The reference is
split by object only (perf samples at period 40,009 over 3,000 starts, normalised over the program's own samples; object level, no symbols):
gzip's attribution leaves 0.3% unattributed, gawk's 3.6%. So the surplus is the loader's: gzip +97k in the loader,
-27k in libc's start-up (net +73k); gawk about +257k in the loader, -42k in libc.

## 3. Split of libniji's loader by phase (gzip, exact; printf in brackets)

| phase | instructions | share of the loader |
|---|---|---|
| self-relocation, environment scan, entry (`niji_ld_start` less `run`) | 12k (6.4k) | 5% |
| mapping the objects (`link` less `finish`) | 18.7k (18.7k) | 9% |
| per-object views: dynamic tags, hash table checks, version tables (`finish` less relocation) | 40k (38k) | 18% |
| relocation, symbol lookup included (`relocate_first`) | 154k (134k) | 70% |
| of which the symbol lookup (`quick_target`, inclusive) | 100k (86k) | |
| of which the name hash and end (`hashed_string`) | 19.5k (17.8k) | |

Relocation counts: gzip 85 symbolic (80 `JUMP_SLOT`, 5 `GLOB_DAT`) and libniji's `libc.so.6` 47, so 132 lookups:
about 1,170 instructions per symbolic relocation, of which about 760 in the lookup itself (two objects walked per
lookup on average). The reference resolves more symbols per start (its `libc.so.6` has 101 symbolic and 46
`IRELATIVE` relocations against libniji's 47) for a whole-loader cost of about 123k. The kit's gawk names only
`libm.so.6` and `libc.so.6` (no gmp, mpfr or readline): its larger surplus is its 205 symbolic relocations plus 1,036
`RELATIVE` ones, not more objects.

Inside the lookup (printf, per call): about 330 straight-line instructions (a 456-byte frame, spills, bounds
checks of the inlined walk), about 65 per object visited (Bloom word, bucket, chain), about 55 for the candidate
check, and `hashed_string` 156 (50 fixed, 58 per whole 8-byte word with the bytes extracted by shifts, 9 per tail
byte).

## 4. The cut, and what is left

See section 5 for the measured cut (the name hash). Ranked follow-ups (each a loader-local change, sized from the
trace above):

1. The lookup's straight-line path (~330 per call, ~40k per gzip start): split `quick_target` so the walk over the
   scope does not carry the frame of the reference decoding (the version want, the unique registry, the result
   construction); target under 150 per call.
2. The per-object views (40k per start, a fixed cost of every program): `Object::new`, `Dynamic::once`,
   `GnuHash::symbol_count`, `versym_versions`, `fill_wants`: each object's tables are read up to three times.
3. Mapping (`open_start`, `image_spans`, `image_view`: 18.7k): image span classification runs per segment twice.

## 5. The cut: the name hash (D-27.115)

`hashed_string` (156 instructions per lookup, section 3) now hashes eight bytes per step: the word's first NUL from
the zero-byte mask, the bytes before it moved to the word's top and summed in 16-bit then 32-bit lanes (no lane
carries), the hash advanced by `33^n`. Byte by byte only within eight bytes of the string table's end.

Base (next dc4cb6ded) against the change, release products, the Haswell build host, the distribution's programs
through each loader with `--library-path` (the same invocation form for both; libniji's `libc.so.6` and
`libm.so.6`, the other libraries the system's), ASLR on, user instructions / page faults, median of 9:

| program | no locale variables | `LANG=en_US.UTF-8` |
|---|---|---|
| gzip | 214,296 / 80 -> 207,829 / 79 (-3.0%) | 214,591 / 81 -> 208,122 / 81 (-3.0%) |
| printf | 203,299 / 81 -> 197,059 / 82 (-3.1%) | 293,263 / 100 -> 287,034 / 101 (-2.1%) |
| gawk (gmp, mpfr, readline) | 1,925,668 / 177 -> 1,856,047 / 181 (-3.6%) | 2,050,817 / 205 -> 1,979,119 / 203 (-3.5%) |
| bash | 602,896 / 123 -> 585,842 / 121 (-2.8%) | 688,410 / 143 -> 671,363 / 142 (-2.5%) |
| ls | 538,055 / 119 -> 520,997 / 122 (-3.2%) | 628,692 / 143 -> 611,498 / 138 (-2.7%) |
| true | 182,356 / 81 -> 177,046 / 83 (-2.9%) | 272,319 / 101 -> 267,009 / 101 (-1.95%) |

Instructions fall on every row; page faults move by -5 to +4 with no direction (the loader has no traced layout yet).
The distribution's gawk, unlike the kit's, needs gmp, mpfr and readline: its loader cost is twice the reference's
whole start (959k), the case where the per-lookup and per-object costs of section 3 multiply.

Measurement note: `LD_LIBRARY_PATH` set around `perf` makes `perf` itself load libniji's `libc.so.6` under the host
loader, which stops with the host loader's assertion; the measured program never runs. Pass the directory to the
measured process only (`--library-path`).
