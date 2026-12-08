---
order: 3280
---
area: `__names[LC_ALL]` (slot 6) of `struct __locale_struct`
libniji: The slot holds the name of the object's `LC_CTYPE`, a valid string in every `locale_t`, so a reader that takes the slot for the locale's name gets one.
glibc: The slot holds the string `"C"` in an object made by one `newlocale` of all categories (`C`, `C.UTF-8` and `en_US.UTF-8` alike) and a null pointer in an object built from several `newlocale` calls and in the `duplocale` of `LC_GLOBAL_LOCALE` (black-box probe).
decision: D-7.25; compat flag COMPAT-45 (registered, not implemented)
clauses: no clause ID
