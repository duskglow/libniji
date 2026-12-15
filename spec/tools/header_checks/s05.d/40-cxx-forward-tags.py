"""Slice 5 checks: a header included inside a C++ namespace never hides a structure already declared at global scope
(D-X.289; header_checks/s05.d/, loaded after s05.py by spec/tools/header_check.py; header_checks/README.md).

Spec clauses: C 6.2.1p4 (a tag first named in a prototype has prototype scope, so C keeps the forward declarations)
and C++ [basic.lookup.elab] / [dcl.type.elab] (an elaborated type specifier finds a visible `::X`; a bare `struct X;`
declares a new X in the current scope). libniji#38: a C++ file that includes a libc header inside its own namespace
after `::X` was defined (firefox-esr's mozglue includes <time.h> inside `namespace mozilla`) compiles, as with the
reference (black-box probe).

* `problems`: every bare tag declaration (`struct X;`, `union X;`) of every generated header is either C only (inside
  `#ifndef __cplusplus`) or under X's own definition guard `__NIJI_D_<kind>_X` (the header's declaration of an
  incomplete type, skipped where X was declared before). Defect: a generator path that writes an unguarded forward
  declaration, in any header.
* units, in every C++ configuration: the probe of libniji#38; in the oldest and newest C++ standard, for the most
  forward-declared structures, the header that defines X at global scope, then inside a namespace a header that names
  X only in prototypes, then a complete use of X there. Defect: an incomplete `ns::X` hiding `::X` ("incomplete type"
  errors). `struct sigaction` has no such pair: <signal.h> is the only header that names it, and its include guard
  stops a second inclusion inside a namespace (the static check covers its forward declarations).
* C: the P5 units compile every header in every C configuration with -Wall -Wextra -Werror, where a tag first named in
  a parameter list warns ("declared inside parameter list"); the forward declarations stay for C.
"""
import os
import re

problems_title = "cxx-forward-tags: no bare tag declaration reachable in C++"

C_ONLY = {("ifndef", "__cplusplus"), ("if", "!defined __cplusplus"), ("if", "!defined(__cplusplus)")}
CXX_ONLY = {("ifdef", "__cplusplus"), ("if", "defined __cplusplus"), ("if", "defined(__cplusplus)")}
DIRECTIVE = re.compile(r"^\s*#\s*(if|ifdef|ifndef|elif|else|endif)\b\s*(.*?)\s*$")
BARE = re.compile(r"^\s*(struct|union)\s+(\w+)\s*;\s*$")


def code_lines(text):
    """The lines of C text `text` with comments blanked (line count kept)."""
    text = re.sub(r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S)
    return [re.sub(r"//.*", "", line) for line in text.split("\n")]


def c_only_if(kw, cond):
    """Whether `#<kw> <cond>` is false in C++: `#ifndef __cplusplus`, or an `#if` conjunction one of whose terms is
    `!defined __cplusplus`."""
    if (kw, cond) in C_ONLY:
        return True
    return kw == "if" and "||" not in cond and any(("if", t.strip()) in C_ONLY for t in cond.split("&&"))


def unguarded(text):
    """(line number, declaration) of each bare tag declaration of header text `text` that C++ reaches: not C only and
    not under its own tag's `#ifndef __NIJI_D_<kind>_<tag>`."""
    stack = []  # (directive, condition, in an #elif/#else branch)
    out = []
    for n, line in enumerate(code_lines(text), 1):
        d = DIRECTIVE.match(line)
        if d:
            kw, cond = d.group(1), d.group(2)
            if kw in ("if", "ifdef", "ifndef"):
                stack.append((kw, cond, False))
            elif kw in ("elif", "else") and stack:
                stack[-1] = (stack[-1][0], stack[-1][1], True)
            elif kw == "endif" and stack:
                stack.pop()
            continue
        b = BARE.match(line)
        if not b:
            continue
        own = ("ifndef", f"__NIJI_D_{b.group(1)}_{b.group(2)}")
        c_only = any((c_only_if(kw, c) and not other) or ((kw, c) in CXX_ONLY and other) for kw, c, other in stack)
        if not c_only and not any((kw, c) == own and not other for kw, c, other in stack):
            out.append((n, line.strip()))
    return out


def problems(ctx):
    out = []
    for d, dirs, files in os.walk(ctx.inc):
        dirs.sort()
        for f in sorted(files):
            if not f.endswith(".h"):
                continue
            p = os.path.join(d, f)
            with open(p, encoding="utf-8") as fh:
                text = fh.read()
            for n, decl in unguarded(text):
                out.append(f"FAIL cxx-forward-tags {os.path.relpath(p, ctx.inc)}:{n}: `{decl}` reaches C++ unguarded: "
                           "inside a namespace it declares a new tag that hides a global one (C-only or its own guard)")
    return out


PROBE = """#include <stdlib.h>
namespace probe {
#include <time.h>
long us(struct timespec a) { return a.tv_sec * 1000000 + a.tv_nsec / 1000; }
long now() {
  struct timespec ts = {0, 0};
  clock_gettime(CLOCK_MONOTONIC, &ts);
  struct tm t = {};
  return us(ts) + t.tm_sec;
}
}
int niji_fwd_probe() { return probe::now() < 0; }
"""

# (tag, header defining it at global scope, header naming it in prototypes, included in the namespace, a complete use).
PAIRS = [
    ("timespec", "time.h", "semaphore.h",
     "long niji_fwd (sem_t *s) { struct timespec t = { 1, 2 }; return sem_timedwait (s, &t) + t.tv_nsec + (long) sizeof t; }"),
    ("tm", "time.h", "wchar.h",
     "size_t niji_fwd (wchar_t *b, size_t n) { struct tm t = {}; t.tm_sec = 1; return wcsftime (b, n, L\"%S\", &t); }"),
    ("iovec", "sys/uio.h", "fcntl.h",
     "long niji_fwd (int fd) { char c = 0; struct iovec v; v.iov_base = &c; v.iov_len = 1; return vmsplice (fd, &v, 1, 0); }"),
    ("timeval", "sys/time.h", "sys/profil.h",
     "int niji_fwd (void) { struct timeval t; t.tv_sec = 0; t.tv_usec = 0; return sprofil (0, 0, &t, 0); }"),
    ("termios", "termios.h", "pty.h",
     "int niji_fwd (void) { int m, s; struct termios t = {}; t.c_iflag = 0; return openpty (&m, &s, 0, &t, 0); }"),
    ("stat", "sys/stat.h", "ftw.h",
     "int niji_cb (const char *, const struct stat *st, int) { return st->st_size > 0; }\n"
     "int niji_fwd (void) { struct stat s; s.st_size = 0; return ftw (\".\", niji_cb, 1) + (int) s.st_size; }"),
    ("_IO_FILE", "stdio.h", "wchar.h", "int niji_fwd (FILE *f) { return fwide (f, 0) + (int) sizeof *f; }"),
]


def units(ctx):
    levels = {r["id"]: r for r in ctx.rows("headers/levels.tsv")}
    cxx = [c["id"] for c in ctx.cfgs if c["language"] == "c++" and levels[c["id"]]["reject"] != "1"]
    out = [(cid, "C++ namespace: <time.h> inside a namespace after <stdlib.h> (libniji#38 probe)", PROBE) for cid in cxx]
    for cid in cxx[:1] + cxx[-1:]:
        for tag, outer, inner, use in PAIRS:
            body = f"#include <{outer}>\nnamespace niji_ns {{\n#include <{inner}>\n{use}\n}}\n"
            out.append((cid, f"C++ namespace: struct {tag} of <{outer}> seen from <{inner}> inside a namespace", body))
    return out
