@@owns-macro isnan
/* isnan and isinf are also declared as functions above before these macros, so `&isinf` and `(isinf) (x)` reach the function. */
@@when isnan
# define isnan(x) __builtin_isnan (x)
#endif
