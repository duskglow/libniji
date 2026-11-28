@@owns CCP_CODE CCP_ID CCP_LENGTH CCP_OPT_CODE CCP_OPT_LENGTH BSD_NBITS BSD_VERSION BSD_MAKE_OPT DEFLATE_SIZE DEFLATE_METHOD DEFLATE_MAKE_OPT
/* The CCP packet header and option fields (RFC 1962), the BSD-Compress option byte (RFC 1977: version in the high 3
   bits, code size in the low 5) and the Deflate window/method byte (RFC 1979). */
@@if CCP_CODE
# define CCP_CODE(dp) ((dp)[0])
# define CCP_ID(dp) ((dp)[1])
# define CCP_LENGTH(dp) (((dp)[2] << 8) + (dp)[3])
# define CCP_OPT_CODE(dp) ((dp)[0])
# define CCP_OPT_LENGTH(dp) ((dp)[1])
#endif
@@if BSD_NBITS
# define BSD_NBITS(x) ((x) & 0x1f)
# define BSD_VERSION(x) ((x) >> 5)
# define BSD_MAKE_OPT(v, n) (((v) << 5) | (n))
#endif
@@if DEFLATE_SIZE
# define DEFLATE_SIZE(x) (((x) >> 4) + 8)
# define DEFLATE_METHOD(x) ((x) & 0x0f)
# define DEFLATE_MAKE_OPT(w) ((((w) - 8) << 4) + 8)
#endif
