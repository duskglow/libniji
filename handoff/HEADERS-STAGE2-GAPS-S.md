# HEADERS-STAGE2-GAPS-S: handoff (leg 2, final)

Branch task/headers-stage2-gaps-s, cut from origin/next 580cff740, no merge. Code head 6f1c3fdac (gate2, plants2 and
hc3 ran on it); the commit after it holds only this note and the report. Role keke:~/w/n1. Job scripts and
outputs: keke:~/work/headers-stage2-gaps-s/ (gen.sh RUN = headers-gen + sweep + distinct.py; show.py / dbg.py HEADER
CFG [NAME...]; aaproof.py TREE OUT = the apparmor consumer proof; apparmor-src/ = apparmor 4.1.0 from the mirror).

## What the branch does
* spec/abi/macro-order.tsv (probe of the reference, names and order only; leg 1) and spec/tools/macro_order.py
  (`probe`, `sweep [--header H]...`).
* headers-gen: `@@emit` sorts macros by rank; `@@enum`'s self-naming macros are placeable blocks (top level only);
  `@@place NAME` ... `@@end` blocks go before the first emitted macro ranked after NAME (else after the last ranked
  before it or named by it); GAPS-N's rule now DELAYS the naming macro (min-index topological order) instead of
  moving the named one up, and an unranked named macro (a kernel header's ETH_ALEN) moves up to just before its user.
  macro_order.expected models the same rule.
* Templates: @@place in netinet/in.h, signal.h (incl. si_status .. si_arch), pthread.h, dlfcn.h, netdb.h (h_addr,
  h_errno), net/route.h, scsi/sg.h, sys/mtio.h, arpa/telnet.h (SLC_NAMES block holds its `#ifdef` switch test),
  fmtmsg.h (MM_NULL*), regex.h (RE_TRANSLATE_TYPE), thread_db.h (TD_SIGNO_MASK); resolv.h's two rename fragments are
  one, in rank order (both conditions were `#if 1`).
* header_check fragment spec/tools/header_checks/s13.d/d0-stage2-gaps-s.py: the sweep (0 within a family) plus a
  negative control (synthetic <netinet/in.h> with IPPROTO_HOPOPTS before IPPROTO_IP must be reported). It runs in
  header_check, so tools/snapshot's header_check step reruns it; no separate snapshot step added.
* Decision D-X.183 (the family measure), docs/release-notes.d/HEADERS-STAGE2-GAPS-S.md, plants file
  handoff/HEADERS-STAGE2-GAPS-S-plants.txt.

## Numbers
* Sweep (9204 sequences: every public header alone x accepted configurations, C and C++): within a family
  879015 (alphabetical) -> 899 (leg 1) -> 0. Between any two names (not blocking: cross-header interleaving) 33290.
* header_check whole (hc2, 4943153b5): 0 failed of 28544 (features forms 211 headers, 0 differ; aliases 0 differences; GAPS-N's
  Go-dump and order checks inside it).
* libapparmor 4.1.0 af_protos.h (Makefile.am rule): identical to stock, 35 lines; first-match lookup identical for
  all 34 numbers; protocol 0 -> `ip` (testcase_unix_02.out `Protocol: ip`). Yohane's repro first lines = stock's.

## Plants
handoff/HEADERS-STAGE2-GAPS-S-plants.txt, commands `header_check.py --only "macro order"` (the fragment's problems_title and
unit): a `header_checks/s13.d/<file>` command is not recognised as product-free, so it rebuilt the products per
plant (plants1, superseded; it also exited 0 on FAIL, fixed).

## Decisions in force
"A package could read" = relative order of one family's names in one header (D-X.183). Not blocking: order across
families and where an included header's block lands.

## Open / not to redo
Nothing open on the story. Do not redo the probe (table committed) or the consumer proof.
