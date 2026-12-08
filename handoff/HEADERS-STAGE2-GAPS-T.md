# HEADERS-STAGE2-GAPS-T: handoff (final)

Branch task/headers-stage2-gaps-t, cut from origin/next 331147655, no merge. Code head 36aecf18d (gate2, plants2,
hc2 and jem2 ran on it); the commit after it holds only this note and the report. Role mei:~/w/s1. Job scripts and
outputs: mei:~/work/headers-stage2-gaps-t/ (repro.sh = Yohane's repro, stock vs libniji; jem.sh RAMDIR = jemalloc
consumer proof with a control against next's math.h; cside.sh RAMDIR = C side unchanged; one.sh HEADER FLAGS =
libniji's errors for one header in lib mode).

## What the branch does
* headers/math.h.d/190: the C++ issignaling/iscanonical overloads and iszero/iseqsig templates are in
  `extern "C++" { }` instead of ending and reopening the header's own C block (Yohane R-H7, jemalloc).
* headers-gen (xtask/src/headers.rs `cxx_linkage_problems`, every template): a line starting `template` or `inline`
  outside `extern "C++"`, an `extern "C" {` a template writes, or a `}` below the template's own brace depth (per
  `#if` branch) is a generation error. Unit test `cxx_declarations_need_an_extern_cxx_block`.
* string.h.in, strings.h.in, wchar.h.d/030 and 040: the C++ non-const search overloads are asm-labelled declarations of
  the C function, not inline bodies (the reference's object defines no C++ symbol for them; ours defined weak
  `_Z6strchrPci` etc. at -O0).
* spec/tools/cxx_linkage.py (`probe OUT`, `sweep [--extra]`) and spec/abi/cxx-linkage.tsv (probe of the reference on
  mei: compile result + `_Z` names only). header_check fragment s13.d/e0-stage2-gaps-t.py runs the sweep plus two
  negative controls (a math.h ending its C block; a strings.h with inline overloads) and Yohane's repro as units;
  tools/snapshot's `hc` step reruns it (no new step needed).
* D-X.184, docs/release-notes.d/HEADERS-STAGE2-GAPS-T.md, table_keys line, plants handoff/HEADERS-STAGE2-GAPS-T-plants.txt.

## Numbers
* Sweep: 1004 units (244 headers + 7 call units, 11 C++ configurations, bare/extern-c, lib/c modes): 174 differences
  before (6 compile + 168 symbol), 0 after. 88 unit-configurations compile only with libniji (sys/vm86.h and
  libniji's own bits/niji-sigtstp.h, which the reference rejects or lacks; not linkage, not blocking).
* header_check whole: 0 failed of 28548 (GAPS-S -dD order and GAPS-N Go-dump checks are inside it).
* C side: `gcc -E -P` of math.h, string.h, strings.h, wchar.h in all 34 C configurations identical to next's (136, 0 DIFF).
* jemalloc 5.3.0 (Debian source from the mirror, no Yohane patch): src/jemalloc_cpp.o and .pic.o build with the
  branch's headers; with next's math.h the same build fails (12 "conflicting declaration of C function", 34 template
  with C linkage).

## Open
* C++ with `-U_GNU_SOURCE` (e.g. `-std=c++11 -U_GNU_SOURCE -D_POSIX_C_SOURCE=200809L`): libstdc++'s <cstdlib>
  needs quick_exit/at_quick_exit, which libniji's level model (ISOC from __STDC_VERSION__, absent in C++) hides;
  the reference's compiles. Not in ftm-configs.tsv (every C++ row has g++'s _GNU_SOURCE), so outside this sweep; a
  level-model story (C++ ISO level from __cplusplus, probed) would cover it.

## Not to redo
The probe table and the consumer proof.
