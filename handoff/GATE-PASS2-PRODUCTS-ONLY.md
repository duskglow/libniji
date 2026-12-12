# GATE-PASS2-PRODUCTS-ONLY: products-table tests run in pass 1 only (D-X.259)

Branch `task/gate-pass2-products-only`; head: see the report json. Role keke n2.

## What changed

- `xtask/src/products_table.rs` (new): `MARK = "_products_table"` and static check `products-table`, a token scan of
  every test source. (1) A test named `*_products_table` may call only the table helpers of
  `crates/boundary/tests/products/mod.rs` (archived, compat_only, dynsym_line, exported, exported_at, loader_owned,
  math_compat, math_exported, math_family, resolv_only), as `products::h(` or imported, plus `assert*!`/`format!` and
  string methods. Anything else (an in-process call, `Command`, `conformance`, `compat_versioned`) fails. (2) A test of
  an `sNN_*_symbols.rs` file whose calls are all of that kind must carry the mark, so new ones are marked by the check
  and nobody keeps a list. (3) Each table helper, through every function of the module it calls, may start only
  `readelf`/`nm` (literal `Command::new` argument), and none may reach `crate::`/`super::`.
- `nextest::products_table_term()` = `test(/_products_table$/)`. It is added to `pass1_filter` (cargo xtask test's
  second pass) and to the new `pass2_filter` (affected's native pass, which replaces `later_shards_filter`). The first
  pass and the interposed suite are unchanged.
- `s10_math_symbols.rs`: 156 tests renamed `<name>_products_table` (the scan found 156; the audit counted 153). The
  stubs coverage check (`contains(id)`) and trace (`fam_`/`sym_` prefixes) still credit them. No other symbols file has
  a table-only test: s15/s22/s27's helper calls sit in mixed tests, which stay in pass 2.
- Records: D-X.161 amended (pass 2 sets `MALLOC_PERTURB_`, which children of environment-keeping harnesses inherit,
  D-X.137); D-X.259 new (amends D-X.161). The view `plan/07-decisions/x-implementation-decisions.md` is untouched
  (train-owned).

## Test-set proof

- Pass 1: the same set. The renamed file's test names, with the suffix stripped, equal the base's names (diff empty over
  the file's 202 `fn name()` items). No other file changed tests.
- Pass 2 drops exactly the 156 marked tests, all in niji-boundary::s10_math_symbols:
  - `fam_<base>_products_table` for: canonicalize ceil copysign csqrt dadd ddiv dfma dmul drem dsqrt dsub f32add
    f32div f32fma f32mul f32sqrt f32sub f32xadd f32xdiv f32xfma f32xmul f32xsqrt f32xsub f64add f64div f64fma f64mul
    f64sqrt f64sub f64xadd f64xdiv f64xfma f64xmul f64xsqrt f64xsub fabs fadd fdim fdiv feclearexcept fedisableexcept
    feenableexcept fegetenv fegetexcept fegetexceptflag fegetmode fegetround feholdexcept feraiseexcept fesetenv
    fesetexcept fesetexceptflag fesetmode fesetround fetestexcept fetestexceptflag feupdateenv ffma finite floor fma
    fmax fmaximum fmaximum_mag fmaximum_mag_num fmaximum_num fmaxmag fmin fminimum fminimum_mag fminimum_mag_num
    fminimum_num fminmag fmod fmul frexp fromfp fromfpx fsqrt fsub getpayload ilogb isinf isnan ldexp lgamma_r
    lgammaf128_r lgammaf32_r lgammaf32x_r lgammaf64_r lgammaf64x_r lgammaf_r lgammal_r llogb llrint llround logb lrint
    lround modf nan nearbyint nextafter nextdown nexttoward nextup remainder remquo rint round roundeven scalb scalbln
    scalbn setpayload setpayloadsig significand sqrt totalorder totalordermag trunc ufromfp ufromfpx (123)
  - `sym_<name>_products_table` for: __finite{,f,f128,l} __fpclassify{,f,f128,l} __iscanonicall __iseqsig{,f128,f,l}
    __isinf{,f128,f,l} __isnan{,f128,f,l} __issignaling{,f128,f,l} __signbit{,f,f128,l}
    __sqrt{,f128,f,l}_finite (33)
- Pass 2 test-s: before, the audit measured 1289 test-s on these tests in CI (plus 57 for the other 27). After, on this
  gate (keke): pass 2 ran 27 tests, 337 skipped (181 pending + 156 marked), 46.9 test-s, Summary 14.8 s wall. Pass 1
  ran all 183 tests (755 s wall); the 156 marked ones took 2869 test-s there, which pass 2 no longer repeats.

## Plants

`handoff/GATE-PASS2-PRODUCTS-ONLY-plants.txt`, 6 plants: a marked test that spawns a child (the brief's bar), a marked
test with an in-process call, a table-only test left unmarked, a helper that starts `cc`, and the term dropped from
each of the two pass-2 filters.

## Open / next

- The interposed suite still runs marked tests in its targets (s03_memory_symbols has none today). Dropping them there
  too is a one-line follow-up if wanted.
- GATE-HALF-REPEATED-TESTS F3 (the conformance step without MALLOC_PERTURB_) is untouched.
- Do not redo the scan by hand: `cargo test -p xtask --bin xtask products_table` lists any test to mark.
