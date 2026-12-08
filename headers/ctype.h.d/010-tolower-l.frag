@@owns-macro __tolower_l __toupper_l
/* __tolower_l and __toupper_l: declared functions (the exports tolower_l and toupper_l call when the compiler
   optimizes; R-H7: postgresql-17), and in C when it optimizes (__OPTIMIZE__, with or without _FORTIFY_SOURCE) also
   macros that call them, as the reference's header shows them (black-box probe, -O0 and -O2, C and C++). */
@@when __tolower_l function
# if defined __OPTIMIZE__ && !defined __cplusplus
#  define __tolower_l(c, l) __tolower_l ((c), (l))
#  define __toupper_l(c, l) __toupper_l ((c), (l))
# endif
#endif
