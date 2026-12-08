# HEADERS-FORMS-FOLLOWUPS: the macro-form audit's open groups, the failing form check, obstack members, omit rows

**State:** branch `task/headers-forms-followups` (from origin/next c0f69df49); head: see
`handoff/reports/HEADERS-FORMS-FOLLOWUPS.json`. Decision in force: D-X.204 (`records/decisions/D-X/D-X.204.toml`).
Coordinator note on #9299 applied: probe artefacts are fixed in the probe, not accepted; ACCEPTED is a ratchet.

## Per-group table (black box on keke, stock 2.39, gcc 13.3; full `form.py` stand-alone, all 8 configurations)

| group | form (libniji before -> after) | stock probe result | rows before -> after |
|---|---|---|---|
| D1 | INADDR_* (10), RE_* (39), RES_AAONLY/BLAST/KEEPTSIG/NOCHECKNAME/PRIMARY, AI_/NI_IDN_* (4), CLOCKS_PER_SEC, ELF_NGREG, IPC_PRIVATE, MM_NULLMC, _SS_PADSIZE, FP_XSTATE_MAGIC2_SIZE, ICMP_ADVLENMIN, NFDBITS/__NFDBITS, TR_HLEN, values.h *BITS (7): literal `0U` -> `((unsigned int) 0U)` (spec/abi/macro-casts.tsv) | `#if (M) \|\| 1` fails; same type, ICE, array size | #if rows 382 -> 0 (D1 and D2 together) |
| D2 | SIG_ERR `((__sighandler_t) ((void (*)(int)) (-1L)))` -> `((__sighandler_t) -1)`; LC_GLOBAL_LOCALE likewise `((locale_t) -1)` (`@@addr`); `__CORRECT_ISO_CPP_{STRING,WCHAR}_H_PROTO` `1` -> empty | `#if` accepts SIG_ERR, LC_GLOBAL_LOCALE; the PROTO markers are no expression | included above |
| E1 | kept: nameser_compat.h (125), SLC_NAMES/SLC_NAMELIST, SSIZE_MAX (dirent.h), DLFO_EH_SEGMENT_TYPE, _XOPEN_IOV_MAX | reference: defined, no use compiles with that header alone | accepted (D-X.204, differences fragment) |
| F1 | kept: SYS_statmount, SYS_listmount, SYS_lsm_* (5) | undefined on 2.39 | accepted (ruling #9187); its lost differences row restored as a fragment |
| F2 | __SOCKADDR_ARG, __CONST_SOCKADDR_ARG | already matches on next | 0 -> 0 |

Whole probe: 238 differing (macro, header) pairs / 1490 rows -> 151 / 1098, every one ACCEPTED or skipped; `form.py`
exits 0 with no FAIL (job headers-forms-followups-form-after1). Also: libniji's internal `bits/niji-*` headers are no
longer probed (SIGTSTP via bits/niji-sigtstp.h was "header fails on one side"), and the C++ `<complex.h>`/`<tgmath.h>`
pairs are skipped in the probe (`CXX_WRAPPED`: g++ finds libstdc++'s wrappers first on the reference side).

## What changed
* `form.py`: `unaccepted()` fails every FORM-DIFF row not ENFORCED, not ACCEPTED and not a CXX_WRAPPED pair, in the
  module (header_check.py) and stand-alone. ACCEPTED rows name their owner; the list only shrinks.
* Generator: `spec/abi/macro-casts.tsv` (+ table_keys line), `@@addr(NAME)`; templates signal.h, locale.h, fmtmsg.h,
  string.h, wchar.h fragment.
* obstack (#87, verified open: both members were `void (*)(void)`): probe `_Generic` on the reference gives
  `chunkfun` `struct _obstack_chunk *(*)(void *, long int)`, `freefun` `void (*)(void *, struct _obstack_chunk *)`;
  a call `o->chunkfun (o->extra_arg, 16)` compiles on the reference and failed on libniji. headers/fnmembers.tsv rows;
  stage2-gaps-g's obstack unit asserts both types.
* `cargo xtask static` reserved-decisions (+ xtask test `reserved_omit_rows_name_their_decision`): each reserved.tsv
  omit row names a decision id of the register; the 7 omit rows now cite D-X.117/118/124/131.

## Proposed next scope (owner decides whether -2 runs)
* HEADERS-FORMS-FOLLOWUPS-2, the remaining ACCEPTED rows: SCHED_* (11, `<sched.h>`, libniji-only): merit read: the
  kernel's scheduler names; like F1 they are a superset the later reference may carry; probe 2.41 first, then either a
  differences row (keep) or drop them. `__USE_TIME_BITS64` (`<features.h>`, libniji-only): merit read: match (undefine
  it on x86-64) unless libniji code depends on it; a program's `#ifdef __USE_TIME_BITS64` takes the 32-bit-time path
  test on libniji only.
* HEADERS-O2-INLINES-2: the accepted -O2 inline forms in validation/headers_p4.accept (left out per brief).

## Not to redo
The probes above (scratch scripts: obstack type candidates, `#if` spelling table: no spelling is accepted by C's `#if`
and rejected by C++'s; a one-word typedef cast `((T) -1)` is accepted by `#if` in C).
