---
section: changes
---
- **Headers:** about 120 public macros that programs written for the GNU C Library use are now defined: the wait-status
  macros through `<stdlib.h>`, `W_EXITCODE`/`W_STOPCODE`, the BSD `SIMPLEQ_*` queue, the `IPTOS_*`/`IPOPT_*` field
  macros, `ICMP_ADVLEN`, `ICMP_INFOTYPE`, `GROUP_FILTER_SIZE`/`IP_MSFILTER_SIZE`, the `DT_*TAGIDX` ELF macros, the
  `<sys/quota.h>` block conversions, the `<net/ppp-comp.h>` option macros, `DL_CALL_FCT`, the resolver's `p_*`, `fp_*`,
  `sym_*` and `res_*` names, and the `<values.h>` constants. `<netinet/ip.h>`, `<net/route.h>`, `<netpacket/packet.h>`,
  `<net/ppp_defs.h>`, `<utmpx.h>`, `<net/if_ppp.h>` and `<net/if_shaper.h>` no longer define the `<stdint.h>`,
  `<endian.h>`, `<sys/select.h>` and (in strict C) `<sys/socket.h>` macros they did not need.
- **Headers:** more public structure types of the reference are defined, with its layouts: the MIPS ELF records
  of `<elf.h>` (`Elf32_RegInfo`, `Elf32_gptab`, `Elf_MIPS_ABIFlags_v0`, `Elf_Options`, `Elf_Options_Hw`), the token
  ring, shaper, IUCV, packet-socket and FDDI headers' structures, `struct r_debug_extended`, the TSIG records and
  `_ns_flagdata` of `<arpa/nameser.h>`, and `struct gaih_addrtuple` of `<nss.h>`. `<netatalk/at.h>` gives the
  kernel's AppleTalk structures and constants (`ATADDR_*`, `SIOCATALKDIFADDR`), and `struct r_debug`'s `r_state` is
  an enumeration, with `RT_CONSISTENT`, `RT_ADD` and `RT_DELETE` (C++: `r_debug::RT_ADD`).
