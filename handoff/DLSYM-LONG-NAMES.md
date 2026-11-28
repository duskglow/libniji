# DLSYM-LONG-NAMES handoff (issue #29)

Branch `task/dlsym-long-names`, code head 76eea519a (this note and the report are committed on top). Role mei:~/w/s1.

## What changed
- `crates/boundary/src/ld/io.rs` `c_string`: the 4096-byte cap (`ARG_MAX_READ`) is gone. It was the cause of
  #29: dlsym/dlvsym names and versions, dlopen file names, env entries (LD_LIBRARY_PATH, LD_PRELOAD), ld.so
  arguments and AT_EXECFN all went through it, so a longer dlsym name was cut and looked up as a different name.
- `crates/boundary/src/dlerr.rs`: the dlerror record grows to fit the text. The header is now pending, size and
  old-record words; the text starts at offset 24. The first record is still 8 KiB. The replaced record stays mapped
  until the next `dlerror` call or thread exit, because its text may already have been returned. If the larger
  mmap fails, the text is cut and still set.
- `crates/boundary/src/ld/dlopen/dlsym.rs` `object_name`: argv[0] and the object paths are no longer copied into
  a PATH_MAX buffer, so an argv[0] longer than 4095 bytes is named whole.
- Test `crates/ld/tests/dlsym.rs::s27_1_c_3_dlsym_long_names_any_length`; decision D-27.99 (amends D-27.37
  item 4); release note fragment; plants `handoff/DLSYM-LONG-NAMES-plants.txt`.

## Probe (black box, mei, stock 2.39 against libniji; scripts in ~/work/DLSYM-LONG-NAMES on mei)
Names of 4096, 5000, 20000 and 1 MiB bytes, tested through dlsym, the PLT (lazy and LD_BIND_NOW), -z now and a
data relocation, plus a 5000-byte dlvsym version and a 6053-byte LD_LIBRARY_PATH: all found on both. dlerror
lengths for a missing 20000-byte name and a missing 9000-byte version: 20067 and 9080 on both (libniji before
the change: 8183, cut).

## Open
- dlopen of a name longer than PATH_MAX: stock's text ends `File name too long`, libniji's ends `No such file or
  directory`. Both refuse the name. libniji's search reports FILE_MISSING whatever the open errno was. A small
  follow-up could carry ENAMETOOLONG from an overflowing candidate, but stock's rule for which errno it reports
  across several candidates needs probes first. Not changed here.
- The libgccjit run used a trixie root from the local mirror (`jit/jitroot.sh`, a variant of
  `pkgsrc_root.sh` that copies the libniji products in). The tests ran under libniji's ld.so with
  `--library-path`, not as an installed system flavour.

## Jobs on 76eea519a (mei)
- dlsym-long-names-gate: affected ok. dlsym-long-names-plants: 4 of 4 caught (record-not-grown WARN-NO-MSG: check
  10 fired, the earlier text overwritten in place, instead of check 11).
- dlsym-long-names-jit5 (products of the dlsym fix): test-long-names 25 PASSED, test-threads 3504, test-combination
  3510, 0 FAILED and rc 0 on both stock and libniji. The test-threads count is off by one because thread output
  interleaves; stock's log is garbled the same way. Build flags the jit tests need: -fgnu89-inline -rdynamic.

## Don't redo
The ELF string-table paths (relocations, lazy binding, version names in VERDEF/VERNEED) never had a cap. The probe
and the test show it.
