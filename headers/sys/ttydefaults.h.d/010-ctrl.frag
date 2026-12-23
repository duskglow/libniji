@@if CTRL
/* CTRL(c): control character for key c (c & 037), usable in #if and evaluating c once; guarded across headers. */
# ifndef __NIJI_D_CTRL
#  define __NIJI_D_CTRL 1
#  define CTRL(__c) ((__c) & 037)
# endif
#endif
