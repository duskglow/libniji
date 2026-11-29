# HEADERS-STAGE2-GAPS-S: handoff (leg 1)

Branch task/headers-stage2-gaps-s, cut from origin/next 580cff740, no merge; leg-1 code head c33507b54 (precheck GREEN, job headers-stage2-gaps-s-precheck-2; no gate or plants yet). Role keke:~/w/n1. Job scripts and
outputs in keke:~/work/headers-stage2-gaps-s/ (gen.sh = headers-gen + sweep + distinct.py for a run tag; regen.sh =
the same after a fresh probe; show.py HEADER CFG = libniji's sequence with stock ranks, `**` = out of order;
dbg.py HEADER CFG NAME... = deps/unit/expected position; fails.py = libniji -E failures; sweep-r8.txt and
distinct-r8.txt = the residue at the leg-1 head).

## What the branch does (leg 1, WIP commit)
* spec/tools/macro_order.py: `probe OUT` (reference system: every public header alone x every accepted
  ftm-configs.tsv configuration, C and C++, `cc -E -dD`; reads only the NAMES of object-like defines in the C
  library's own files and their order, never a body; merges per-configuration sequences into one rank per header)
  -> spec/abi/macro-order.tsv (39348 rows, key header,name; table_keys.tsv line; provenance.d fragment order 250).
  `sweep [--inc DIR] [--live] [--all]`: libniji's -dD vs the table (or live stock), per header and configuration.
* headers-gen: `@@emit` sorts macro items by rank (unranked last, then the old sorted order), then GAPS-N's
  `definitions_first`; enums.rs `@@enum` self-naming macros by rank; new marker `@@place NAME` ... `@@end`
  (Gen::place_blocks) moves a template-written block to NAME's rank among the emitted macros (after the last
  ranked-before macro and after any emitted macro its defines name; an `#if` group is closed and reopened around
  it; an unpaired #if/#endif in a block is a generator error). Applied in netinet/in.h, signal.h, pthread.h,
  dlfcn.h (RTLD_NEXT/RTLD_DEFAULT swapped to the reference's order), netdb.h, net/route.h, scsi/sg.h, sys/mtio.h,
  arpa/telnet.h.d/010-name-tables.frag.

## Decision in force: what "a package could read" means (the sweep's blocking measure)
The relative order of names of one FAMILY in one PUBLIC HEADER: family = prefix up to the first `_` after the first
character (`IPPROTO_`, `SOCK_`, `_SC_`), or `SIG` for the signal names, else the name alone; the header = the file
defining it, a `bits/` file counting as the header that included it. Readable names only: object-like, not `__x`,
not an include guard, not a feature-test macro (`_SC_*`, `_POSIX_*` stay). Expected order = the reference's ranks
adjusted by GAPS-N's rule (a name after the names its libniji definition mentions; 1029 names moved by that rule
across all sequences). Cross-header interleaving (where an included header's block lands) is reported as
"between any two names" (35926) but is not readable: a first-match or value table reads one family.

## Numbers (sweep, table mode, 9204 sequences)
* within a family: 879015 (alphabetical, before) -> 899 (leg-1 head): 19 names, 31 header pairs.
* Yohane's repro: IPPROTO_IP, IPPROTO_ICMP, IPPROTO_IGMP, IPPROTO_IPIP on libniji and stock (identical first lines).

## Residue (the next leg's first step)
* sys/resource.h RLIMIT_NOFILE RLIMIT_AS PRIO_MIN PRIO_MAX, fmtmsg.h MM_NOTOK MM_OK MM_NOMSG MM_NOCON: the enums
  come from template `@@enum` lines before `@@emit`, so their macros precede every emitted macro; the reference
  interleaves other names of the family. Option: let `@@enum` write the enum declaration where it is but emit its
  self-naming `#define` lines as ranked items (marks) inside `@@emit` (the macros may follow the declaration).
* si_value (signal.h, sys/signal.h, wait.h, sys/wait.h, sys/param.h, arpa/nameser.h, resolv.h): si_status and the
  other si_* member macros live in template blocks not yet `@@place`d (signal.h.in; only si_value and the
  `@@when siginfo_t` block are). Wrap the rest.
* h_addr (netdb.h), RE_NREGS (regex.h, re_comp.h), TD_EVENTSIZE (thread_db.h), resolv.h res_init res_ninit
  res_nclose p_query p_rcode res_hostalias (resolv.h.d/010-res.frag, 020-aliases.frag): template text; check with
  show.py / dbg.py, then `@@place` (scratch wrap.py: `python3 wrap.py TEMPLATE NAME [NAME=FIRST]`).
* AT_REMOVEDIR (fcntl.h and 5 headers that include it): GAPS-N's rule moves it before AT_HANDLE_FID (defined as
  AT_REMOVEDIR); dbg.py shows expected == actual position for both, so look at which other AT_ name the LIS flags.

## Then
1. header_check fragment s13.d/d0-stage2-gaps-s.py calling macro_order.sweep (problems: 0 within a family), and a
   tools/snapshot step if the hc step does not already cover it (it does once the fragment exists).
2. Consumer proof: libapparmor's Makefile.am protocol-table command from the local mirror source
   (~/src/liella-ops/tools/pkgsrc_root.sh), libniji vs stock; testcase_unix_02's expectation (`Protocol: ip`).
3. probes C and C++ 0 DIFF vs stock 2.39; GAPS-N's Go-dump order sweep (s13.d/90 problems) 0; header_check whole 0;
   plants (place_blocks, rank sort, enums sort, macro_order.py); direct gate; release note
   docs/release-notes.d/HEADERS-STAGE2-GAPS-S.md; decision row D-<section>.<n> for the family measure.

## Not to redo
The probe (table is committed); the alphabetical-to-rank change; the apparmor repro check.
