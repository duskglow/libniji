# Differences from glibc

libniji implements the contract in `glibc-functional-spec.md`. Where the reference library
(glibc 2.39 as installed on Ubuntu 24.04, x86_64) behaves differently, and the difference is
deliberate, it is listed here with the decision that records it in `implementation-plan.md`.
Differential tests (`crates/core/tests/*_products.rs`) compare libniji with the reference library
line by line and list each of these cases; a test fails if a listed difference disappears, so
this list stays true.

Deliberate differences of scope (features not yet implemented) are in the plan's phase
Delivered blocks, not here.

## Behaviour

| Area | libniji | glibc 2.39 | Decision | Clauses |
|---|---|---|---|---|
@rows behaviour: area libniji glibc decision clauses

## Deliberate user-facing incompatibilities

Behaviour libniji changes on purpose that a user could notice (owner, 2026-10-23). Each row names its way back to the
reference behaviour (a compat flag in `compat-flags.md`).

| Area | libniji | glibc 2.39 | Decision | Clauses |
|---|---|---|---|---|
@rows user-facing: area libniji glibc decision clauses

## Mathematics (`libm`, spec §10)

Accuracy principle (owner rulings #2760, #2761, 2026-11-05): a change in accuracy is a difference from glibc, so every
family that returns correctly rounded results is a row below. When libniji is reasonably close to glibc's speed,
accuracy wins; a family whose correctly rounded fast tier stays above about 2x the reference in time may move to a
documented ulp bound (x87 `long double` is judged in cycles), and that move updates the family's row in the same
change. No row has a compatibility option (owner 2026-11-05): a switch back to the reference's less accurate results
for a marginal speed gain is not offered. This is the recorded reason not to take a `COMPAT-N` id for these rows.

Differences of behaviour, recorded in `crates/products/tests/math/exact_products.rs` (the differential test
of every exact and correctly rounded function, all formats, `spec/behaviour/libm-exact.md`):

| Case | libniji | glibc 2.39 | Decision (clause) |
|---|---|---|---|
@rows libm-exact: case libniji glibc decision

The elementary functions of `float` and `double` (milestone 2), recorded in
`crates/products/tests/math/elem_products.rs` (special and boundary operands in every rounding direction,
`spec/behaviour/libm-elem.md`; every line where the two differ is checked against the oracle):

| Case | libniji | glibc 2.39 | Decision (clause) |
|---|---|---|---|
@rows libm-elem: case libniji glibc decision

The elementary functions of `long double` (milestone 5a), recorded in
`crates/products/tests/math/elem_ld_products.rs` (special, boundary and random operands in every
rounding direction, `spec/behaviour/libm-elem-ld.md`; every differing line checked against the
oracle):

| Case | libniji | glibc 2.39 | Decision (clause) |
|---|---|---|---|
@rows libm-elem-ld: case libniji glibc decision

The special functions of `float` and `double` (milestone 3), recorded in
`crates/products/tests/math/special_products.rs` (`spec/behaviour/libm-special.md`; every differing line
checked against the oracle):

| Case | libniji | glibc 2.39 | Decision (clause) |
|---|---|---|---|
@rows libm-special: case libniji glibc decision

The special functions of `long double` (milestone 5b), recorded in
`crates/products/tests/math/special_ld_products.rs` (special, boundary and random operands in every
rounding direction, `spec/behaviour/libm-special-ld.md`; every differing line checked against
the oracle):

| Case | libniji | glibc 2.39 | Decision (clause) |
|---|---|---|---|
@rows libm-special-ld: case libniji glibc decision

Measured agreement of the reference with libniji's correctly rounded results (round to nearest, black-box probe
`libm-slow-path-cause-agree`, handoff/libm-slow-path-cause/report.md section 2; `double` unless a name ends in `f`):

* `exp`, `log`, `exp10`: differ on 0.01-0.1% of inputs, largest difference 1 ulp.
* `sin`, `tan`, `atan`, `asin`, `atan2`: differ on 0.03-0.25% of inputs, largest difference 1 ulp.
* `hypot`: differ on 0.1-0.6% of inputs, largest difference 1 ulp.
* `expm1`, `log1p`: differ on 1.5-6.8% of inputs, largest difference 1 ulp.
* `sinf`, `asinf`, `atanf`: differ on 0.8-7.3% of inputs, largest difference 1 ulp.
* `erf`, `erff`: differ on 2-10% of inputs, largest difference 1 ulp.
* `tanh`: differ on 5-22% of inputs, largest difference 2 ulp.
* `sinh`: differ on 21-26% of inputs, largest difference 2 ulp.
* `lgamma`, `lgammaf`: differ on 29-32% of inputs, largest difference 4 ulp.
* `tgamma`: differ on 33-47% of inputs, largest difference 4 ulp.
* `cbrt`: differ on 46-54% of inputs, largest difference 3 ulp.
* `j0`: differ on 28-54% of inputs, largest difference 791 ulp (near a zero).

The functions of `_Float128` (elementary and special; measurements in the accuracy notes below):

| Case | libniji | glibc 2.39 | Decision (clause) |
|---|---|---|---|
@rows libm-float128: case libniji glibc decision

The complex functions of `float` and `double` (milestone 4a), recorded in
`crates/products/tests/math/complex_products.rs` (special and boundary parts in every rounding
direction and a random sample, `spec/behaviour/libm-complex.md`; every differing line checked
against the oracle):

| Case | libniji | glibc 2.39 | Decision (clause) |
|---|---|---|---|
@rows libm-complex: case libniji glibc decision

Accuracy (D-10.3): per function and format, the fraction of results bit-identical to glibc's
and, against the test oracle (`crates/mathtools`), how many results of each side are correctly
rounded; `cargo xtask mathcmp FUNC FMT --niji`. Each milestone measures the functions it
implements; for the special functions and the wider formats still to come, glibc's own
accuracy against the oracle is the baseline. The full table is
[`libm-accuracy.tsv`](libm-accuracy.tsv) (two machines, 2026-10-04 and 2026-10-05):

* **Milestone-1 functions** (19 functions × 4 formats, every rounding direction where it
  matters, 100,000 random records per run, 30,000 for `_Float128`; 11.0 million records):
  bit-identical to glibc in every record, and every `sqrt` and `fma` result correctly rounded
  on both sides. Flags were identical as well. The exhaustive binary32 `sqrt` sweep (all 2^32 inputs, 6.5 minutes on 16 vCPUs) is bit-identical too.
* **Milestone-2 elementary functions** (`float` and `double`; `hypot` in every format): every
  libniji result in every run is correctly rounded, so every mismatch with glibc is a glibc
  result that is not.
  * binary32, exhaustive (all 2^32 inputs) in round-to-nearest for the 21 unary functions:
    bit-identical to glibc from 85.6% (`asinh`: 620 million glibc results off, up to 1.78 ulp),
    89.4% (`cbrt`) and 94.3% (`acosh`), 97–99% (`tanh`, `tan`, `sinh`, `atanh`, `log10`,
    `sin`, `cos`), to 99.5–100% for the rest (`exp`, `exp2`, `exp10`: 170,000 differences each). Downward,
    exhaustive for `exp2`, `exp10`, `expm1`, `log2`, `log10`, and every directed mode on
    1,000,000 random operands per function: 37–100% identical (mean 83%), because glibc often
    returns the round-to-nearest result there. `pow`, `atan2`, `hypot`: 100,000 random operands
    per mode; `hypot` identical in every one.
  * binary64, 100,000 random operands per function and mode: round-to-nearest 99.1–100%
    identical except `cbrt` (45.1%), `asinh` (85.2%), `tanh`, `acosh`, `sinh`, `atanh`
    (91.5–95.9%); the directed modes 24–100% (`cbrt`, `sin`, `cos`, `tan`, `atan`, `atan2`,
    `tanh`, `asinh` below 51% in some mode).
  * `hypot` of `long double` and `_Float128`: 99.1–99.99% identical, the differences glibc's.
  * Flags: identical results with different flags are glibc's inexact omissions for tiny
    arguments (for example 1.9 billion binary32 `sin` and `cos` inputs; see the table above).
* **Milestone-5a `long double` elementary functions** (20,000 random operands per function in
  round-to-nearest and 5,000 per directed mode; an earlier machine, 2026-10-05): every classified libniji
  result is correctly rounded, so every mismatch is glibc's (none where both are wrong). Round to
  nearest: bit-identical to glibc from 73.5% (`log10l`), 79.0% (`asinhl`), 85.6–86.2% (`log1pl`,
  `expm1l`, `tanhl`), 89.2–94.1% (`logl`, `sinhl`, `cbrtl`, `acoshl`, `tanl`, `atanhl`) to
  98.0–99.9% for the rest (`asinl` 99.9%, `powl` 99.5%); glibc's largest error 2.5 ulp. The
  directed modes: 4.3% (`asinhl` toward zero) to 99.6% (`atanl`), glibc's largest error 4.5 ulp.
  Up to about 10% of a directed-mode sample (operands anywhere in the format whose deviation from a
  representable value lies beyond the oracle's 4,096 bits) is undetermined; the differential
  test decides those cases on its special operands.
* **Milestone-5b `long double` special functions** (5,000 random operands per function and mode;
  an earlier machine, 2026-10-05): every classified libniji result is correctly rounded, so every mismatch
  is glibc's. Round to nearest: bit-identical to glibc 99.0% (`erfcl`), 96.3% (`erfl`), 81.5%
  (`tgammal`), 76.8% and 74.1% (`y1l`, `y0l`), 68.0% and 66.1% (`j1l`, `j0l`), 65.7%
  (`lgammal`); glibc's largest error 24 ulp (`j1l`), 20 ulp (`y0l`). The directed modes: 18.6%
  (`j0l` toward zero) to 97.1% (`erfcl` downward), glibc's largest error 311 ulp (`y0l`
  downward), 103 ulp (`j1l`). Up to 10.5% of a directed-mode sample (tiny arguments of `erfcl`,
  `j0l`, `j1l`) is undetermined by the oracle at its default precision; `special_cr.rs` and the
  differential test decide those cases at up to 65,536 bits.
* **Milestone-5 `_Float128` special functions** (`erf`, `erfc`, `tgamma`, `lgamma`, `j0`, `j1`, `y0`, `y1`;
  1,000 random operands per function and mode, 2026-11-04): every classified libniji result correctly
  rounded in every mode (libniji max 0.500 ulp in round-to-nearest, 1.000 in the directed modes).
  glibc bit-identical in round-to-nearest from 66.1% (`lgamma`) to 99.1% (`erfc`), up to 4.9 ulp
  (`y0`) there and 34.4 ulp (`y1`, toward zero) in the directed modes. `cosh` of `_Float128` is now
  measured at 1.000 ulp in mode U (the 2.000 before was the reference, see the table header). For
  tiny operands libniji raises inexact with a result of exactly 1 (`cosh`) where glibc raises nothing
  (D-10.14). The undetermined records in the directed modes are operands the oracle cannot decide.
* **Milestone-4a complex functions** (`float` and `double`, 2,000 random operands per function
  and format in round-to-nearest, a quarter anywhere in the finite range, `cpow`'s exponent
  within 2^±4; `complex_products.rs`, 2026-10-05): every libniji part correctly rounded, so
  every mismatch is glibc's. Both parts bit-identical to glibc: `clog` 96.3% (`double`) and
  78.4% (`float`), the inverse functions 61–79%, `cexp`, `csin`, `ccos`, `csinh`, `ccosh`,
  `ctan`, `ctanh`, `csqrt` 54–76%, `clog10` 47–53%, `cpow` 11% and 23%. The grid of special
  and boundary parts in every direction is checked line by line (no libniji error).


The vector variants (`libmvec.so.1`, `libmvec.a`), recorded in `crates/products/tests/runtime/libmvec_products.rs`:

| Case | libniji | glibc 2.39 | Decision (clause) |
|---|---|---|---|
@rows libmvec: case libniji glibc decision

## Character sets (`iconv`, non-UTF-8 locales)

Charsets other than the Unicode ones, ASCII and ISO-8859-1 are read from the installed
charmaps (`/usr/share/i18n/charmaps`), where glibc uses its own conversion modules. Where the
two disagree, libniji follows the charmap (D-6.8, D-6.9).

Coverage is partial, and that is a gap of scope, not a deliberate difference: in `snapshot-2026-11-21.3`,
`iconv -l` lists 294 names (the reference lists 1180), `/usr/bin/iconv` is libniji's own, and of 81 checks of
name spellings through `iconv_open` and `/usr/bin/iconv`, 79 open or refuse as the reference does. Not open yet:
`WINDOWS-1252` and `WINDOWS-1251` (`CP1252` and `CP1251` open), EUC-CN, UHC and the ISO-2022 family (see the
stateful row below); BIG5, BIG5-HKSCS, EUC-JP, Shift_JIS, CP932, GB2312, GBK, GB18030 and EUC-KR open
([issue #6](https://github.com/duskglow/libniji/issues/6), [release notes](RELEASE-NOTES.md)). The rows below are
the deliberate differences:

| Case | libniji | glibc 2.39 | Clauses |
|---|---|---|---|
@rows iconv: case libniji glibc clauses

## Utilities (spec §31)

The commands of `libc-bin`, `libc-dev-bin` and `locales` (`plan/utilities.md`; owner's approval 2026-11-14). The
reference column is the black-box record `spec/behaviour/utilities.glibc.txt` (probe cases named).

| Area | libniji | glibc 2.39 | Decision | Clauses |
|---|---|---|---|---|
@rows utilities: area libniji glibc decision clauses

## Candidates for cleanup

Historical glibc behaviours that libniji matches today, recorded by the owner (2026-10-02) for the
post-release pass: each could become a cleaner, consistent behaviour (and then a difference in the
table above).

| Behaviour | What libniji does now (as glibc) | Decision | Clauses |
|---|---|---|---|
@rows cleanup: behaviour now decision clauses

Also recorded as candidates in the decision rows: `getopt`'s letter fallback searching the raw
option string (D-1.6), and `printf_size` never scaling negative values and dropping the sign of a
negative NaN (D-12.8).
