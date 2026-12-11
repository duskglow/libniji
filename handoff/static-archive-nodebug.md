# STATIC-ARCHIVE-NODEBUG(-2) handoff

Branch task/static-archive-nodebug-2. Decisions in force: libc.a is stripped (`strip_archive_debug`, so.rs) only when
this build wrote it (`want(Group::Libc)`), with its own phase line `strip`; `check_archive_nodebug` runs with the
after-build checks (after the SHSTK check, every build) and checks readelf's exit status. Plants:
handoff/static-archive-nodebug.plants (skip-strip, check-blind, call-removed: removing the strip call fails the
build check).

Measured (one static probe, kit headers and crt, ld --static --gc-sections, unstripped vs shipped libc.a, from one
`cargo xtask so` with the strip and check off vs on): file 908504 -> 858072 B; readelf -SW rows of every non-debug
section identical except .symtab/.strtab/.shstrtab (non-alloc); LOAD segments identical; minor faults 35 vs 35-36;
same output. Without --gc-sections 7560472 -> 7510256. The earlier 13.9 MB premise is NOT reproduced (flagged as a
challenge).

Not covered by a plant: dropping the `want(Group::Libc)` guard (no test reads the baseline list for libc.a).
Not done (reviewer notes, outside "nothing else"): libm.a/libmvec.a DWARF; the deb strip of .comment overlap.
Next step: none beyond landing.
