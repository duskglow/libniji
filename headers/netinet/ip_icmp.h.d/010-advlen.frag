@@owns ICMP_ADVLEN ICMP_INFOTYPE
/* ICMP_ADVLEN: an error message's length with the quoted header and its first 8 data bytes (RFC 792).
   ICMP_INFOTYPE: the informational types (RFC 792, RFC 950, RFC 1256): echo and its reply, router advertisement and
   solicitation, timestamp, information and address-mask requests and their replies. */
@@if ICMP_ADVLEN
# define ICMP_ADVLEN(p) (8 + ((p)->icmp_ip.ip_hl << 2) + 8)
#endif
@@if ICMP_INFOTYPE
# define ICMP_INFOTYPE(type) ((type) == 0 || (type) == 8 || (type) == 9 || (type) == 10 || ((type) >= 13 && (type) <= 18))
#endif
