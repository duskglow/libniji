"""Slice 13 checks: stage2-gaps-p (header_checks/s13.d/, loaded after s13.py by spec/tools/header_check.py;
header_checks/README.md). Yohane's R-H7 on snapshot-2026-11-28.1 (HEADERS-STAGE2-GAPS-P; black-box probes of the
reference, no header text read): the function-like macros a header defines over public function names, per language
and per whether the compiler optimizes (__OPTIMIZE__) or the C++ library asks for no ctype macros (__NO_CTYPE), and
struct gaih_addrtuple and the __nss_configure_lookup prototype of <nss.h>.

A unit cannot change the optimization level of its configuration, so the __OPTIMIZE__ units define the macro
themselves before the first header, as -O2 predefines it. The whole-class comparison against the reference (every
public header, C and C++, -O0 and -O2, with the C++ library's directories first) is spec/tools/fnmacro_sweep.py, run
on the reference host (expected 0).
"""
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
from header_check import expand  # noqa: E402

HEADERS = "#include <stdio.h>\n#include <ctype.h>\n#include <libintl.h>\n#include <netinet/in.h>\n#include <signal.h>\n"
# Defined (1) or not (0) in an optimizing C, an optimizing C++, and with __NO_CTYPE in either.
OPT_C = {"tolower": 1, "toupper": 1, "gettext": 1, "dgettext": 1, "ngettext": 1, "dngettext": 1, "htonl": 1,
         "ntohs": 1}
OPT_C_MISC = {"fwrite_unlocked": 1, "fread_unlocked": 1, "tolower_l": 1, "toupper_l": 1}
OPT_CXX = {"fwrite_unlocked": 0, "fread_unlocked": 0, "tolower_l": 0, "toupper_l": 0, "tolower": 0, "gettext": 0,
           "ngettext": 0, "htonl": 1, "htons": 1}
NO_CTYPE = {"isalnum_l": 0, "isxdigit_l": 0, "isascii": 0, "toascii": 0, "isascii_l": 0, "toascii_l": 0, "_tolower": 0,
            "_toupper": 0}
NO_CTYPE_C = {"isalpha": 0, "isblank": 0, "tolower": 0, "toupper": 0}
MISC = {"isascii_l": 1, "toascii_l": 1, "sigmask": 1, "isalnum_l": 1}
STRICT_C = {"isascii_l": 0, "toascii_l": 0, "sigmask": 0, "fwrite_unlocked": 0, "fread_unlocked": 0}


def _expect(want):
    out = []
    for n, v in sorted(want.items()):
        out.append(f"#if{'n' if v else ''}def {n}\n#error \"{n} {'not ' if v else ''}a macro here\"\n#endif\n")
    return "".join(out)


GAIH = """#include <nss.h>
#include <stddef.h>
#include <stdint.h>
typedef char niji_gaih[sizeof (struct gaih_addrtuple) == 40 && __alignof__ (struct gaih_addrtuple) == 8
  && offsetof (struct gaih_addrtuple, next) == 0 && offsetof (struct gaih_addrtuple, name) == 8
  && offsetof (struct gaih_addrtuple, family) == 16 && offsetof (struct gaih_addrtuple, addr) == 20
  && sizeof (((struct gaih_addrtuple *) 0)->addr) == 16 && offsetof (struct gaih_addrtuple, scopeid) == 36 ? 1 : -1];
static struct gaih_addrtuple niji_t = { &niji_t, (char *) 0, 2, { 1, 2, 3, 4 }, 5U };
typedef char niji_gaih_scope[sizeof (niji_t.scopeid) == sizeof (uint32_t) && sizeof (niji_t.family) == sizeof (int) ? 1 : -1];
int niji_nss_call (void) { return __nss_configure_lookup ("hosts", "files"); }
int (*niji_nss_ptr) (const char *, const char *) = __nss_configure_lookup;
"""
GAIH_CXX = GAIH
VALUES = """#include <ctype.h>
#include <locale.h>
int niji_ascii_l (locale_t l) { return isascii_l (65, l) + isascii_l (200, l) + toascii_l (200, l); }
"""


def units(ctx):
    """No spec clause beyond the reference's headers and gettext(3) (HEADERS-STAGE2-GAPS-P): (1) an optimizing C
    compile shows tolower, toupper, the gettext family and htonl as macros, and fread_unlocked, fwrite_unlocked,
    tolower_l and toupper_l where __USE_MISC is; an optimizing C++ compile shows none of those but the byte-order ones
    (R-H7: llvm-19's own C++ fwrite_unlocked); (2) __NO_CTYPE (libstdc++'s configuration) removes every
    classification macro, C and C++; (3) isascii_l, toascii_l and sigmask are macros where __USE_MISC is, not in
    strict C, isascii_l and toascii_l usable as int expressions; (4) struct gaih_addrtuple's layout, and <nss.h> declares
    __nss_configure_lookup as int (const char *, const char *) in every configuration (black-box probe; rpcbind calls
    it, HEADERS-NSS-CONFIGURE-LOOKUP). Defects: a macro keyed on _FORTIFY_SOURCE or on neither language, a macro over a
    C++ program's own function, __NO_CTYPE ignored, a missing macro, a member moved, a missing or changed prototype."""
    shown = {}
    for r in ctx.vis:
        shown.setdefault((r["header"], r["name"]), set()).update(expand(r["configs"], ctx.ids))
    every = shown.get(("stdio.h", "printf"), set())
    misc = shown.get(("stdio.h", "fwrite_unlocked"), set())
    out = []
    for cid in sorted(every):
        cxx = cid.startswith("cxx")
        if cxx:
            out.append((cid, "GAPS-P optimizing C++", "#define __OPTIMIZE__ 1\n" + HEADERS + _expect(OPT_CXX)))
            out.append((cid, "GAPS-P gaih_addrtuple", GAIH_CXX))
        else:
            want = dict(OPT_C, **(OPT_C_MISC if cid in misc else {}))
            if cid.startswith("fortify"):
                want.pop("fread_unlocked", None)  # the checking inline function there, no macro
            out.append((cid, "GAPS-P optimizing C", "#define __OPTIMIZE__ 1\n" + HEADERS + _expect(want)))
            out.append((cid, "GAPS-P __NO_CTYPE C", "#define __NO_CTYPE 1\n" + HEADERS + _expect(dict(NO_CTYPE, **NO_CTYPE_C))))
            out.append((cid, "GAPS-P gaih_addrtuple", GAIH))
            if cid not in misc and cid.startswith("c") and not cid.startswith("cxx"):
                out.append((cid, "GAPS-P strict C", "#define __OPTIMIZE__ 1\n" + HEADERS + _expect(STRICT_C)))
        if cid in misc:
            out.append((cid, "GAPS-P misc macros", HEADERS + _expect(MISC)))
            out.append((cid, "GAPS-P isascii_l values", VALUES))
        if cxx:
            out.append((cid, "GAPS-P __NO_CTYPE C++", "#define __NO_CTYPE 1\n" + HEADERS + _expect(NO_CTYPE)))
    return out
