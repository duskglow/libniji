@@owns IP6OPT_TYPE
/* The action bits of an IPv6 option type (RFC 8200 section 4.2): the high two. */
@@if IP6OPT_TYPE
# define IP6OPT_TYPE(o) ((o) & 0xc0)
#endif
