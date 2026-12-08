# HEADERS-ALWAYS-INLINE-BITS-POLL: handoff (shift 1 -> shift 2)

Branch `task/headers-always-inline-bits-poll`, base origin/next c356487b9. Role mei:~/w/s1. Probe scripts and outputs
on mei in `~/work/HEADERS-ALWAYS-INLINE-BITS-POLL/` (dm_compare.py: -dM name diff stock vs libniji over the 40
ftm-configs; dm_forms.py: a name's distinct -dM forms per config, `--niji DIR` for libniji's side; cdefs-base.tsv,
cdefs-forms.tsv; sources: src-rpcbind/src/rpcbind-1.2.7, src-btrfs/src/btrfs-progs-6.14, fetched from the mirror).
Local copies of the two scripts: the run's scratch directory.

## Rulings / decisions in force
- COORDINATOR NOTE 12-08 (answer to #9154): bits/poll.h gets STOCK'S VERDICTS: compiles after <poll.h>/<sys/poll.h>,
  rejected alone with libniji's own #error; no "usable alone", no differences row. Hand-back must state the probe
  result for Yohane: alone = rejected in all 40 configurations (incl. their probe with -D_GNU_SOURCE); after <poll.h>
  or <sys/poll.h> = compiles (C gnu17/c17/_GNU_SOURCE, C++17), adds nothing. rpcbind 1.2.7 rpcb_svc_com.c:45-46
  includes <poll.h> then <bits/poll.h>.
- Flag #9153 (info, no answer yet): cdefs family vs R-H3. Rule I adopted (record it as a decision row, ask
  `ops reserve --story HEADERS-ALWAYS-INLINE-BITS-POLL D-X` or the right series for the id): ADD every stock
  <sys/cdefs.h> name that is declaration vocabulary a program applies to its own code; RECORD (not add) the
  reference's header machinery. The SL-HEADERS-1 scan (results/headers-corpus-2026-11-15.md lines 151-215) shows
  most ADD names in >=2 packages, which is R-H3's own test.
- Team channel: claim #1 posted (files below). Note: cdefs names need NO visibility.tsv rows (template-owned, like
  __GNUC_PREREQ/__BEGIN_DECLS, which have none), so visibility.tsv only gets the one bits/poll.h row.

## Done (uncommitted at shift 1 end -> committed as WIP)
- headers/bits/poll.h.in (guard-only; #error "... is not provided ..." unless __NIJI_H_poll_h).
- headers/slices/s07.tsv row `bits/poll.h 0 -`; tools/deb/manifest.tsv row (multiarch bits/poll.h, sorted);
  spec/abi/visibility.tsv row `bits/poll.h - include-error *`; plan/headers-inventory.tsv row 87 -> public, slice 7.
- spec/tools/header_checks/s07.d/10-bits-poll.py: must_fail + units (alone must fail; after poll.h / sys/poll.h,
  twice, -Werror, POLLIN.. usable).

## Next steps (in order)
1. Sync (`bash ~/src/liella-ops/tools/sync_role.sh --story HEADERS-ALWAYS-INLINE-BITS-POLL --base origin/next
   <worktree> mei s1`), run `cargo xtask headers-gen` on mei, copy back libc-include/bits/poll.h (generated; commit it).
2. headers/sys/cdefs.h.in: add (gcc-13 stock forms, from cdefs-forms.tsv; write each from the GCC manual):
   __always_inline = `__inline __attribute__ ((__always_inline__))`; __extern_inline / __extern_always_inline
   (`extern __inline` [+ `__attribute__ ((__gnu_inline__))` except C with __GNUC_GNU_INLINE__, i.e. c89/isoc99]);
   __CONCAT(x,y) x ## y; __STRING(x) #x; __ASMNAME2 (__STRING (prefix) cname); __PMT(args) args; __ptr_t void *;
   __THROWNL/__NTHNL (C: nothrow attribute; C++: __THROW / fct __THROW); __REDIRECT_NTH / __REDIRECT_NTHNL (C: asm
   then __THROW/__THROWNL; C++: __THROW/__THROWNL before asm); __COLD, __LEAF (`, __leaf__`), __LEAF_ATTR;
   __attribute_{alloc_align,alloc_size,artificial,const,copy,deprecated,deprecated_msg,format_arg,format_strfmon,
   malloc,maybe_unused(=__unused__),noinline,nonnull,nonstring,pure,returns_twice,used}__; __returns_nonnull;
   __attr_access(x), __attr_access_none(argno), __attr_dealloc(d,argno) (= __malloc__ (d, argno)),
   __attr_dealloc_free (= __attr_dealloc (__builtin_free, 1)); __errordecl, __warnattr; __glibc_macro_warning /
   __glibc_macro_warning1 (_Pragma (#message), GCC warning message); __glibc_has_attribute/__has_builtin (via
   __has_attribute/__has_builtin), __glibc_has_extension (__has_extension if defined, else 0); __flexarr [];
   __glibc_c99_flexarr_available 1; __restrict_arr (__restrict in C, empty in C++); __HAVE_GENERIC_SELECTION (1 C,
   0 C++); __bos(ptr) __builtin_object_size (ptr, __NIJI_FORTIFY > 1); __bos0; __glibc_objsize/0 (fortify3:
   __builtin_dynamic_object_size (o, 1/0), else __bos/__bos0); __va_arg_pack(), __va_arg_pack_len();
   __WORDSIZE 64, __SYSCALL_WORDSIZE 64, __TIMESIZE __WORDSIZE; __KERNEL_STRICT_NAMES (empty; no UAPI header on
   mei tests it); _Static_assert fallback for C before C11 (configs c89,c99,isoc99,isoc11; own body, e.g. an
   extern array of size (expr)?1:-1, test under -std=c89 -pedantic-errors -Wall -Wextra);
   __WORDSIZE_TIME64_COMPAT32 is in macros.tsv: `@@owns` it and use `@@value(__WORDSIZE_TIME64_COMPAT32)`.
   Check none of the others is in macros.tsv/constants.tsv (checked: none of WORDSIZE/TIMESIZE/SYSCALL_WORDSIZE/
   KERNEL_STRICT_NAMES/HAVE_GENERIC_SELECTION/_Static_assert/__ptr_t).
3. RECORD (decision row text, not added): __LDBL_REDIR*, __REDIRECT_LDBL, __REDIRECT_NTH_LDBL,
   __LDOUBLE_REDIRECTS_TO_FLOAT128_ABI (long-double redirection machinery; x86-64 has one long double);
   __glibc_fortify(_n), __glibc_safe_len_cond, __glibc_safe_or_unknown_len, __glibc_unsafe_len,
   __glibc_unsigned_or_positive, __fortify_function, __fortified_attr_access, __REDIRECT_FORTIFY(_NTH) (fortify
   plumbing; libniji's fortify is its own, __NIJI_FORTIFY_FN); __GLIBC_USE, __GLIBC_USE_* (R-H2); __stub___compat_bdflush
   (stubs list is libniji's, D-X.113); __USE_LARGEFILE(64) in fob64/time64, __USE_EXTERN_INLINES, __USE_TIME_BITS64,
   __STDC_IEC_559*, __STDC_ISO_10646__ (features.h/stdc-predef.h, earlier rulings: check docs/differences-from-glibc.md
   and D-X.178/D-X.113 and cite); __NIJI_* (libniji's reserved names).
4. Verify: rerun dm_compare.py (names) -> only RECORD names remain; dm_forms.py --niji on the ADD names vs stock
   forms (same per-config forms on gcc 13). Consumer proof: btrfs-progs kernel-lib/rbtree.h unit and rpcbind
   src/rpcb_svc_com.c (needs libtirpc headers: -I of /usr/include/tirpc from the fetched root or mei) against
   target/niji/include, with Yohane's flags (-std=gnu11 -D_XOPEN_SOURCE=700 -D_FORTIFY_SOURCE=2 -Os).
5. Tests: extend the s05 header_check (cdefs is slice 5): a fragment spec/tools/header_checks/s05.d/30-cdefs-family.py
   checking each added macro is defined and behaves (e.g. `static __always_inline int f(void)`; __STRING/__CONCAT
   values) per config. Plants in docs/plants.md (bits/poll.h #error condition; drop __always_inline; __bos level).
6. Release note docs/release-notes.d/HEADERS-ALWAYS-INLINE-BITS-POLL.md; decision row; precheck; gate
   (`cargo xtask affected --run`), plants; handback-check. Part 2 survey of other bits/ headers (brief): use the
   SL-HEADERS-1 table "direct bits/ and gnu/ includes" (results/headers-corpus-2026-11-15.md lines 51-115: libc
   ones are bits/long-double.h, bits/wordsize.h, bits/libc-lock.h ...) and list which stock installs and libniji
   does not; fix cheap ones (bits/wordsize.h is a likely cheap one: __WORDSIZE), rest INFORMATIONAL.

## Not to redo
- Premise check (done), stock probes of bits/poll.h (done, above), source fetch (done on mei).
