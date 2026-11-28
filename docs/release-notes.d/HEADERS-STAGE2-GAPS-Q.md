* Headers: about 120 public macros that programs written for the GNU C Library use are now defined: the wait-status
  macros through `<stdlib.h>`, `W_EXITCODE`/`W_STOPCODE`, the BSD `SIMPLEQ_*` queue, the `IPTOS_*`/`IPOPT_*` field
  macros, `ICMP_ADVLEN`, `ICMP_INFOTYPE`, `GROUP_FILTER_SIZE`/`IP_MSFILTER_SIZE`, the `DT_*TAGIDX` ELF macros, the
  `<sys/quota.h>` block conversions, the `<net/ppp-comp.h>` option macros, `DL_CALL_FCT`, the resolver's `p_*`, `fp_*`,
  `sym_*` and `res_*` names, and the `<values.h>` constants. `<netinet/ip.h>`, `<net/route.h>`, `<netpacket/packet.h>`,
  `<net/ppp_defs.h>`, `<utmpx.h>`, `<net/if_ppp.h>` and `<net/if_shaper.h>` no longer define the `<stdint.h>`,
  `<endian.h>`, `<sys/select.h>` and (in strict C) `<sys/socket.h>` macros they did not need.
