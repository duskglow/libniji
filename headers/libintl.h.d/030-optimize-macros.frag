/* gettext, dgettext, ngettext and dngettext: in C when the compiler optimizes (__OPTIMIZE__, with or without
   _FORTIFY_SOURCE) also macros that call dcgettext or dcngettext with a null domain where the function has none and
   the category LC_MESSAGES (5), each argument evaluated once, as gettext(3) defines them; not in C++ (black-box probe
   of the reference: the macro names at -O0 and -O2, C and C++, and the calls an -O2 program makes, interposed). The
   arguments are not parenthesized: a function argument needs none, and -Wformat-security through dcgettext's
   format_arg reports at the argument's own location, which a parenthesis spelled here would move into this header. */
@@when gettext function
# if defined __OPTIMIZE__ && !defined __cplusplus
#  define gettext(msgid) dcgettext ((const char *) 0, msgid, 5)
#  define dgettext(domain, msgid) dcgettext (domain, msgid, 5)
#  define ngettext(msgid1, msgid2, n) dcngettext ((const char *) 0, msgid1, msgid2, n, 5)
#  define dngettext(domain, msgid1, msgid2, n) dcngettext (domain, msgid1, msgid2, n, 5)
# endif
#endif
