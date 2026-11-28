@@owns ETHER_MAP_IP_MULTICAST ETHER_IS_VALID_LEN
/* The Ethernet group address of an IPv4 multicast address (RFC 1112 section 6.4): 01:00:5e, then the address's low
   23 bits. `ipaddr` points to a struct in_addr, `enaddr` to six bytes. */
@@if ETHER_MAP_IP_MULTICAST
# define ETHER_MAP_IP_MULTICAST(ipaddr, enaddr) \
  do { const unsigned char *__ip = (const unsigned char *) (ipaddr); unsigned char *__ea = (unsigned char *) (enaddr); \
       __ea[0] = 0x01; __ea[1] = 0x00; __ea[2] = 0x5e; __ea[3] = __ip[1] & 0x7f; __ea[4] = __ip[2]; __ea[5] = __ip[3]; } while (0)
#endif
