# HEADERS-STAGE2-GAPS-Q: handoff (leg 1)

Branch task/headers-stage2-gaps-q, cut from origin/next 1df640847, no merge. Role shiki:~/w/sh1. Job scripts and
outputs in shiki:~/work/headers-stage2-gaps-q/ (sweep.sh, pat.py = sweep grouped by configuration set, probe1.sh =
header_probe --names, values1.sh = type_probe --retry-missing, kinds.py = function-like or object-like from names
only, fnprobe.c + fnprobe_w.c + fnrun.sh = the behaviour probes, summ.py, proof.sh, hcq.sh = the fragment alone).
Plants: handoff/HEADERS-STAGE2-GAPS-Q-plants.txt. Coordinator note #8896: order by observable effect (missing names
code uses; strict-mode leaks; form-only; then the structs); keep the sched_attr 2.41 family.

## Done (commit 9c7f42cfc)
* spec/tools/fnmacro_sweep.py --all: every non-reserved macro name of both kinds, KIND lines (fn vs object).
  Baseline sw0 on next: 676 names (220 DROPPED, 451 EXTRA, 4 KIND). After (p3): 105 DROPPED, 430 EXTRA, 4 KIND
  names; 893 header-name pairs fixed, 2 new (ETHER_IS_VALID_LEN in strict modes of the if_ether.h leak below).
* Missing names added (visibility rows spliced from hp1, values from val1, definitions from the probes; the list is
  in the commit message). Function-like: values and result size/signedness from fnprobe.c, 0 DIFF C -O0/-O2/C++.
  The resolver names need headers/reserved.tsv `emit` rows for their __* targets (the generator omits `__*`).
* Leaks stopped: stdint.h via netinet/ip.h, net/route.h, netpacket/packet.h; sys/types.h (endian, select) via
  netpacket/packet.h, net/ppp_defs.h, utmpx.h; sys/socket.h via net/if_ppp.h, net/if_shaper.h in strict C.
* header_check fragment s13.d/c0-stage2-gaps-q.py (581 units, 0 failed); whole header_check 0 failed of 26587.
* DL_CALL_FCT is the plain call `((*(fctp)) args)` (libniji has no per-call profiling of loaded objects).

## Not done (named follow-up list: class, count, effect)
1. Items 2 and 3 of the brief: GAPS-O's 19 struct types + RT_ADD/RT_CONSISTENT/RT_DELETE (r_debug's member
   enumeration) + moving struct gaih_addrtuple into layouts.tsv/visibility.tsv. NOT STARTED. hp1 already holds
   their visibility rows (shiki:~/work/headers-stage2-gaps-q/hp1/visibility.tsv: 19 struct, 19 typedef, 3
   enumerator, _ns_flagdata object). Method: handoff/HEADERS-STAGE2-GAPS-O.md "public, NOT YET". Generator note:
   aggregates.rs emits `enum <anon>` members as `unsigned int`; an enumerators.tsv tag for the member (e.g.
   `member struct r_debug.r_state`) and an `enum { ... } r_state;` emission there gives C file-scope and C++
   class-scope enumerators, as the reference (GAPS-O handoff).
2. Strict-mode leak, netinet/ether.h + netinet/if_ether.h (~350 names: sys/socket.h, net/if_arp.h, net/ethernet.h,
   stdint.h): stock shows only the kernel ETH_* there without __USE_MISC. Tried `#ifdef __USE_MISC` around the
   includes: the generator then re-emits the included names in if_ether.h (DUP failures, struct ethhdr redefined).
   Needs a generator construct for a conditional include whose names are not re-emitted. Effect: a strict-C program
   that defines AF_*/ARPHRD_*/ETHERTYPE_* itself and includes <netinet/if_ether.h>.
3. libintl.h at -O2 (27 LC_* names + NULL): the reference includes <locale.h> in an optimizing C compile, not C++;
   libniji keys it on the fortify configurations (the probe table's only -O2 ones; GAPS-P cause (a)). Effect small.
4. Unvalued object-like names (21): ARCINDEX, ICMP_TSLEN, RTMSG_ACK, SCM_SRCRT, SHAPER_BURST, SHAPER_LATENCY,
   SIOCATALKDIFADDR, net/if_slip.h SIOC* (6), netrose/rose.h SIOC* (8): aliases of names the header itself does not
   define; need spelling probes (identical-redefinition, exit status only). ATADDR_* (4): the generator has no
   literal form for unsigned char/short (macro-spellings.tsv row or a cast form).
5. Form-only (class 3; member names compile the same code): si_* (12, sys/pidfd.h), sigev_notify_* (aio.h,
   netdb.h), sched_priority, ss_name/ss_speed, sipx_action, nsaddr, direct (sys/dir.h), dq_* (9, sys/quota.h); and
   EXTRA sa_handler/sa_sigaction in posix1/posix2/xopen (6 headers). Match only where an #ifdef in real code tests one.
6. Others (missing): gnu/lib-names.h LD_SO, LIBGCC_S_SO, LIBNSS_*_SO (8; needs a decision on the sonames libniji
   ships), NL_LOCALE_NAME (needs nl_langinfo support of the item), NSS_DECLARE_MODULE_FUNCTIONS, CLK_TCK (old POSIX
   levels), INITQFNAMES, HOST_STACK_END_ADDR/HOST_TEXT_START_ADDR, La_x32_regs/La_x32_retval, HISTCOUNTER,
   PTR_INT_TYPE, ARGP_EI.
7. KIND (4): GETLONG/GETSHORT/PUTLONG/PUTSHORT (arpa/nameser.h, resolv.h). EXTRA SYS_listmount, SYS_lsm_* (3),
   SYS_statmount: newer than the reference host's kernel headers (check against the syscall table's policy).
   Kept: the sched_attr 2.41 family (13, coordinator #8896).

## Next step
Check gate1/plants1 (labels below) on 9c7f42cfc; fix what they find. Then item 1 of the list (structs): add the 19
types to abi_extract.py TYPES/HEADERS, run --layouts-only on shiki, take only their rows, typedefs.tsv rows, splice
hp1's struct/typedef/enumerator rows, extend aggregates.rs for the member enumeration, move gaih_addrtuple out of
headers/nss.h.in. Rerun proof.sh (sweep, probes, header_check) and the fragment.
Jobs of leg 1 on shiki: headers-stage2-gaps-q-gate1 (code head 9c7f42cfc: 7 suites, 743 passed), headers-stage2-gaps-q-plants3 (14/14 CAUGHT). SUPERSEDED: plants1 (refused: a | in a pattern), plants2 (one WARN-NO-MSG, plant retargeted).
