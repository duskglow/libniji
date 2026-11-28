@@owns IPTOS_TOS IPTOS_PREC IPTOS_DSCP IPTOS_ECN IPTOS_CLASS IPOPT_COPIED IPOPT_CLASS IPOPT_NUMBER
/* The fields of the type-of-service octet (RFC 1349: precedence 0xe0, TOS 0x1e; RFC 2474 DSCP 0xfc, RFC 3168 ECN
   0x03, the class selector 0xe0) and of an option type (RFC 791: copied 0x80, class 0x60, number 0x1f). */
@@if IPTOS_TOS
# define IPTOS_TOS(tos) ((tos) & 0x1e)
# define IPTOS_PREC(tos) ((tos) & 0xe0)
# define IPTOS_DSCP(x) ((x) & 0xfc)
# define IPTOS_ECN(x) ((x) & 0x03)
# define IPTOS_CLASS(class) ((class) & 0xe0)
# define IPOPT_COPIED(o) ((o) & 0x80)
# define IPOPT_CLASS(o) ((o) & 0x60)
# define IPOPT_NUMBER(o) ((o) & 0x1f)
#endif
