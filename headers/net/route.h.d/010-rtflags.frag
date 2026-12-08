@@owns RT_TOS RT_ADDRCLASS RT_LOCALADDR
/* RT_TOS: the TOS bits a route matches; RT_ADDRCLASS: the address-class bits of the route flags (bit 23 up);
   RT_LOCALADDR: the class of a local interface address (RTF_LOCAL with RTF_INTERFACE, nothing else). */
@@if RT_TOS
# define RT_TOS(tos) ((tos) & 0x1e)
# define RT_ADDRCLASS(flags) ((unsigned int) (flags) >> 23)
# define RT_LOCALADDR(flags) (((flags) & 0xf8000000u) == 0xc0000000u)
#endif
