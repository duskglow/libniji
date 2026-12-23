@@if CCEQ
/* CCEQ(val, c): true if control character c equals val and val is not _POSIX_VDISABLE (from <unistd.h>). */
# define CCEQ(__v, __c) ((__c) == (__v) && (__v) != _POSIX_VDISABLE)
#endif
