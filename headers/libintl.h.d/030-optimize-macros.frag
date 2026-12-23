/* In optimized C builds (__OPTIMIZE__), expand gettext, dgettext, ngettext and dngettext to dcgettext/dcngettext
   with LC_MESSAGES (5). Arguments are left unparenthesized so -Wformat-security diagnostics point at the caller. */
@@when gettext function
# if defined __OPTIMIZE__ && !defined __cplusplus
#  define gettext(msgid) dcgettext ((const char *) 0, msgid, 5)
#  define dgettext(domain, msgid) dcgettext (domain, msgid, 5)
#  define ngettext(msgid1, msgid2, n) dcngettext ((const char *) 0, msgid1, msgid2, n, 5)
#  define dngettext(domain, msgid1, msgid2, n) dcngettext (domain, msgid1, msgid2, n, 5)
# endif
#endif
