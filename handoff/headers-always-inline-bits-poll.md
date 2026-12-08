# HEADERS-ALWAYS-INLINE-BITS-POLL: handoff (shift 3)

Branch `task/headers-always-inline-bits-poll`, base origin/next c356487b9, head = see `git log` (shift 3 commits after the WIP
commit "Add the <sys/cdefs.h> declaration vocabulary ..."). Role mei:~/w/s1. Probe scripts and outputs on mei in
`~/work/HEADERS-ALWAYS-INLINE-BITS-POLL/`; local copies in the run's scratch dir (dm_compare.py, dm_forms.py,
forms_cmp.py, unit_both.py, vis_headers.py, consumers.sh, sa_pedantic.sh, uapi1.sh, bits_survey.sh).
NOTE: sync_role.sh overwrites libc-include on mei with the worktree's: after every sync run `cargo xtask headers-gen`
on mei, then `rsync -rc --itemize-changes mei:w/s1/libc-include/ libc-include/` back and commit the generated files.

## Rulings / decisions in force
- COORDINATOR NOTE 12-08 (#9154): bits/poll.h = stock's verdicts (alone rejected with libniji's #error; after
  <poll.h>/<sys/poll.h> compiles, adds nothing); no differences row. Hand-back states the probe result for Yohane:
  alone rejected in all 40 configs (their yp.c with -D_GNU_SOURCE too); after poll.h or sys/poll.h compiles.
- Flag #9153 (info; still no answer): rule adopted = ADD every stock <sys/cdefs.h> name that is declaration
  vocabulary; RECORD (not add) machinery. Decision id RESERVED: **D-X.189** (cdefs.h.in's top comment cites it).

## Done (committed)
- bits/poll.h (shift 1) + generated file. sys/cdefs.h.in: whole ADD list; __always_inline has `#undef` first (kernel
  <linux/stddef.h> defines it under #ifndef; stock replaces it silently: probe). _Static_assert pre-C11 =
  `__extension__ _Static_assert (expr, diagnostic)` (GCC>=4.6/clang), else own negative-array form (an array form
  broke P1 units: float comparisons). bits/wordsize.h (new, slice 5, manifest, inventory -> public) holds __WORDSIZE,
  __SYSCALL_WORDSIZE, __WORDSIZE_TIME64_COMPAT32 (@@owns/@@value); cdefs includes it and defines __TIMESIZE.
- Fragment spec/tools/header_checks/s05.d/30-cdefs-family.py (vocabulary unit + bits/wordsize.h alone unit).
- Results: dm_compare names: only RECORD names differ. forms_cmp over 62 ADD names: 0 differences except
  _Static_assert (own body, same configs). unit_both (fragment units on stock and niji): identical verdicts (bsd/svid
  fail on both only because the script lacks header_check's deprecation flags). sa_pedantic (c89/c99/gnu89
  -pedantic-errors, true/false assert): verdicts equal. header_check whole: 0 failed of 28704 (job
  headers-always-inline-bits-poll-hcheck2, BEFORE the bits/wordsize.h step: rerun in the gate).
- Consumers (consumers.sh, Debian trixie sources from the mirror): rpcbind 1.2.7 rpcb_svc_com.c (tirpc headers from
  src-rpcbind2/src/tirpc-inc) and btrfs-progs 6.14 libbtrfs/send-utils.c (Yohane's failing TU, flags from
  /srv/aqours/logs/stage4/btrfs-progs_6.14-1.log.zst line 1995) compile on stock and libniji; send-utils fails with
  next's cdefs.h ("expected ';' before 'struct'"). Yohane's always_inline probe after sys/cdefs.h, stdio.h,
  stdlib.h: defined on both. yp.c rejected on both; yp2.c/yp3.c compile on both.
- Survey (part 2), source results/headers-corpus-2026-11-15.md "direct bits/ and gnu/ includes" (65 names, mostly
  libstdc++'s): C library ones stock has and libniji lacked: bits/wordsize.h (FIXED), bits/long-double.h (only
  __LDOUBLE_REDIRECTS_TO_FLOAT128_ABI 0: RECORD class, INFORMATIONAL), bits/sigcontext.h (stock rejects it alone:
  INFORMATIONAL). bits/libc-lock.h is not on stock.
- INFORMATIONAL (pre-existing include graph): arpa/ftp.h, arpa/telnet.h, arpa/tftp.h, fnmatch.h, net/if_slip.h,
  net/ppp-comp.h, netpacket/packet.h, sys/ttychars.h, sys/ttydefaults.h reach features.h -> cdefs on libniji (so show
  the vocabulary) where stock's show none; features-time64.h alone shows the word-size names on stock, not libniji.

## Done in shift 3 (committed)
- D-X.189 as `records/decisions/D-X/D-X.189.toml` (plan/07-decisions/*.md are train-owned: precheck's train-owned
  check is red if touched; never edit them). Provenance fragment `spec/abi/provenance.d/HEADERS-ALWAYS-INLINE-BITS-POLL.txt`
  (order 260) for the one visibility.tsv row.
- Release note `docs/release-notes.d/HEADERS-ALWAYS-INLINE-BITS-POLL.md`.
- Fragment unit: `__builtin_has_attribute (niji_cd_next, __always_inline__)` (GCC >= 9) so a plain-inline
  __always_inline is caught. header_check --only over the story's units: 0 failed of 211.
- Plants file `handoff/HEADERS-ALWAYS-INLINE-BITS-POLL-plants.txt` (11 plants). First plants job
  `headers-always-inline-bits-poll-plants` ran on ef1507fcb (before the record move: same code).
- precheck `headers-always-inline-bits-poll-precheck` on ef1507fcb: only red was train-owned (fixed since).

## Next steps (in order)
1. When the role is free: sync, `cargo xtask headers-gen` on mei, rsync generated files back (must be no change).
2. precheck (`cargo xtask precheck --jobs <labels> --head <sha>`), gate `cargo xtask affected --run`
   (label headers-always-inline-bits-poll-gate), plants rerun on the final head if the first ran on an older one
   (new RAM dir plants-<n+1>).
3. handback-check; report json `handoff/reports/HEADERS-ALWAYS-INLINE-BITS-POLL.json`; hand-back with the Yohane
   probe results (Rulings section above).
