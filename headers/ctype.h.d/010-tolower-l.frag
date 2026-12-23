@@owns-macro __tolower_l __toupper_l
/* __tolower_l and __toupper_l: underlying locale case-conversion functions, also called by the optimized C macros
   for tolower_l and toupper_l. */
@@when __tolower_l function
# if defined __OPTIMIZE__ && !defined __cplusplus
#  define __tolower_l(c, l) __tolower_l ((c), (l))
#  define __toupper_l(c, l) __toupper_l ((c), (l))
# endif
#endif
