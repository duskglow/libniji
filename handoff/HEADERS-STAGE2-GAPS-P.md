# HEADERS-STAGE2-GAPS-P: handoff (run 1)

Branch task/headers-stage2-gaps-p, cut from origin/next f0c1efbf5, no merge. Role shiki:~/w/sh1. Job scripts in
shiki:~/work/headers-stage2-gaps-p/ (fmdiff.py = the sweep before it became spec/tools/fnmacro_sweep.py, sweep.sh,
percfg.py, yohane.sh = Yohane's nine-header unit, proof.sh). Plants: handoff/HEADERS-STAGE2-GAPS-P-plants.txt.

## Item 1: function-like macros over function names (done)
Method: `gcc -E -dM` function-like macro NAMES only (never bodies), every public header both trees have, every
ftm-configs id at -O0 and -O2 (`-U_FORTIFY_SOURCE`: the Ubuntu reference compiler predefines it at -O2), C++ and C
under _FORTIFY_SOURCE=2/3, C++ units with libstdc++'s directories first (as a real C++ build: libstdc++'s
os_defines.h defines `__NO_CTYPE`, which is why Yohane saw no is*_l/isascii in C++). Then black-box probes per name.
Causes: (a) the probe tables' only -O2 configurations are the fortify ones, so the generator keyed __OPTIMIZE__
macros on `__NIJI_FORTIFY` and on neither language; (b) `__NO_CTYPE` ignored; (c) macros missing.
Fix: generator `@@when NAME KIND` (condition of the name's row of that kind); templates test __OPTIMIZE__,
__cplusplus, __NO_CTYPE inside. resolv.h before stdio.h suppresses stdio's -O2 macros (reference include-order
behaviour, `__NIJI_STDIO_NO_OPT_MACROS`). stdbit.h's 70 self-macros now function-like.
Check: spec/tools/fnmacro_sweep.py (class = names with a function row in visibility.tsv + sigmask, isascii_l,
toascii_l; run on the reference host; exit 0 = none) and header_check fragment s13.d/b0-stage2-gaps-p.py.
Sweep before 7345 EXTRA / 15101 DROPPED (all classes, non-reserved); class after: 0 of 20086 units.

## Outside this class (not fixed; follow-up story)
Uppercase/leakage function-like macros differ (sw1: e.g. CMSG_* and INT8_C..UINTMAX_C shown by netinet/ether.h,
net/if_ppp.h, net/route.h, netinet/ip.h; be16toh..le64toh by netpacket/packet.h, net/ppp_defs.h, utmpx.h; missing
DT_*TAGIDX, EF_ARM_EABI_VERSION, PPC64_LOCAL_ENTRY_OFFSET (elf.h), IPTOS_*/IPOPT_* (netinet/ip.h), ICMP_ADVLEN,
ICMP_INFOTYPE, IP6OPT_TYPE, RT_ADDRCLASS/RT_LOCALADDR/RT_TOS, ETHER_IS_VALID_LEN, ETHER_MAP_IP_MULTICAST,
GROUP_FILTER_SIZE/IP_MSFILTER_SIZE, WIFSIGNALED/WIFSTOPPED via stdlib.h/math.h, W_EXITCODE/W_STOPCODE, DL_CALL_FCT,
NL_LOCALE_NAME, NSS_DECLARE_MODULE_FUNCTIONS, ROUNDDOWN/ROUNDUP (sys/gmon.h), SIMPLEQ_* (sys/queue.h), ppp-comp.h's
BSD_*/CCP_*/DEFLATE_*, sys/quota.h btodb/dbtob/dqoff/fs_to_dq_blocks, extra GETLONG/GETSHORT/PUTLONG/PUTSHORT in
arpa/nameser.h). Rerun: `python3 spec/tools/fnmacro_sweep.py --all --inc libc-include --work DIR` on the reference.
sys/vm86.h compiles in libniji where the reference's refuses x86-64 (printed by the tool, not counted).

## Item 2: struct gaih_addrtuple (done)
Hand-written in headers/nss.h.in (every configuration, C and C++), layout from a black-box offsetof/sizeof/type
probe: 40/8; next 0, name 8 (char *), family 16 (int), addr 20 (uint32_t[4]), scopeid 36 (uint32_t). Not yet in
layouts.tsv/visibility.tsv (header_check unit "GAPS-P gaih_addrtuple" checks it instead).

## Not done
* Item 3 (GAPS-O's 19 other struct types, RT_ADD/RT_CONSISTENT/RT_DELETE): not started (budget). Method unchanged:
  handoff/HEADERS-STAGE2-GAPS-O.md "public, NOT YET".
* Unit compiles: llvm-19 vfprintf_internal.h and systemd 257 test-nss-hosts.c were NOT compiled (need the package
  sources through tools/pkgsrc_root.sh and, for systemd, a configured tree). The proxy: Yohane's nine-header unit,
  C++ -O2, shows no fwrite_unlocked macro.

## Next step
Land through the train if the jobs are green (code head 79df43626; jobs gate4, plants4; proof4 = sweep and header_check). Lesson: a macro argument
parenthesized in the header moves a diagnostic location into the system header (gcc then suppresses
-Wformat-security): s19 attr_probe caught it for the gettext family. Next story: item 3 + the gaih_addrtuple table rows + the two unit
compiles as jobs (keke has an extracted systemd 257.13 tree from GAPS-L) + the uppercase class above.
