@@if wcswcs
/* The XSI alias of wcsstr takes the same two overloads in C++. */
# ifdef __cplusplus
extern "C++" {
extern const wchar_t *wcswcs (const wchar_t *, const wchar_t *) __NIJI_NOTHROW __asm__ ("wcswcs") @@attrs(wcswcs);
extern wchar_t *wcswcs (wchar_t *, const wchar_t *) __NIJI_NOTHROW __asm__ ("wcswcs") @@attrs(wcswcs);
}
# else
extern wchar_t *wcswcs (const wchar_t *, const wchar_t *) __NIJI_NOTHROW @@attrs(wcswcs);
# endif
#endif

