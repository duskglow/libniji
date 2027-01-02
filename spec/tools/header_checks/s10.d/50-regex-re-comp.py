"""Slice 10 checks: <regex.h> and <re_comp.h> expose re_comp and re_exec only when _REGEX_RE_COMP is defined.

Spec clause: s14_9_c_3 (BSD regular expression interface, re_comp(3)).
"""

HIDDEN_REGEX = """#include <regex.h>
extern int re_comp;
extern int re_exec;
"""

HIDDEN_RE_COMP = """#include <re_comp.h>
extern int re_comp;
extern int re_exec;
"""

ENABLED_REGEX = """#define _REGEX_RE_COMP
#include <regex.h>
char *(*niji_re_comp_fn) (const char *) = &re_comp;
int (*niji_re_exec_fn) (const char *) = &re_exec;
int niji_re_comp_call (const char *p, const char *s);
int niji_re_comp_call (const char *p, const char *s) {
  char *m = re_comp (p);
  return m ? 0 : re_exec (s);
}
"""

ENABLED_RE_COMP = """#define _REGEX_RE_COMP 1
#include <re_comp.h>
char *(*niji_re_comp_fn) (const char *) = &re_comp;
int (*niji_re_exec_fn) (const char *) = &re_exec;
int niji_re_comp_call (const char *p, const char *s);
int niji_re_comp_call (const char *p, const char *s) {
  char *m = re_comp (p);
  return m ? 0 : re_exec (s);
}
"""

SKIPPED_BY_PREDEFINED_GUARD = """#define _REGEX_H 1
#define _REGEX_RE_COMP
#include <regex.h>
extern int re_comp;
extern int re_exec;
"""

CONFIGS = ("c89", "c17", "gnu17", "default", "gnu", "cxx98", "cxx17")


def units(ctx):
    """Spec s14_9_c_3 (re_comp(3)): re_comp and re_exec are hidden by default (matching visibility.tsv and
    export-decls.tsv), declared with exact BSD prototypes when _REGEX_RE_COMP is defined before <regex.h> or
    <re_comp.h>, and still skipped when _REGEX_H is pre-defined."""
    out = []
    for cid in CONFIGS:
        if cid not in ctx.ids:
            continue
        out.append((cid, "regex.h re_comp hidden without macro", HIDDEN_REGEX))
        out.append((cid, "re_comp.h re_comp hidden without macro", HIDDEN_RE_COMP))
        out.append((cid, "regex.h re_comp enabled", ENABLED_REGEX))
        out.append((cid, "re_comp.h re_comp enabled", ENABLED_RE_COMP))
        out.append((cid, "regex.h re_comp skipped by predefined _REGEX_H", SKIPPED_BY_PREDEFINED_GUARD))
    return out
