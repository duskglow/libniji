# HEADERS-ALWAYS-INLINE-BITS-POLL: handoff (shift 2 -> shift 3)

Branch `task/headers-always-inline-bits-poll`, base origin/next c356487b9, head = the WIP commit "Add the
<sys/cdefs.h> declaration vocabulary and <bits/wordsize.h>". Role mei:~/w/s1. Probe scripts and outputs on mei in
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

## Next steps (in order)
1. Decision row D-X.189 in plan/07-decisions/x-implementation-decisions.md (append at end): the ADD rule and why
   (R-H3: kernel-derived/shared code in many packages, btrfs-progs; corpus counts lines 151-215), the RECORD list
   with reasons (handoff shift 1 step 3: __LDBL_REDIR*, __REDIRECT_LDBL, __REDIRECT_NTH_LDBL,
   __LDOUBLE_REDIRECTS_TO_FLOAT128_ABI; fortify plumbing __glibc_fortify(_n), __glibc_safe_len_cond,
   __glibc_safe_or_unknown_len, __glibc_unsafe_len, __glibc_unsigned_or_positive, __fortify_function,
   __fortified_attr_access, __REDIRECT_FORTIFY(_NTH); __GLIBC_USE* (R-H2); __stub___compat_bdflush (D-X.113 stubs);
   __USE_LARGEFILE(64), __USE_EXTERN_INLINES, __USE_TIME_BITS64, __STDC_IEC_559*, __STDC_ISO_10646__ (check
   differences-from-glibc.md / D-X.113 / D-X.178 and cite); __NIJI_* reserved), _Static_assert's own body,
   __always_inline replacing the kernel's, bits/wordsize.h, bits/poll.h verdicts (#9154).
2. docs/release-notes.d/HEADERS-ALWAYS-INLINE-BITS-POLL.md (users notice: btrfs-progs, rpcbind).
3. Plants in a plants file (docs/plants.md format; see existing story plants files, e.g. `git log --name-only
   origin/next -- 'docs/plants*'`): drop `#undef __always_inline` (header_check uapi must catch); __always_inline
   without the attribute or removed (fragment unit); __extern_inline without gnu_inline (redefinition unit);
   C++ __REDIRECT_NTH with asm before __THROW; bits/poll.h #error condition inverted; bits/wordsize.h value 32.
   cmd = header_check with `--only` regex (see header_check.py --only) after headers-gen.
4. cargo xtask precheck on mei; gate `cargo xtask affected --run` (jobrun, label headers-always-inline-bits-poll-gate);
   plants job; handback-check; report json; hand-back with the Yohane probe results above.
