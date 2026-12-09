# BENCH-COMPARE-LIBC: libniji libc.so.6 column in `bench --compare`

Branch `task/bench-compare-libc`; head: see the hand-back. Decision D-X.206.

## What changed
- `Build::NijiDynamic` (xtask/src/bench.rs): each bench is also built against libniji's `libc.so.6`: PIE, driver-style
  start files (niji crt1/crti/crtn + the compiler's crtbeginS/crtendS for `__dso_handle`), libniji's
  `ld-linux-x86-64.so.2` as interpreter, libc named BY PATH (`target/niji/bench/libc-by-path.so`, made by
  `native_examples::libc_by_path`).
- Why by path: the loader takes the `libc.so.6` soname from its installed prefix only (D-27.16, differences row
  "libc.so.6, libm.so.6, the placeholder libraries..."), never DT_RPATH/DT_RUNPATH (probed: both fail); LD_LIBRARY_PATH
  works but cbench_opt's cold rows re-exec with a fixed 3-variable environment, so it does not reach them.
- Table: `libniji (dynamic)` and `Ratio (dynamic)` (over glibc dynamic) columns; with `--counters` also
  `instr/op libniji (dynamic)` and `instr ratio (dynamic)`. `<bench>.compare.tsv` appends `niji_dyn_median/min/max`,
  `niji_dyn_ratio`; `measure.tsv` fills `niji_dyn_ratio` (was `n/a_no_ldso`), schema unchanged (47 columns).
- Left empty, reason printed: `cbench_libm` (libm.so.6 needs libc.so.6 by soname); a `--no-build` tree whose recorded
  interpreter is missing (staged tree unpacked on a timing host: the PT_INTERP path is absolute).

## Results (handoff/BENCH-COMPARE-LIBC-table.md; build host, so ns are indicative, instructions deterministic)
128 rows with a dynamic ratio (cbench_opt 113, cbench_stdio 6, cbench_time 9; cbench_libm empty by design).
Worse than glibc (dynamic) by more than 10% in time, libniji dynamic: 20 rows, all cbench_opt, and every one is also
over 10% in the static column, so none is new to the dynamic build: strcmp_late_256 1.18; wordexp_tilde_var 1.61,
wordexp_arith 1.44, wordexp_quoted 1.84, wordexp_split_var 1.28, wordexp_param_forms 1.35; gettext_language_alternating
1.24, gettext_language_steady 1.28; first/second rows: first_strcmp 1.30, second_strcmp 1.38, first_setlocale_en_US
1.83, second_setlocale_en_US 1.56, first_strcoll 33.65, first_localtime_r_new_york 1.53, first_strftime_c 2.49,
first_mktime_new_york 1.57, first_wordexp 3.68, second_wordexp 1.61, first_bindtextdomain_gettext 1.13,
second_bindtextdomain_gettext 1.57.
By instructions (dynamic pair) worse by more than 10%: wordexp_tilde_var 1.31, wordexp_quoted 1.44, wordexp_param_forms
1.11, gettext_found 1.15, gettext_language_alternating 1.12, gettext_language_steady 1.68.
Start-up: cold_exec_empty 1.07, cold_exec_once 0.97 (dynamic over glibc dynamic, ns, noisy).

## Open / next
- Timing-host runs leave the dynamic column empty (absolute interpreter path in a staged tree). Next step if wanted:
  `bench --stage` relinks or rewrites PT_INTERP (pass2::patch_interp) for a destination path given at stage time.
- An installed libniji (loader prefix holding libc.so.6) would let the libm bench and a by-soname link run; not here.
- Do not retry RUNPATH or LD_LIBRARY_PATH (see above).
