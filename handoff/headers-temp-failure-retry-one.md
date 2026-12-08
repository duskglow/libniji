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
On 596c2abaa (code): gate2 GREEN (exit 0), hcheck2 GREEN (header_check 0 failed of 28926). plants2 5/6: filter-too-narrow
SURVIVED, an equivalent mutant (skipping signal.h loses nothing: its includers bring it in); the plant now skips
scsi/scsi.h (no includer) and plants3 on 072006175 is 6/6 CAUGHT. pre2 red only on head (synced from a dirty worktree).
Two-header unit (shift 2, by hand on mei against target/niji/include built by gate2, -I, -Wall -Wextra -Werror):
signal.h+unistd.h both orders x C/C++ x with/without _GNU_SOURCE: 8/8 OK (C without _GNU_SOURCE also checks the macro
is absent).
Final: pre3 (--jobs gate2,plants3,hcheck2 --head <final>).

## Not to redo

Config dedupe by the `-dM` of `<features.h>`: all 39 accepted configurations are distinct (no saving).

## Next step

Done when pre3 is green: report json handoff/reports/HEADERS-TEMP-FAILURE-RETRY-ONE.json, ops handback-check, hand back.
