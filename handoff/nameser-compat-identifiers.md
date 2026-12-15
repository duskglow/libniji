# NAMESER-COMPAT-IDENTIFIERS (libniji#37)

Branch `task/nameser-compat-identifiers`; code head fd1d8c5fe (report commit on top). Role shiki:~/w/sh3. Jobs on that head: nameser-compat-identifiers-gate2 (direct tier, 12 suites, 1033 passed; FULL escalated: the train's), nameser-compat-identifiers-plants2 (4 of 4 CAUGHT). Superseded: -gate, -plants (fc2aca650, before a line wrap).

## What landed
- `xtask/src/headers/enums.rs` `enum_macro`: a macro with an enum-macros.tsv row is spelled as its enumerator also in
  a header that shows no part of that enumeration (no tag, no member). Only `<arpa/nameser_compat.h>` changes on
  regeneration (checked with a checksum rsync of the whole regenerated tree): its 111 compat names (S_ZONE ... C_ANY)
  are now `ns_*` identifiers. sys/ptrace.h and sys/resource.h keep the earlier "whole enumeration emitted" path.
- Reference black-box probes (glibc 2.39, GCC 13.3 on shiki): the owner's probe prints `ok 8`; every compat name is
  enum-typed in C++; `#if T_A == 1` is false; `<arpa/nameser_compat.h>` alone leaves the names undeclared. libniji
  now matches all four.
- Token-paste probe of all 111 names: 108 matched enum-macros.tsv. S_ZONE/S_PREREQ/S_UPDATE name ns_s_zn/ns_s_pr/
  ns_s_ud in the reference; the table had the same-valued ns_s_qd/ns_s_an/ns_s_ns. Rows corrected, with a provenance
  fragment (spec/abi/provenance.d/NAMESER-COMPAT-IDENTIFIERS.txt). PROVENANCE is train-owned (records-gen left it).
- Count: libniji shows 111 compat names (the issue said 119). Every one has a matching enumerator, so none needed a
  fallback.
- Checks: new fragment spec/tools/header_checks/s12.d/80-nameser-compat.py (README asks for a new fragment, not an
  edit of 20-nameser.py), with exact spelling by token paste, value, and a C++11 enum class of all names, under
  <arpa/nameser.h> and <resolv.h>. It also puts the names on `p1_skip` for <arpa/nameser_compat.h> alone. Header check
  `--only 'nameser|P1 arpa/|P1 resolv'`: 0 failed of 639.
- Test: crates/boundary/tests/niji_cc_headers.rs
  `nameser_compat_names_are_enumerators_that_leave_program_identifiers_alone`. It compiles a C11 static-assert
  table, the C++ enum class and the owner's probe with niji-cc, niji-g++ and the reference. It runs the probe's
  niji-cc object linked with the system C++ run time (header-only change) and expects `ok 8`.

## Open / not to redo
- INFORMATIONAL: `enum_probe.py --derive` picks an enumerator by value. Where several share a value, the spelling
  can differ from the reference's (it did for these three). A paste probe in enum_probe would settle every row;
  not done here.
- I read the head of the generated libc-include/arpa/nameser_compat.h once before reading the no-generated-files
  rule. After that I used only grep and diffs.
