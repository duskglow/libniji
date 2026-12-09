# LOCALE-SMALL-PARITY (spin-up items #212, #251, #259)

Branch `task/locale-small-parity`. This change touches records and docs only; no code changed.

## Decisions in force
* **#212 `__ctype32_*` for C.UTF-8: not built** (D-5.13, extended). On the 2.39 reference, under `C.UTF-8` the
  `__ctype32_*` pointers move to that locale's own tables. Entries 0..255 hash the same as en_US.UTF-8's
  (`__ctype32_b[0xe9]` = 0x08c6, `toupper32[0xe9]` = 0xc9). libniji's built-in `C.UTF-8` keeps the "C" tables, as the
  record says. Nothing uses them: a `readelf --dyn-syms` survey of a trixie root (mmdebstrap `standard` plus 23 large
  packages: 642 packages, 2349 ELF objects, libc excluded) finds no reference to any of the six names, either as an
  undefined symbol or as a COPY definition. The survey finds the three COPY definitions of a test program built to bind
  them. Corrected: the D-5.13 difference row said the reference's C.UTF-8 32-bit entries 128-255 "have no class and map
  to themselves"; the probe shows they are classified and case-mapped (spec/behaviour/ctype-objects.md already said so).
* **#251/#259 `/etc/locale.alias`: kept comments-only** (D-31.37, extended with the evidence).
  * Mechanism: on the reference, setlocale reads `/usr/share/locale/locale.alias`. I bind-mounted a test file over it
    (9 cases: any letter case, a tab or a trailing comment, a target that is not compiled, a suffixed alias). libniji
    gives the same answer in all 9.
  * Content: in a trixie root where locale-gen built only en_US.UTF-8, the reference accepts no alias name among 1184
    candidates. The candidates are X.Org's `locale.alias` first column, not the reference's file, which was not read.
    With all SUPPORTED entries built, `locale -a` lists 45 names that are not language_territory names.
  * Result: the list only matters where an administrator builds the aliased locales, and a line they add works.

## Open question (RULING NEEDED, carried over from UTIL-LOCALE-GEN)
Should libniji ship alias data derived by probing (about 45 names, all inert until their targets are built)?
Recommendation: no. Keep comments-only.

## Not to redo
The probes and survey scripts are in keke:~/scratch/LOCALE-SMALL-PARITY/probe (c32.c, alias.c, alias-mech.sh,
alias-root.sh, survey.sh, niji.sh). The trixie root is keke:~/scratch/LOCALE-SMALL-PARITY/root (tar: trixie.tar).

## Next step
None, if the gate is green.
