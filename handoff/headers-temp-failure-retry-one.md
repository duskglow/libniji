# HEADERS-TEMP-FAILURE-RETRY-ONE: handoff

Branch task/headers-temp-failure-retry-one; code head 596c2abaa (handoff/report commits after it are prose only).
Role mei:~/w/s1.

## What was done

* `headers/unistd.h.in` and `headers/signal.h.in`: TEMP_FAILURE_RETRY has one text in both, token for token,
  under the GNU levels (and C++), local `__niji_r`, each inside the emit-once guard `__NIJI_D_m_TEMP_FAILURE_RETRY`
  (round 1 defined it unconditionally in both: dup.py FAILED "DUP macro TEMP_FAILURE_RETRY", a second identical
  definition is forbidden unless the reference is proven to do the same, which no probe can show). signal.h's `#ifndef` is gone: black-box probe of
  stock 2.39 (keke/mei gcc 13, `-Wsystem-headers -Werror`): both headers meet in either order with no diagnostic, and
  `#define TEMP_FAILURE_RETRY 12345` before either header alone gives "redefined" (both replace a program's macro).
  After the fix libniji gives the same results in all four probe configurations (C gnu, C default, C posix, C++).
* NEW `spec/tools/header_checks/samedef.py` (problems + units; `--only samedef`): per header, per accepted
  configuration, `-E -dD`; FAIL when two tree files give one macro different texts. A text-scan prefilter skips
  headers that define no name defined elsewhere (171 of 246 run). Cost on mei: 35 s wall at 16 threads, 82 s user +
  37 s sys (all headers: 49 s, 118 + 49).
* NEW `headers/samedef-listed.tsv`: 8 known rows with a reason. `reference:` ABORT, NOP (arpa/telnet.h vs
  scsi/scsi.h), DELETE (nameser_compat vs talkd), INFINITY (math.h vs sys/vlimit.h), SSIZE_MAX (dirent.h vs limits.h):
  the reference's headers have the same difference (probe). `defect:` L_SET, L_INCR, L_XTND (sys/file.h literal,
  unistd.h/signal.h SEEK_*; both spellings match the reference by an alias probe, but the reference keeps the three under
  one guard on L_SET, libniji guards each, so unistd.h + sys/file.h is a redefinition under -Wsystem-headers). Needs a
  generator change (group guard), for the coordinator to brief.
* Decision D-X.198 (reserved through ops), release note, plants file (6 plants).

## Probe evidence (scratch scripts, not in the repo)

pairprobe.py (defined / both orders / program's definition first) and aliasprobe.py (does NAME follow ALIAS after
the header) in the story's scratch dir; stock vs libniji outputs on mei under /tmp/hftr-*.txt.
header_probe visibility for unistd.h,signal.h: the libniji rerun is byte-identical to the base headers' rerun;
probe_compare shows 16 differences that already exist on next (signal.h siginfo `si_*` macros in strict levels,
`__sysconf`), none for TEMP_FAILURE_RETRY.

## Jobs (mei)

SUPERSEDED (cf642df15): gate1 (red: s12 network_headers_pass_header_check = the DUP fail), hcheck1 (1 failed: DUP),
pre1 (red: table_keys line for samedef-listed.tsv; host name in D-X.198; both fixed), plants1 (5/6 CAUGHT;
filter-too-narrow WARN-NO-MSG because its warm copy kept an earlier plant's generated libc-include: every plant
command now runs headers-gen first).
Running on 596c2abaa: headers-temp-failure-retry-one-{gate2,plants2,hcheck2,pre2} (pre2 has --head, not --jobs).
Verified by hand on 596c2abaa before the jobs: --only samedef 0 failed of 78, dup.py 0 failed, pair probe TEMP_ lines
identical to stock.

## Not to redo

Config dedupe by the `-dM` of `<features.h>`: all 39 accepted configurations are distinct (no saving).

## Next step

~/bin/jobwait the four *2 labels on mei; fix any red. Then the two-header -Wall -Werror compile against target/niji/include (C/C++, with/without _GNU_SOURCE);
(gate2 builds it; write the unit to /tmp, not the role); final precheck job pre3 with --jobs gate2,plants2,hcheck2
--head <final sha>; commit plants2 results.txt over handoff/HEADERS-TEMP-FAILURE-RETRY-ONE-plants.txt (prose; no rerun);
report json; ops handback-check; hand back. Channel: claim #27 (post a done note), finding on the plants warm copy posted.
