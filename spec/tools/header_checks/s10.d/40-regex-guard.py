"""Slice 10 checks: <regex.h> honors a caller's pre-defined _REGEX_H include guard.

Spec clauses: POSIX XSH <regex.h>, GNU C Library manual (no spec clause for the _REGEX_H include guard).
"""
import os
import subprocess
import tempfile

problems_title = "regex.h _REGEX_H guard"

PREDEFINED_GUARD = """#define _REGEX_H 1
struct re_pattern_buffer { int dummy; };
typedef int regex_t;
typedef int regmatch_t;
typedef int reg_errcode_t;
typedef int regcomp;
typedef int regexec;
typedef int regerror;
typedef int regfree;
#include <regex.h>
#if _REGEX_H != 1
#error "_REGEX_H modified"
#endif
struct re_pattern_buffer niji_rpb = { 42 };
"""

PREDEFINED_EMPTY_GUARD = """#define _REGEX_H
struct re_pattern_buffer { int dummy; };
#include <regex.h>
#ifndef _REGEX_H
#error "_REGEX_H undefined"
#endif
struct re_pattern_buffer niji_rpb_empty = { 7 };
"""

PREDEFINED_CUSTOM_GUARD = """#define _REGEX_H 77
struct re_pattern_buffer { int dummy; };
#include <regex.h>
#if _REGEX_H != 77
#error "_REGEX_H value overwritten"
#endif
struct re_pattern_buffer niji_rpb_custom = { 9 };
"""

NORMAL_REGEX = """#include <regex.h>
#if !defined _REGEX_H || _REGEX_H != 1
#error "_REGEX_H not defined to 1"
#endif
int niji_re_check (regex_t *r, const char *p, regmatch_t *m);
int niji_re_check (regex_t *r, const char *p, regmatch_t *m) {
  int rc = regcomp (r, p, REG_EXTENDED);
  if (rc == REG_NOERROR)
    rc = regexec (r, p, 1, m, 0);
  regfree (r);
  return rc + (int) sizeof (struct re_pattern_buffer) + (int) sizeof (reg_errcode_t);
}
"""

NORMAL_RE_COMP = """#include <re_comp.h>
#if !defined _RE_COMP_H || _RE_COMP_H != 1
#error "_RE_COMP_H not defined to 1"
#endif
#if !defined _REGEX_H || _REGEX_H != 1
#error "_REGEX_H not defined to 1"
#endif
int niji_recomp_check (regex_t *r, const char *p);
int niji_recomp_check (regex_t *r, const char *p) {
  int rc = regcomp (r, p, REG_EXTENDED);
  regfree (r);
  return rc;
}
"""

RE_COMP_PREDEFINED_GUARD = """#define _REGEX_H 1
struct re_pattern_buffer { int dummy; };
#include <re_comp.h>
#if !defined _RE_COMP_H || _RE_COMP_H != 1
#error "_RE_COMP_H not defined to 1"
#endif
#if _REGEX_H != 1
#error "_REGEX_H modified"
#endif
struct re_pattern_buffer niji_recomp_rpb = { 13 };
"""

CONFIGS = ("c89", "c11", "gnu17", "gnu", "cxx11", "cxx17")


def units(ctx):
    """POSIX XSH <regex.h>, GNU C Library manual (no spec clause for _REGEX_H): pre-defining _REGEX_H before
    <regex.h> (or <re_comp.h>) skips all <regex.h> declarations and preserves the caller's definition, while normal
    inclusion still defines _REGEX_H 1 and exposes all <regex.h> and <re_comp.h> declarations."""
    out = []
    for cid in CONFIGS:
        if cid not in ctx.ids:
            continue
        out.append((cid, "regex.h _REGEX_H guard predefined", PREDEFINED_GUARD))
        out.append((cid, "regex.h _REGEX_H guard empty", PREDEFINED_EMPTY_GUARD))
        out.append((cid, "regex.h _REGEX_H guard custom", PREDEFINED_CUSTOM_GUARD))
        out.append((cid, "regex.h normal include", NORMAL_REGEX))
        out.append((cid, "re_comp.h normal include", NORMAL_RE_COMP))
        out.append((cid, "re_comp.h _REGEX_H guard predefined", RE_COMP_PREDEFINED_GUARD))
    return out


def problems(ctx):
    """POSIX XSH <regex.h>, GNU C Library manual (no spec clause for _REGEX_H): compile the exact pre-defined
    _REGEX_H reproducer with `gcc -c` alongside normal <regex.h> and <re_comp.h> object builds."""
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    cases = [
        ("repro", "#define _REGEX_H 1\nstruct re_pattern_buffer { int dummy; };\n#include <regex.h>\nint main(void) { return 0; }\n"),
        ("empty-guard", "#define _REGEX_H\nstruct re_pattern_buffer { int dummy; };\n#include <regex.h>\nint main(void) { return 0; }\n"),
        ("normal-regex", NORMAL_REGEX + "int main(void) { return 0; }\n"),
        ("normal-re-comp", NORMAL_RE_COMP + "int main(void) { return 0; }\n"),
    ]
    fails = []
    with tempfile.TemporaryDirectory(prefix="niji-regex-guard-") as d:
        for label, body in cases:
            src = os.path.join(d, f"{label}.c")
            obj = os.path.join(d, f"{label}.o")
            with open(src, "w") as f:
                f.write(body)
            cmd = ["gcc", "-nostdinc", "-isystem", ctx.inc, "-isystem", gccinc,
                   "-c", "-o", obj, "-Wall", "-Wextra", "-Wsystem-headers", "-Werror", src]
            r = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
            if r.returncode != 0:
                err = " | ".join(r.stderr.strip().splitlines()[:3])[:300]
                fails.append(f"regex.h _REGEX_H guard ({label}): rc {r.returncode}: {err}")
    return fails
