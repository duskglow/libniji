# HEADERS-STATX-KERNEL-COPY: kernel UAPI fallbacks keyed on the kernel's definitions, not its include guard (libniji#39)

**State:** branch task/headers-statx-kernel-copy; code commit dc90950ce (later commits: this note and the report).
Role keke:~/w/n1. Probe script and outputs: keke:~/work/HEADERS-STATX-KERNEL-COPY/probe/.

## Decisions in force (D-X.117 extension in records/decisions/D-X/D-X.117.toml)
* `<sys/stat.h>`: the struct statx fallback is `#if defined __USE_GNU && !defined STATX_TYPE`, placed before `@@emit`
  (the header's own `#ifndef STATX_*` names come after it). This is the reference's key (probe).
* `<sys/rseq.h>`: `#ifndef __NIJI_KERNEL_RSEQ`, defined next to its own `__has_include` include. `<linux/rseq.h>` defines
  no macro. This is the reference's key (probe: an empty copy leaves struct rseq incomplete).
* `<netinet/in.h>`: `defined s6_addr && defined __UAPI_DEF_IN6_ADDR` sets `__NIJI_UAPI_IN6`, which
  spec/abi/macro-spellings.tsv uses for IPV6_ADD/DROP_MEMBERSHIP. The reference tests both guard names; libniji also
  accepts a copy with any other guard. This is stricter only for a program that defines `_LINUX_IN6_H` without the
  kernel's structures before `<netinet/in.h>`, which already fails to compile on the reference.
* The review of all fallbacks found exactly these three guard keys. `<sys/prctl.h>` and `<sys/socket.h>` test each name
  and are unchanged.
* spec/abi/macro-spellings.tsv is outside the brief's Touches. It had to change, because two rows' conditions named
  `_LINUX_IN6_H`.

## Evidence (done; do not redo)
* Probe on the reference (keke, Ubuntu 2.39) versus next's libniji headers:
  * `_UAPI_`-guarded copies of stat/rseq/in6: the reference compiles them and the owner's probe prints `ok 1`. libniji
    fails with redefinition errors.
  * STATX key split: a copy defining only STATX_TYPE hides the reference's struct. STATX_BASIC_STATS, STATX_MODE or
    STATX_ALL alone do not hide it.
  * in6: the reference skips its own structs for guards `_LINUX_IN6_H` and `_UAPI_LINUX_IN6_H`, but not for another
    guard name.
* header_check `--only "kernel copy guard|kernel uapi"` on the new head: 0 failed of 43.
* On dc90950ce (keke): gate hsk-copy-gate rc 0 (1022 passed, 0 failed); plants hsk-copy-plants 5/5 CAUGHT; whole
  header_check hsk-copy-hc (every header, every configuration, C and C++, -Werror) on the same head.
* The owner's probe, built and linked against target/niji and run: `ok 1` with the system linux/stat.h and with the
  `_UAPI_` copy (keke:~/work/HEADERS-STATX-KERNEL-COPY/probe/run_owner.sh; run with LD_LIBRARY_PATH, because the rpath
  alone did not find libc.so.6).

## Open questions
None.

## Next step
None if the jobs named in the hand-back are green.
