@@owns __CORRECT_ISO_CPP_WCHAR_H_PROTO
@@if wcschr
# ifdef __cplusplus
/* Tells the C++ library's <cwchar> that these overloads are declared here, so it declares none of its own in std
   (R-H2, D-X.169). */
#  define __CORRECT_ISO_CPP_WCHAR_H_PROTO 1
extern "C++" {
extern const wchar_t *wcschr (const wchar_t *, wchar_t) __NIJI_NOTHROW __asm__ ("wcschr") @@attrs(wcschr);
extern const wchar_t *wcsrchr (const wchar_t *, wchar_t) __NIJI_NOTHROW __asm__ ("wcsrchr") @@attrs(wcsrchr);
extern const wchar_t *wcspbrk (const wchar_t *, const wchar_t *) __NIJI_NOTHROW __asm__ ("wcspbrk") @@attrs(wcspbrk);
extern const wchar_t *wcsstr (const wchar_t *, const wchar_t *) __NIJI_NOTHROW __asm__ ("wcsstr") @@attrs(wcsstr);
extern const wchar_t *wmemchr (const wchar_t *, wchar_t, size_t) __NIJI_NOTHROW __asm__ ("wmemchr") @@attrs(wmemchr);
extern wchar_t *wcschr (wchar_t *, wchar_t) __NIJI_NOTHROW __asm__ ("wcschr") @@attrs(wcschr);
extern wchar_t *wcsrchr (wchar_t *, wchar_t) __NIJI_NOTHROW __asm__ ("wcsrchr") @@attrs(wcsrchr);
extern wchar_t *wcspbrk (wchar_t *, const wchar_t *) __NIJI_NOTHROW __asm__ ("wcspbrk") @@attrs(wcspbrk);
extern wchar_t *wcsstr (wchar_t *, const wchar_t *) __NIJI_NOTHROW __asm__ ("wcsstr") @@attrs(wcsstr);
extern wchar_t *wmemchr (wchar_t *, wchar_t, size_t) __NIJI_NOTHROW __asm__ ("wmemchr") @@attrs(wmemchr);
}
# else
extern wchar_t *wcschr (const wchar_t *, wchar_t) __NIJI_NOTHROW @@attrs(wcschr);
extern wchar_t *wcsrchr (const wchar_t *, wchar_t) __NIJI_NOTHROW @@attrs(wcsrchr);
extern wchar_t *wcspbrk (const wchar_t *, const wchar_t *) __NIJI_NOTHROW @@attrs(wcspbrk);
extern wchar_t *wcsstr (const wchar_t *, const wchar_t *) __NIJI_NOTHROW @@attrs(wcsstr);
extern wchar_t *wmemchr (const wchar_t *, wchar_t, size_t) __NIJI_NOTHROW @@attrs(wmemchr);
# endif
#endif

