@@owns ETHER_IS_VALID_LEN
/* A frame length between ETHER_MIN_LEN and ETHER_MAX_LEN inclusive. */
@@if ETHER_IS_VALID_LEN
# define ETHER_IS_VALID_LEN(foo) ((foo) >= ETHER_MIN_LEN && (foo) <= ETHER_MAX_LEN)
#endif
