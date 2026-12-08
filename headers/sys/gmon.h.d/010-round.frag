@@owns ROUNDDOWN ROUNDUP
@@if ROUNDDOWN
# define ROUNDDOWN(x, y) (((x) / (y)) * (y))
# define ROUNDUP(x, y) ((((x) + (y) - 1) / (y)) * (y))
#endif
