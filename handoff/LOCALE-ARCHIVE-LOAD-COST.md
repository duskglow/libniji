# LOCALE-ARCHIVE-LOAD-COST: handoff (leg 1, refresh at a clean boundary)

Branch task/locale-archive-load-cost, base origin/next 3c03c210b. Role mei:role s2. Scripts and data on mei in
$HOME-relative work/locale-archive-load-cost/ (p.c probe, mk.sh layouts, inner.sh + run.sh table, summ.py, incl.py call tree,
p2.c dlvsym split; layouts/ r1 r5 r20 dir; base-niji/ = target/niji built at the base, with its own ld.so).

## Scope in force (COORDINATOR NOTE 13:48Z, answer to challenge #9314)
1. FIRST: the compat-ctype lookup. publish_global (crates/boundary/src/locale.rs) calls compat_ctype_objects(),
   six niji_dl_sym(RTLD_DEFAULT, "__ctype_*", "GLIBC_2.2.5") on the first setlocale that changes LC_CTYPE.
   Direction: do NOT make dlsym generally cheaper. The loader notes, while it applies relocations at start (and at
   dlopen if that matters on merit), whether a COPY of the six objects exists; publish_global reads the note. D-5.13
   behaviour must stay identical: probe a program that copy-relocates __ctype_b (non-PIE, `.symver` to
   __ctype_b@GLIBC_2.2.5) and one that does not, static and dynamic. Update D-5.13 if its text names the mechanism.
2. THEN, if budget remains: the archive-specific per-category work (below).

## Measured (before; mei, median of 3, user+mount ns, archive + C.utf8 dir; $HOME-relative logs/locale-archive-load-cost-before2.log)
setlocale(LC_ALL,"en_US.UTF-8"), instr / faults / syscalls / RSS kB / VSZ kB:
| layout | glibc | libniji |
|---|---|---|
| archive, 1 locale | 22764 / 13 / 11 / 2036 / 5672 | 121997 / 47 / (probe bug, see below) / 2892 / 15316 |
| archive, 5 | 22764 / 13 / 11 / 2056 / 8564 | 122032 / 47 / - / 2972 / 18208 |
| archive, 20 | 22764 / 13 / 11 / 2052 / 32344 | 122223 / 47 / - / 2972 / 41988 |
| per-directory | 336083 / 29 / 81 | 214100 / 59 / - |
| C.UTF-8 (glibc: C.utf8 dir; libniji built in) | 174163 / 26 / 84 | 82103 / 34 / - |
Tools (whole process, instr / faults / syscalls; LANG=en_US.UTF-8 vs LANG=C), archive 1: ls -l glibc 638k/109/158 vs
428k/96/126; libniji 1057k/225/204 vs 786k/173/164. sort glibc 9.78M/222/117 vs 1.92M/213/113; libniji 4.00M/311/140
vs 2.21M/267/127. Nothing scales with the number of archived locales (both map the whole file).
Probe bug: libniji syscall column read 0 (strace inherited LD_LIBRARY_PATH); fixed in inner.sh (`strace -E`), rerun.
Split (p2.c, host archive): the six dlvsym-equivalent lookups cost libniji 64038 instr / 19 faults (glibc's dlvsym of
the same six: 6094 / 1); the setlocale after them 69961 / 21. gdb trace (incl.py on wl_trace --list, cold.c
cold_setlocale_enUS, --skip 1): loader entered 6x, object views built once (symbol_count 11.9k, image_view 10.6k,
versym_versions 6.7k, own_object 5.6k); intern_locked 23.8k; replace 18k; find_named x12 ~10.7k; name-table scan
(archive::lookup) ~1.3k.

## Done (commit on this branch, WIP)
- find_cached: once the archive record is settled for the name (found, codeset matching), later categories come
  straight from the record (Looked::settled_category); anything else takes the unchanged search. Test:
  locale_data find_cached_answers_every_category_as_find extended with a damaged LC_TIME slot (must fall through to
  the directory, both orders). Job locale-archive-load-cost-t1: that test + core lib locale tests ok, so built.
  Quick count (host archive): 122.0k -> 119.8k instr, faults 47 -> 47. NOT yet: plants, gate, xtask test, fullprof,
  layout-bins diff, the median-of-3 table with base-niji run through its own ld.so.

## Archive leads for step 2
- crates/locale/src/archive.rs (our localedef, D-31.25) already has name_hash and the slot placement (slot_at):
  the reader could probe by hash (1-3 slots) instead of scanning 907 slots (3 pages, ~1.3k instr); keep the scan as
  the fallback when the probe misses, so a damaged hash cannot hide a name (no loss of safety).
- find_named x12 / intern / replace dominate the rest; faults: 13 above builtin C.UTF-8.

## Exact next step
Read the loader's relocation pass (niji_ld reloc pass1, COPY handling) and how libc reads loader state
(LOADER_DLSYM in crates/boundary/src/posix/s27_dynlink); design the note; probe old-binary COPY vs none.
Plants file to add: settled-category plant `lit:let Some((Some(record), Some(true))) = self.record else { return None };
==> let Some((Some(record), _)) = self.record else { return None };` needs a codeset-mismatch archive case first.
