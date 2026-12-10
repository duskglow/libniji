# HEADERS-H2PH-TRANSLATABLE (libniji#31): h2ph translates every installed header

Branch `task/headers-h2ph-translatable`, role keke:~/w/n2. Decision D-X.217.

## What was found
- Reproduced on next 762175bc6: `h2ph -d OUT -r -l .` (perl 5.38.2, keke's Ubuntu 24.04 package) over libc-include,
  then `perl -c` on each .ph: exactly sys/prctl.ph, sys/rseq.ph, sys/socket.ph, sys/stat.ph fail, each at the line
  translated from `#if __has_include (<X>)` (h2ph writes `<(defined(&linux) ? ...)/ ($prctl->{h})>`).
- Gap: the brief asked for h2ph "from the local mirror's perl"; a search of /srv/mirrors (depth 6) found no perl
  package within the time spent, so the build host's perl 5.38.2 h2ph was used (same upstream script family).

## Decisions in force
- Test with `__has_include ("X")` (a string is never macro-expanded; h2ph writes a Perl string). Rejected: a macro
  naming `<linux/prctl.h>` (`linux` is predefined in GNU modes: probe found the header never); deciding at
  generation or install time (fixes the answer to the build host).
- Include form per header, from black-box probes of the reference with -iquote stand-ins that #error:
  sys/stat.h `#include "linux/stat.h"` (reference takes the -iquote file, with or without system kernel headers);
  prctl, rseq, socket keep `#include <X>` (reference takes the system's; with only -iquote, "No such file").
  libniji now matches the reference in both -iquote cases; it previously took none of them.
- Proof of no change elsewhere: `-E -dD -P` of the four headers identical before/after in all 39 accepted
  configurations x with/without kernel headers (312/312), gcc and g++.
- s12.rs `@@needs H` with no template is a generator error (no `__has_include (<H>)` emission any more).

## Checks added
- spec/tools/header_checks/h2ph.py ("h2ph perl -c"): h2ph over the whole tree, perl -c each .ph; 4 of 246 failed on
  next before the change, 0 after. Skips with a NOTE where perl/h2ph are absent.
- spec/tools/header_checks/iquote.py ("kernel header via -iquote"): the -iquote expectations above.
- Plants: handoff/HEADERS-H2PH-TRANSLATABLE-plants.txt (7).

## Not done / next
- No plant for the s12.rs error path (no template names a header without a template; the h2ph check would also
  reject the old emission).
- Exact next step: none required; if Yohane wants it, rerun h2ph.py with the Debian perl's h2ph (`NIJI_H2PH=...`).
