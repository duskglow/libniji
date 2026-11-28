# HEADERS-STAGE2-GAPS-Q: handoff (leg 2)

Branch task/headers-stage2-gaps-q, cut from origin/next 1df640847, no merge. Role shiki:~/w/sh1. Job scripts and
outputs in shiki:~/work/headers-stage2-gaps-q/ (leg 1: sweep.sh, pat.py, probe1.sh, values1.sh, fnprobe*.c,
fnrun.sh, proof.sh `<run>` = gen + widened sweep + behaviour probes + header_check whole; leg 2: ax/ = abi_extract
--layouts-only in a scratch copy of spec/, tp2/ = type_probe of the new types, stprobe.c + strun.sh = the layout probe
stock vs libniji, regen.sh = headers-gen + stubs and the files they touched). Plants: handoff/HEADERS-STAGE2-GAPS-Q-plants.txt
(leg 1), handoff/HEADERS-STAGE2-GAPS-Q-plants2.txt (leg 2). Coordinator note #8896: order by observable effect (missing
names code uses; strict-mode leaks; form-only; then the structs); keep the sched_attr 2.41 family.

## Done
* Leg 1 (9c7f42cfc): widened sweep `fnmacro_sweep.py --all`; about 120 missing public macros added; leaks of
  <stdint.h>, <endian.h>, <sys/select.h>, strict <sys/socket.h> stopped; fragment s13.d/c0-stage2-gaps-q.py.
* Leg 2 (cc332d572, a278c9844, 91a528491, then the kernel typedef visibility rows): brief items 2 and 3. GAPS-O's 19 types + _ns_flagdata + gaih_addrtuple from
  abi_extract.py rows (TYPES/HEADERS extended; only their rows spliced: a fresh run differs elsewhere), hp1
  visibility rows, type_probe typedefs.tsv rows; crates/abi layout.rs regenerated (abi-gen). gaih_addrtuple is no
  longer hand-written in nss.h.in. RT_CONSISTENT/RT_ADD/RT_DELETE: abi_extract tags an unnamed enumeration of a
  named struct's member `member struct TAG.MEMBER` (enumerators.tsv); aggregates.rs declares it in the member
  (`enum { ... } r_state;`), headers.rs emits its enumerators nowhere else: C file scope, C++ r_debug:: scope, as
  stock. <netatalk/at.h> includes <linux/atalk.h> (stock's struct sockaddr_at has the kernel's member types; also
  gives ATADDR_* and SIOCATALKDIFADDR, leg 1's item 4 for those 5 names). GAPS-O fragment: NOT_YET empty,
  TYPES_SHIPPED + the 16 struct tags (Go dump sizes). Release note in fragment form (leg 1's lacked front matter).
* Proof leg 2 (run p4 on shiki): layout probe of every member of the 21 types + RT_* + ATADDR_*, stock vs libniji,
  C gnu17 -O0/-O2, c11, C++ gnu++17, c++11: identical. Sweep DROPPED 8527 -> 8112 (COMPILE 83, EXTRA unchanged,
  the 83 COMPILE units as in leg 1). Behaviour probes 0 DIFF. header_check whole 0 failed of 27285. precheck green.

## Not done (sweep p4: shiki:~/work/headers-stage2-gaps-q/p4-pat.txt, by class and effect)
1. Strict-mode leak, netinet/ether.h + netinet/if_ether.h (~350 names + 33 C2x *_WIDTH): needs a generator
   construct for a conditional include whose names are not re-emitted (tried `#ifdef __USE_MISC` around the
   includes in leg 1: DUP failures, struct ethhdr redefined). Largest remaining class.
2. libintl.h at -O2 (LC_* 27 + NULL): the reference includes <locale.h> in an optimizing C compile, not C++; libniji
   keys it on the fortify configurations. Small effect.
3. Unvalued: ARCINDEX, ICMP_TSLEN, RTMSG_ACK, SCM_SRCRT (7 headers), SHAPER_BURST/LATENCY, net/if_slip.h SIOC* (6),
   netrose/rose.h SIOC* (8): aliases of names the header does not define; need identical-redefinition probes.
4. Form-only member macros (si_*, sigev_notify_*, sched_priority, ss_name/ss_speed, sipx_action, nsaddr, direct,
   dq_*; EXTRA sa_handler/sa_sigaction in posix1/posix2/xopen of arpa/nameser.h): match only where real code
   #ifdef-tests one.
5. Need a decision: gnu/lib-names.h LD_SO, LIBGCC_S_SO, LIBNSS_*_SO (8: which sonames libniji ships);
   SYS_listmount/SYS_lsm_*/SYS_statmount EXTRA (newer than the reference's kernel headers); KIND
   GETLONG/GETSHORT/PUTLONG/PUTSHORT. Others missing: NL_LOCALE_NAME, NSS_DECLARE_MODULE_FUNCTIONS, CLK_TCK (old
   POSIX levels), INITQFNAMES, HOST_STACK_END_ADDR/HOST_TEXT_START_ADDR, La_x32_regs/La_x32_retval, HISTCOUNTER,
   PTR_INT_TYPE, ARGP_EI.

## Next step
Check gate2/plants4 (below) if not yet read. Then item 1 (the generator construct for the ether.h include), then 3,
by effect; item 5 as RULING NEEDED lines with a recommendation. After each change: proof.sh, regen.sh (commit the
libc-include files rsync -c brings back), precheck, gate, plants.
Jobs of leg 2 on shiki (final head, the commit holding this note): headers-stage2-gaps-q-gate3,
headers-stage2-gaps-q-plants5 (handoff/HEADERS-STAGE2-GAPS-Q-plants2.txt). SUPERSEDED: gate2 (a278c9844: the rows
test lacked __u8/__be16/__kernel_sa_family_t typedefs.tsv rows and declared RT_* alone; fixed in 91a528491), plants4
(a278c9844: 3 CAUGHT, q-member-skip WARN-NO-MSG, retargeted at Gen::item via the rows test). Leg 1: gate1, plants3
(9c7f42cfc). Leg-1 plants (plants.txt) touch code this leg did not change.
