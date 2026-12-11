# attr_probe: every column read from the declaration, but pure's `bp` (ATTR-PROBE-DRIFT, -WUR, -WUR-2, -WUR-3, -DECL-ALL) handoff

**State:** branch task/attr-probe-decl-all-2 (task/attr-probe-decl-all plus review R1's text fix: D-X.116, D-X.234,
the s19 comment and attr_probe.py's docstring name `bp` and the (F)(..) forms), head `git log -1` on the branch;
its gate ran on keke:~/w/r3. The earlier run's role shiki:~/w/sh4; job scripts and
outputs in shiki `~/work/ATTR-PROBE-DECL-ALL/` (measure-2/: the step-1 variants per configuration, compare.py's
input; cost-*/: the column test's probe CPU; check6/: check in all six configurations). Decisions D-X.234 (pure,
const), D-X.237 (wur, deprecated, the ob line), D-X.241 (format, noreturn, malloc, alloc_size; the table test).

## Decisions in force
* Every column is read from the declaration alone, in units built with `DECL_FLAGS` (-fno-builtin), but one input:
  the pure column's `bp` keeps builtins on (a pure F that is a const builtin is written const). `DECL_KINDS`
  (r, e, f, g, h, nr, nz, nv, ma, as) share one unit with no redeclaration; p/pd/ct (pure unit), n/rn (nonnull),
  s/fa (sentinel, format_arg) have theirs. Every test but rn, s, fa and ob calls `(F)(..)`. Only `ob` (the program's
  own build, F(..) with literal arguments) and `bp` (is F a const builtin?) keep builtins on; no column reads ob.
* `check` judges each declaration-only line on the signal it measures (`MEASURES` for n/rn, `SIGNALS` for the rest);
  ob on every DECIDED signal. `SENTINEL_FORMAT` and `BUILTIN_SIZE` are gone (the measure made them unnecessary).
* `table` compiles only the tests of the columns it writes (`COLUMN_KINDS` covers all ten); one gnu corpus
  (`fortify_off`) serves the nonnull and wur _FORTIFY_SOURCE-off reruns. The s19 test `diagattrs_table_is_the_probes`
  runs a full `table` and requires the committed table byte for byte.

## Step-1 measure (GCC 13.3; variants V0 old unit with builtins and bp, V1 no bp, V2 -fno-builtin with F(..), V3 (F)(..))
* V0 reproduces the committed table (0 cells). bp's redeclaration moved nothing (V0 = V1).
* base, gnu, fortify2: format loses fprintf fscanf printf scanf sprintf sscanf strftime vfprintf vprintf vsprintf
  (V1 -> V2: builtin knowledge); alloca loses malloc, alloc_size (V2 -> V3: its macro is the builtin; libniji's
  alloca.h has the same macro). noreturn unchanged. strdup/strndup: no alloc_size in any variant without builtins.
* default: the F(..) variants do not build (implicit declarations under -Werror); V3 does, and differs from base only
  where default does not declare F. c++, c++-fortify3: 2829 of 2837 functions' moved test lines do not build in any
  variant (the corpus's C forms); the 8 that do move as in base. Outside base only n/rn are checked, by design.

## Cost (shiki, CPU user+sys; wall)
* column test's probe: before (old probe, 4 columns) 162.0 s (144.9 s); after, same 4 columns 127.8 s (90.6 s);
  after, all 10 columns (the test now) 144.4 s (93.1 s). keke's earlier 245.7 s is another host.

## Checked, not to redo
* check on the final probe: base 24078 tests, gnu, default, fortify2, c++, c++-fortify3 all 0 differ.
* The full table run writes the committed table byte for byte (only the 12 measured cells changed).

## Open
* None from this story. The printf family and strftime now carry no format attribute (as the reference's
  declarations): a -fno-builtin build gets no format warnings for them, as with the reference.
* Review R1's notes left for follow-ups (not this story): keep or drop `bp` (a one-line decision either way; the
  step-1 measure saw V0 = V1); an `ob` variant with an unknown `char *` format would restore check's builtins-on view
  of non-literal formats; a plant on an `h`-derived format (vsnprintf) would prove the `h` path.
