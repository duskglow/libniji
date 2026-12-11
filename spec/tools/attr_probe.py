#!/usr/bin/env python3
"""Probe which diagnostic attributes each function carries (plan/headers.md slice 19, Appendix C.14).

    python3 spec/tools/attr_probe.py table [--include DIR] [--out FILE] [--keep DIR] [--columns C,..]
    python3 spec/tools/attr_probe.py check --include DIR [--keep DIR] [--config CFG] [--kinds K,..]

`--config` names the build configuration (base: `_GNU_SOURCE`, `-O2`, `_FORTIFY_SOURCE=3`; gnu, default
(no feature macro), fortify2, c++, c++-fortify3); outside base only the nonnull tests (`n.k`, `rn`) run, and a
test line that builds on one side only is listed as "not declared alike", not counted. The table is written
from base; `--columns nonnull,pure,wur,deprecated` (any of COLUMN_KINDS) writes those columns (from their own tests only) and keeps the others' values. `check
--kinds n,rn` compares only those test kinds; an `n` or `rn` line is compared on the signal it measures only
(MEASURES), in every mode.

`table` compiles a corpus against the system's public headers (the reference) and writes
`spec/abi/diagattrs.tsv`: for each function that libniji's headers (DIR, default libc-include/) declare,
the attributes the reference's declaration has. `check` compiles the same corpus twice, against the
reference and against libniji's headers (`-nostdinc -isystem DIR -isystem <the compiler's include>`), and
prints each probe line on which the two differ (rc 1 when there is one); a line of a prototype beyond the reference
(`spec/abi/prototypes-additions.tsv`) that only the reference cannot build is printed as a known difference naming
the row's decision, not counted. Run it on the reference system.

Clean room (plan/headers.md section 2.2, ruling R-H0). The probe compiles translation units of its own in
which every test is one line, and reads back only:
* for each diagnostic located in the probe's own file, its LINE NUMBER and its option name (`-Wnonnull`),
  through `-fdiagnostics-format=json`; the diagnostic text is dropped by the reader and never printed;
* the undefined symbols of the probe's own object file (`nm -u`): a test calls an extern marker function
  `mk_*` under a condition the optimizer can decide only if the declaration has the attribute, so the
  marker is referenced exactly when it does not.
It never reads `-E` or `-dM` output, disassembly or any header text.

Tests per function F (parameters from prototypes.tsv: a pointer is `v[k]`, an arithmetic value is a literal,
a `va_list` is an extern object; a function with a by-value aggregate parameter is not probed):
* `r`   (F)(valid arguments) with the result unused, in the `e` unit: -Wunused-result, -Wdeprecated-declarations.
* `ob`  F(valid arguments) with the result unused, builtins and macros on: the program's own build with literal
        arguments. No column reads it; `check` compares its DECIDED signals, as for f, h and nr. Every pointer but a
        `const char *` (the literal "x") is `v[k]`, of unknown size, so no fortify check knows a destination's size
        on it; the middle end's warnings (-Wstringop-*, -Wformat-overflow=, -Wformat-truncation=) are reported as
        open, not compared.
* `p`   (F)(valid arguments), F with a result, its result unused, in the pure unit: -Wunused-value (pure or const).
        Every unit but the first of `results` is compiled with DECL_FLAGS (-fno-builtin); the r, p, ct, e and n tests
        call `(F)(..)`: the compiler's own knowledge of a builtin (cos, cacos: const unless -fmath-errno
        applies; strdup's checked result; a constant abs call folded before its result is checked) and a
        function-like macro of the same name (tgmath.h's floor) are not the declaration's attribute. The rn, s and
        fa tests in those units call F(..).
* `n.k` (F)(..), a call no function-like macro expands, with a null pointer constant for pointer parameter k, every other pointer (function pointers, pointer
        typedefs and `locale_t` included) a valid `v[j]` and every number 0: -Wnonnull. Compiled in a unit of
        its own with `-fno-builtin`, so the compiler's knowledge of a builtin (printf's format, fputs, nan)
        is not read as the header's, and a size of 0 keeps an `access` attribute quiet (a size of 1 would make
        it warn about a null buffer the header does not mark nonnull).
* `rn`  r = F(valid arguments); mk_rn() when r is null: the marker is dropped when the result is known non-null
        (returns_nonnull); `check` compares it, the table has no column for it.
* `f.j` F with an unknown `char *` for the `const char *` parameter j (and, for a variadic F, the same
        parameter replaced by the literal "%d" with a string argument in a second test `g.j`): -Wformat*.
* `h.j` a non-variadic F with the unknown conversion "%y" for the `const char *` parameter j: -Wformat= (the
        `v*printf` and `v*scanf` forms take a `va_list`, which the nonliteral test cannot see).
* `s.c` a variadic F with c null pointers appended: -Wformat= (a missing sentinel) tells the attribute and
        its position (c - 1 is the position of the first that makes it quiet). These tests are compiled in a unit
        of their own with -fno-builtin: the compiler knows execl, execle and execlp as builtins with a sentinel of
        its own, which a plain declaration would show; the table records the declaration's attribute only.
* `fa.j` a non-variadic F returning a pointer to char, its result passed as the format of the probe's own printf-like
        pf_fa: literals in every string parameter (`fa.0`), then the unknown string in string parameter j; in the
        -fno-builtin unit (gettext, dgettext and dcgettext are builtins with a format_arg of the compiler's own).
* `nr`  F(valid arguments); mk_nr(): the marker is dropped when F is noreturn.
* `nz.k`, `nv.k` a void F as in `nr`, numeric parameter k set to 0 (`nz`) or to an opaque value (`nv`): when `nr`
        drops its marker and both of these keep theirs, F returns unless argument k is a nonzero constant
        (error(3): status 0 returns), and the table writes `nonzero:k`, never `1`.
* `ct`  a non-variadic F with a result and numeric parameters, in the pure unit, where `pd` redeclares F with
        attribute pure: two calls with a memory clobber between them, mk_ct() when the results differ: the marker is
        dropped when F is const (a pure F is called again; this tells pure from const).
* `bp`  the same pure redeclaration in the unit with builtins: a conflict (-Wattributes) means the compiler knows
        F as a const builtin, and a pure F is written const (a pure declaration would warn in every caller's build).
* `e`   a non-variadic F with a result, in the unit it shares with `r` only (no pure redeclaration): errno = 0;
        r = (F)(opaque arguments); mk_e() when errno != 0. The marker is dropped when the compiler may assume F leaves errno alone
        (pure or const). Where the reference keeps it, the call may set errno, and the table marks F neither pure
        nor const, whatever the other tests say.
* `ma`  two calls p = F(..), q = F(..), stores *p = 1 and *q = 2; the marker is called when *p != 1, so it is
        dropped when the two results cannot alias (attribute malloc).
* `as.S` p = F(..) with the arguments of subset S set to 2 and the others opaque; the marker is dropped
        when __builtin_object_size(p, 0) is known to be 2^|S| (attribute alloc_size over S).

diagattrs.tsv (`name nonnull wur noreturn format malloc alloc_size deprecated sentinel pure format_arg`): nonnull is the comma
list of the 1-based parameters marked nonnull; `table` runs the `n.k` tests again in the gnu configuration
(`_FORTIFY_SOURCE` off) and fails, naming them, when a parameter is marked in one of the two only (the table cannot
say so; none is, HEADERS-NONNULL-MATCH), format is `printf:IDX:FIRST` (kind from the function's name: scanf, strftime, strfmon or
printf), alloc_size the comma list of parameters, noreturn `1` (every call) or `nonzero:K` (only a call whose 1-based
parameter K is a nonzero constant; headers-gen emits a GCC wrapper for it), wur `1` (the `r` test warns with
_FORTIFY_SOURCE off too, the gnu configuration) or `fortify` (only the base build warns), the others `1` or empty; pure is `1`, or `const` for a function the reference declares with attribute const; format_arg the comma list of 1-based parameters
(`fa.0` quiet and `fa.j` diagnosed: one attribute format_arg per parameter).
"""
import argparse, concurrent.futures, csv, json, os, re, subprocess, sys, tempfile, threading

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
ABI = os.path.join(ROOT, "spec", "abi")
sys.path.insert(0, HERE)
from header_check import cpu_budget  # noqa: E402  (the CPUs this job may use)
# libgen.h: its include turns `basename` into the XPG function (a macro), so a corpus that includes it probes another function.
SKIP_HEADERS = {"features.h", "features-time64.h", "stdc-predef.h", "gnu-versions.h", "assert.h", "libgen.h"}
OPT = ["-O2", "-std=gnu17", "-Wall", "-Wextra", "-Wformat=2", "-Wformat-security"]
# open and kin take an optional mode, not a sentinel list: the reference's checking wrappers report an error, inside a
# header and so on no test line, for a call with extra arguments. They get no sentinel test. mq_open likewise (its
# optional mode and attribute pair: a call with 3 arguments is the error, and the whole corpus would not build).
NO_SENTINEL = {"open", "open64", "openat", "openat64", "creat", "creat64", "mq_open"}
# The tests that read back a marker function (mk_<kind>_<line>) from the object.
MARKED = ("nr", "nz", "nv", "ma", "as", "ct", "e", "rn")
# The pure unit's tests (-fno-builtin): `pd` merges pure into F's one declaration for the whole unit, so `ct` can tell
# const from pure; `p` precedes it on its line, where the front end has not seen the redeclaration yet.
PURE_KINDS = ("p", "pd", "ct")
# The tests each column is derived from: a `table --columns` run that writes only these columns compiles only them.
COLUMN_KINDS = {"nonnull": ("n", "rn"), "pure": PURE_KINDS + ("e", "bp"), "wur": ("r",), "deprecated": ("r",)}
# The flags of every declaration-only unit: without builtins, only the declaration's attribute decides.
DECL_FLAGS = ("-fno-builtin",)


def additions():
    """The prototypes beyond the reference (spec/abi/prototypes-additions.tsv: name -> the decision that adds it)."""
    with open(os.path.join(ABI, "prototypes-additions.tsv")) as f:
        return {r["name"]: r["decision"] for r in csv.DictReader(f, delimiter="\t")}


def protos():
    rows = {}
    with open(os.path.join(ABI, "prototypes.tsv")) as f:
        for r in csv.DictReader(f, delimiter="\t"):
            rows[r["name"]] = r["declaration"]
    return rows


def split_params(decl, name):
    i = decl.index("(", decl.index(name) + len(name) - 1)
    depth, cur, out = 0, "", []
    for c in decl[i + 1:]:
        if c == "(":
            depth += 1
        elif c == ")":
            if depth == 0:
                break
            depth -= 1
        if c == "," and depth == 0:
            out.append(cur.strip())
            cur = ""
        else:
            cur += c
    out.append(cur.strip())
    ret = decl[:i].replace("extern ", "")
    return ret, out


ARITH = re.compile(r"^(const\s+)?((un)?signed|char|short|int|long|float|double|_Bool|bool|_Float\d+x?|__int128|_Complex|\s)+$")


def pointer_typedefs(pr, names, heads, cfg):
    """The parameter types written as one name that are pointers (qsort's `__compar_fn_t`, `iconv_t`): one compile on
    the reference, one line per name, `__builtin_classify_type` 5 (a pointer) or an error. Only line numbers are read."""
    cands = set()
    for n in names:
        for p in split_params(pr[n], n)[1]:
            q = re.sub(r"^const\s+", "", p.strip())
            if re.match(r"^[A-Za-z_]\w*$", q) and not ARITH.match(q) and "va_list" not in q and "locale_t" not in q:
                cands.add(q)
    cands = sorted(cands)
    pre = prelude_of(heads, cfg).split("\n")
    lines = pre + ["typedef char t_%d[__builtin_classify_type (*(%s *) 0) == 5 ? 1 : -1];" % (i, t) for i, t in enumerate(cands)]
    p = limited_run(["gcc", "-fsyntax-only", "-O2", "-fdiagnostics-format=json"] + cfg_flags(cfg) + ["-"], input="\n".join(lines) + "\n",
                       capture_output=True, text=True)
    bad = set()
    try:
        for dg in json.loads(p.stderr[p.stderr.index("["):]) if "[" in p.stderr else []:
            for loc in dg.get("locations") or []:
                if loc.get("caret", {}).get("file") == "<stdin>":
                    bad.add(loc.get("caret", {}).get("line"))
    except ValueError:
        sys.exit("attr_probe: the pointer-typedef probe's diagnostics could not be read")
    return {t for i, t in enumerate(cands) if len(pre) + i + 1 not in bad}


PTR_TYPEDEFS = set()


def classify(p):
    if re.sub(r"^const\s+", "", p.strip()) in PTR_TYPEDEFS:
        return "ptr"
    if p == "...":
        return "var"
    if "va_list" in p or "__va_list_tag" in p:
        return "ap"
    if "(" in p:
        return "fn"
    if "*" in p or "[" in p:
        return "constchar" if re.match(r"^const\s+char\s*\*", p) else "ptr"
    if re.search(r"\b(struct|union)\b|cookie_io_functions_t", p):
        return "agg"
    if re.search(r"locale_t\b", p):
        return "loc"
    return "num"


# The configurations a program is built in (`--config`). `base` is the one the table is written from and the only one in
# which every test runs: C with _GNU_SOURCE at _FORTIFY_SOURCE=3 (the reference system's compiler defines =3 itself at -O2,
# so the level is stated, not inherited). The others run the nonnull tests (`n.k`, `rn`) only: whether a call with a
# null argument is diagnosed and whether a result is known non-null must not depend on the language, the feature-test
# macros or the fortify level in a way the reference's does not.
CONFIGS = {
    "base": {"lang": "c", "gnu": True, "fortify": 3},
    "gnu": {"lang": "c", "gnu": True, "fortify": 0},
    "default": {"lang": "c", "gnu": False, "fortify": 0},
    "fortify2": {"lang": "c", "gnu": True, "fortify": 2},
    "c++": {"lang": "c++", "gnu": True, "fortify": 0},
    "c++-fortify3": {"lang": "c++", "gnu": True, "fortify": 3},
}
# The tests of the nonnull unit (compiled with -fno-builtin: the compiler's own knowledge of a library function, as for
# printf's format or nan's argument, adds nonnull to any declaration and would hide what the header says).
NN_KINDS = ("n", "rn")


def cfg_flags(cfg):
    c = CONFIGS[cfg]
    f = ["-U_FORTIFY_SOURCE"] + (["-D_FORTIFY_SOURCE=%d" % c["fortify"]] if c["fortify"] else [])
    if c["lang"] == "c++":
        return ["-x", "c++", "-std=gnu++17"] + f
    # Outside the base configuration a function the configuration does not declare is an error (its lines are not
    # compared), never an implicit declaration that would take no attribute on one side only.
    return ["-x", "c", "-std=gnu17"] + ([] if cfg == "base" else ["-Werror=implicit-function-declaration"]) + f


def compiles(prelude, cfg):
    p = limited_run(["gcc", "-fsyntax-only", "-O2"] + cfg_flags(cfg) + ["-"], input=prelude, capture_output=True, text=True)
    return p.returncode == 0


def prelude_of(heads, cfg):
    gnu = "#define _GNU_SOURCE 1\n" if CONFIGS[cfg]["gnu"] else ""
    return gnu + "".join("#include <%s>\n" % h for h in heads)


def declared(inc_dir, names, cfg="base"):
    """Function names declared by the headers in inc_dir (every directory below it), and the headers the corpus includes."""
    heads = []
    for d, _, files in os.walk(inc_dir):
        rel = os.path.relpath(d, inc_dir)
        for h in files:
            if h.endswith(".h") and not (rel == "." and h in SKIP_HEADERS):
                heads.append(h if rel == "." else os.path.join(rel, h))
    heads.sort()
    every = list(heads)
    # A header the reference itself refuses to include (a deliberate #error, as for <regexp.h>) cannot be part of the
    # corpus: one such line would keep the whole translation unit from building. Its functions have no row.
    heads = [h for h in heads if compiles(prelude_of([h], cfg), cfg)]
    # Two headers that each build alone may still clash (two definitions of one name): keep the first of each pair, in
    # order, so that the corpus builds outside its test lines.
    if not compiles(prelude_of(heads, cfg), cfg):
        kept = []
        for h in heads:
            if compiles(prelude_of(kept + [h], cfg), cfg):
                kept.append(h)
            else:
                print("attr_probe: %s: <%s> left out (it clashes with a header before it)" % (cfg, h), file=sys.stderr)
        heads = kept
    found = set()
    for h in every:
        with open(os.path.join(inc_dir, h)) as f:
            lines = [l for l in f if l.startswith("extern ")]
        text = "\n".join(lines)
        for n in names:
            if n in found:
                continue
            if re.search(r"\b%s \(" % re.escape(n), text):
                found.add(n)
    return sorted(found), heads


def cxx_type(p):
    """A parameter's type as a C++ cast can name it (an array parameter is the pointer it adjusts to)."""
    p = re.sub(r"\brestrict\b", "__restrict", p)
    return re.sub(r"\s*\[[^\]]*\]\s*$", " *", p)


def corpus(names, heads, pr, cfg="base", every=None):
    """The probe program; every=False keeps only the nonnull tests, a tuple of kinds only those (the default: every
    test in base only)."""
    cxx = CONFIGS[cfg]["lang"] == "c++"
    every_test = cfg == "base" if every is None else every
    only = every_test if isinstance(every_test, tuple) else (None if every_test else NN_KINDS)
    # unistd.h first: with fcntl.h included before it, the reference's lockf loses its warn_unused_result (the header
    # order changes the answer), and a program that includes unistd.h alone sees it.
    order = ["unistd.h"] + [h for h in heads if h != "unistd.h"] if "unistd.h" in heads else heads
    L = (["#define _GNU_SOURCE 1"] if CONFIGS[cfg]["gnu"] else []) + ["#include <%s>" % h for h in order] + ["#include <errno.h>"]
    ext = 'extern "C" ' if cxx else ""
    L += [ext + "{ extern void *v[16]; extern char *nl; extern int ov; extern long double oe; extern __builtin_va_list ap; }" if cxx else
          "extern void *v[16]; extern char *nl; extern int ov; extern long double oe; extern __builtin_va_list ap;"]
    # The probe's own printf-like function for the `fa` tests (format_arg).
    L += ["extern int pf_fa (const char *, ...) __attribute__ ((__format__ (__printf__, 1, 2)));"]
    meta = {}

    def add(fmt, key):
        """One test per line; `%(N)d` in fmt is the line's own number (it names the line's marker)."""
        if only is not None and key[1] not in only:
            return
        n = len(L) + 1
        mk = "%sextern void mk_%s_%d(void); " % ('extern "C" ' if cxx else "", key[1], n) if key[1] in MARKED else ""
        L.append(mk + fmt.replace("@N@", str(n)))
        meta[n] = key

    for n in names:
        ret, ps = split_params(pr[n], n)
        if ps == ["void"]:
            ps = []
        kinds = [classify(p) for p in ps]
        if "agg" in kinds or "(*" in ret or "[" in ret:
            continue
        fixed = [k for k in kinds if k != "var"]
        variadic = "var" in kinds
        isptr_ret = "*" in ret
        # ret ends with the function's name: the return type is what precedes it.
        has_result = re.sub(r"\b%s\s*$" % re.escape(n), "", ret).strip() != "void"
        # The `e` test's opaque argument per parameter: a floating one gets a long double (an int would let the compiler
        # know lround's argument integral and fold the call), any other number an int.
        opaque = {j: ("oe" if re.search(r"\b(double|float|_Float\d+x?)\b", p) else "ov")
                  for j, (k, p) in enumerate((k, p) for k, p in zip(kinds, ps) if k != "var") if k == "num"}

        types = [p for p in ps if p != "..."]

        def args(over=None, lit=True, zero=False):
            """Pointers are unknown non-null objects (a function pointer too: a null one would draw the function's own
            -Wnonnull on every line); numbers are 1, or 0 with `zero` (a size argument of 0 draws no warning from an
            `access` attribute, so the nonnull tests see the nonnull attribute alone). C++ casts each argument to the
            parameter's type."""
            o = []
            for j, k in enumerate(fixed):
                if over and j in over:
                    a = over[j]
                elif k in ("ptr", "fn"):
                    a = "v[%d]" % j
                elif k == "loc":
                    a = "((locale_t) v[%d])" % j
                elif k == "constchar":
                    a = '"x"' if lit else "v[%d]" % j
                elif k == "ap":
                    a = "ap"
                else:
                    a = "0" if zero else "1"
                if cxx and k != "ap" and not a.startswith('"'):
                    a = "(%s) %s" % (cxx_type(types[j]), a)
                o.append(a)
            return ", ".join(o)

        null = "0" if cxx else "((void *) 0)"
        add("void r_@N@(void) { (%s)(%s); }" % (n, args()), (n, "r"))
        add("void ob_@N@(void) { %s(%s); }" % (n, args()), (n, "ob"))
        if has_result:
            add("void p_@N@(void) { (%s)(%s); }" % (n, args()), (n, "p"))
        for j, k in enumerate(fixed):
            if k in ("ptr", "constchar", "fn", "loc"):
                # `(F)(..)`: the declaration's attribute, not a function-like macro of the same name (the reference's
                # C headers at -O2 turn fread_unlocked and fwrite_unlocked calls into code the warning does not see).
                add("void n_@N@(void) { (%s)(%s); }" % (n, args({j: null}, zero=True)), (n, "n", j + 1))
        if isptr_ret:
            # returns_nonnull: the marker is dropped when the compiler may assume the result is not null.
            add("void rn_@N@(void) { if (%s(%s) == 0) mk_rn_@N@(); }" % (n, args(lit=False)), (n, "rn"))
        for j, k in enumerate(fixed):
            if k == "constchar":
                add("void f_@N@(void) { %s(%s); }" % (n, args({j: "nl"})), (n, "f", j + 1))
                if not variadic:
                    add('void h_@N@(void) { %s(%s); }' % (n, args({j: '"%y"'})), (n, "h", j + 1))
                if variadic and j == len(fixed) - 1:
                    add('void g_@N@(void) { %s(%s, "s"); }' % (n, args({j: '"%d"'})), (n, "g", j + 1))
        if variadic and n not in NO_SENTINEL:
            for c in (0, 1, 2):
                add("void s%d_@N@(void) { %s(%s%s); }" % (c, n, args(), ", ((void *) 0)" * c), (n, "s", c))
        # format_arg: F's result as the format of the probe's pf_fa, literals in every string parameter (`fa`, 0) and
        # the unknown string in parameter j (`fa`, j + 1); only a result of type pointer to char can carry it.
        rtype = re.sub(r"\b%s\s*$" % re.escape(n), "", ret).strip()
        if not variadic and re.fullmatch(r"(const\s+)?char\s*\*", rtype) and "constchar" in fixed:
            add("void fa0_@N@(void) { pf_fa (%s(%s)); }" % (n, args()), (n, "fa", 0))
            for j, k in enumerate(fixed):
                if k == "constchar":
                    add("void fa_@N@(void) { pf_fa (%s(%s)); }" % (n, args({j: "nl"})), (n, "fa", j + 1))
        add("void nr_@N@(void) { %s(%s); mk_nr_@N@(); }" % (n, args(lit=False)), (n, "nr"))
        if not has_result:
            for j in [j for j, k in enumerate(fixed) if k == "num"]:
                add("void nz_@N@(void) { %s(%s); mk_nz_@N@(); }" % (n, args({j: "0"}, lit=False)), (n, "nz", j + 1))
                add("void nv_@N@(void) { %s(%s); mk_nv_@N@(); }" % (n, args({j: "ov"}, lit=False)), (n, "nv", j + 1))
        if not variadic and has_result:
            # Opaque arguments: no builtin folding, so only the declaration decides.
            add("void e_@N@(void) { static __typeof__ ((%s)(%s)) volatile r; errno = 0; r = (%s)(%s); if (errno != 0) mk_e_@N@(); }"
                % (n, args(lit=False), n, args(opaque, lit=False)),
                (n, "e"))
        # A redeclaration with attribute pure: the compiler objects when it knows the function as a const builtin
        # (the math functions), and then the declaration must say const to compile at all.
        add("extern __typeof__ (%s) %s __attribute__ ((__pure__));" % (n, n), (n, "bp"))
        if not variadic and ret.replace("extern", "").strip() != "void" and all(k == "num" for k in fixed):
            # The pure unit's own redeclaration (`bp` is in the unit with builtins).
            add("extern __typeof__ (%s) %s __attribute__ ((__pure__));" % (n, n), (n, "pd"))
            # Two calls with a memory clobber between them: the results are known equal only when the attribute is const.
            # Only for numeric parameters, with literal arguments (a pointer argument reads memory, so cannot be const).
            add("void ct_@N@(void) { __typeof__ ((%s)(%s)) a = (%s)(%s); __asm__ volatile (\"\" ::: \"memory\"); __typeof__ (a) b = (%s)(%s);"
                " if (__builtin_memcmp (&a, &b, sizeof a) != 0) mk_ct_@N@(); }"
                % (n, args(), n, args(), n, args()),
                (n, "ct"))
        if isptr_ret:
            add("void ma_@N@(void) { char *p = (char *) %s(%s); char *q = (char *) %s(%s); *p = 1; *q = 2; if (*p != 1) mk_ma_@N@(); }"
                % (n, args(lit=False), n, args(lit=False)), (n, "ma"))
            nums = [j for j, k in enumerate(fixed) if k == "num"]
            for m in range(1, 1 << len(nums)):
                S = [nums[b] for b in range(len(nums)) if m >> b & 1]
                over = {j: ("2" if j in S else "ov") for j in nums}
                add("void as_@N@(void) { char *p = (char *) %s(%s); if (__builtin_object_size (p, 0) != %d) mk_as_@N@(); }"
                    % (n, args(over, lit=False), 1 << len(S)), (n, "as", ",".join(str(j + 1) for j in S)))
    return "\n".join(L) + "\n", meta


# The units are independent (each its own source, object and line numbers): `parallel` runs them at once, and at most
# COMPILERS of their programs (gcc, nm) run at a time: the CPUs this job may use (HEADER-CHECK-PROBE-CACHE).
COMPILERS = threading.BoundedSemaphore(cpu_budget())


def parallel(calls):
    """The results of `calls` (functions of no argument), run at once, in call order; a call's exception (sys.exit
    included) is raised as a serial run would raise the first."""
    if len(calls) < 2:
        return [c() for c in calls]
    with concurrent.futures.ThreadPoolExecutor(max_workers=len(calls)) as ex:
        futs = [ex.submit(c) for c in calls]
        return [f.result() for f in futs]


def limited_run(cmd, **kw):
    with COMPILERS:
        return subprocess.run(cmd, **kw)


def compile_side(text, inc, keep, tag, cfg="base", extra=(), header_errors=None):
    """(diagnostics by line, marker lines or None when no object, error lines). The first errors in libniji's headers
    (inc given) are added to `header_errors`."""
    header_errors = [] if header_errors is None else header_errors
    d = keep or tempfile.mkdtemp(prefix="attr-")
    os.makedirs(d, exist_ok=True)
    src = os.path.join(d, tag + ".c")
    obj = os.path.join(d, tag + ".o")
    with open(src, "w") as f:
        f.write(text)
    cmd = ["gcc"] + [o for o in OPT if not o.startswith("-std=")] + list(extra) + ["-fdiagnostics-format=json", "-c"] + cfg_flags(cfg) + [src, "-o", obj]
    if inc:
        gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
        # The kernel UAPI headers (asm/, asm-generic/, linux/) are not part of the C library: libniji's headers include
        # them (pty.h: asm/ioctls.h). Only those three directories are made visible, through a directory of symbolic
        # links, so that no header of the reference's C library can stand in for one libniji lacks.
        uapi = os.path.join(d, "uapi")
        os.makedirs(uapi, exist_ok=True)
        for name, src_dir in (("asm", "/usr/include/x86_64-linux-gnu/asm"), ("asm-generic", "/usr/include/asm-generic"),
                              ("linux", "/usr/include/linux")):
            link = os.path.join(uapi, name)
            if not os.path.lexists(link) and os.path.isdir(src_dir):
                try:
                    os.symlink(src_dir, link)
                except FileExistsError:
                    pass  # made by another unit of this side running at the same time
        cmd[1:1] = ["-nostdinc", "-isystem", os.path.abspath(inc), "-isystem", gccinc, "-isystem", uapi]
    p = limited_run(cmd, stdin=subprocess.DEVNULL, capture_output=True, text=True)
    diags = {}
    errs = set()
    try:
        data = json.loads(p.stderr[p.stderr.index("["):]) if "[" in p.stderr else []
    except ValueError:
        data = []
    for dg in data:
        locs = dg.get("locations") or []
        if not locs:
            continue
        c = locs[0].get("caret", {})
        if os.path.basename(c.get("file", "")) != tag + ".c":
            # An error inside an included header fails the whole corpus. Only libniji's own headers (inc given) are
            # quoted: the reference side keeps nothing but lines and option names (plan/headers.md section 2.2).
            if inc and dg.get("kind") in ("error", "fatal error") and len(header_errors) < 5:
                header_errors.append("%s:%s: %s" % (os.path.relpath(c.get("file", "?"), os.path.abspath(inc)), c.get("line"), dg.get("message", "")))
            continue
        opt = dg.get("option") or ""
        if dg.get("kind") == "error":
            errs.add(c.get("line"))
        diags.setdefault(c.get("line"), set()).add(opt or dg.get("kind", ""))
    if not os.path.exists(obj) or errs:
        if os.path.exists(obj):
            os.remove(obj)
        return diags, None, errs
    nm = limited_run(["nm", "-u", obj], capture_output=True, text=True, check=True).stdout.split()
    marks = set()
    for s in nm:
        m = re.match(r"^mk_(%s)_(\d+)$" % "|".join(MARKED), s)
        if m:
            marks.add(int(m.group(2)))
    return diags, marks, errs


def results(text, meta, inc, keep, tag, cfg="base"):
    """Units with the same line numbers, every other unit's test lines blank: the rest (builtins on), then the
    declaration-only units (DECL_FLAGS): the `e` and `r` tests (no redeclaration: GCC merges a pure redeclaration
    into the one declaration of F for the whole unit, wherever the line is), the pure tests, the nonnull tests
    (`n.k`, `rn`), the sentinel and format_arg tests."""
    lines = text.split("\n")
    decl = [("-e", ("e", "r")), ("-p", PURE_KINDS), ("-nn", NN_KINDS), ("-s", ("s", "fa"))]
    units = [("", lambda k: all(k not in ks for _, ks in decl), ())] + [(s, lambda k, ks=ks: k in ks, DECL_FLAGS) for s, ks in decl]
    calls = []
    for suffix, keep_kind, extra in units:
        mine = {ln for ln, key in meta.items() if keep_kind(key[1])}
        if not mine:
            continue
        text_u = "\n".join("" if ln + 1 in meta and ln + 1 not in mine else x for ln, x in enumerate(lines))
        calls.append(lambda text_u=text_u, m={ln: meta[ln] for ln in mine}, t=tag + suffix, extra=extra:
                     results_unit(text_u, m, inc, keep, t, cfg, extra))
    res = {}
    for r in parallel(calls):  # the units at once, merged in unit order
        res.update(r)
    return res


def results_unit(text, meta, inc, keep, tag, cfg="base", extra=()):
    """Compile; a test line that does not compile is blanked (keeping every line number) and recorded."""
    dropped, header_errors = set(), []
    for _ in range(6):
        lines = text.split("\n")
        for ln in dropped:
            lines[ln - 1] = ""
        diags, marks, errs = compile_side("\n".join(lines), inc, keep, tag, cfg, extra, header_errors)
        if errs is None or not (errs - dropped):
            break
        dropped |= {e for e in errs if e in meta}
    if marks is None:
        sys.exit("attr_probe: the %s corpus does not build outside its test lines (lines %s)%s"
                 % (tag, sorted(errs - dropped)[:10], "".join("\n  compiler error: " + e for e in header_errors)))
    errs = dropped
    res = {}
    for ln, key in meta.items():
        flags = set(diags.get(ln, set()))
        if key[1] in MARKED:
            flags.add("marker" if ln in marks else "folded")
        res[ln] = (key, flags, ln in errs)
    return res


# The options a declaration's own attributes decide. The others (-Wstringop-*, -Wformat-overflow=, -Warray-bounds,
# -Wrestrict, ...) are the middle end's: they also read the `access` and `restrict` information of a declaration
# and the object-size builtins, so they are reported as open, not compared.
DECIDED = {"-Wnonnull", "-Wunused-result", "-Wdeprecated-declarations", "-Wformat=", "-Wformat", "-Wformat-nonliteral",
           "-Wformat-security", "-Wformat-extra-args", "-Wformat-zero-length", "-Wformat-y2k", "-Wunused-value", "marker", "folded", "error"}


# Known differences, not slice 19's: the function (or ctype `is*` function) and why. They are printed, not counted.
OPEN = {
    "gettext": "the compiler's own builtin knowledge of the function adds -Wnonnull to a plain declaration",
    "dgettext": "the compiler's own builtin knowledge of the function adds -Wnonnull to a plain declaration",
    "btowc": "the reference's calls are merged by the compiler's own knowledge of the function; no attribute decides it",
    "wctob": "the reference's calls are merged by the compiler's own knowledge of the function; no attribute decides it",
    "fwrite_unlocked": "libniji's declaration is the plain function, so the compiler's own builtin knowledge adds -Wnonnull",
}
# Known differences the `e` test explains (decided per line in `check`, printed, not counted).
ERRNO_VETO = ("the call may set errno (the reference's objects keep an errno check after it at -O2), so libniji's "
              "declaration is not pure, and the compiler does not report a call whose result is unused (-Wunused-value)")
ERRNO_INLINE = ("the reference's caller folds the errno check with no pure or const in the table: its header expands the "
                "call inline; libniji's calls the library, which keeps the check (not slice 19's)")
# Known difference the `s` test explains: its unit is -fno-builtin, where only a declaration's own format attribute
# reports the null pointers it appends as extra arguments (-Wformat-extra-args); the sentinel (-Wformat=) agrees.
SENTINEL_FORMAT = ("the sentinel test (-fno-builtin) agrees; libniji's declaration carries the format attribute, the "
                   "reference's leaves format checking to the compiler's own knowledge of the function, so only "
                   "libniji's reports -Wformat-extra-args without builtins (with builtins the f, g and h tests agree)")
# Known difference of a prototype beyond the reference (spec/abi/prototypes-additions.tsv), per decision.
ADDED = "an addition beyond the reference (%s): the reference does not declare it, so its test lines are not compared"
CTYPE_OPEN = re.compile(r"^is(alnum|alpha|blank|cntrl|digit|graph|lower|print|punct|space|upper|xdigit)$")


def open_reason(name):
    if CTYPE_OPEN.match(name):
        return "slice 6: libniji's ctype.h macro for the function names _IS* enumerators it does not declare"
    return OPEN.get(name)


def decided(flags):
    return {f for f in flags if f in DECIDED}


# What each nonnull test measures: `check --kinds` naming only these compares that signal alone (another attribute's
# warning on the same line, a deprecation or warn_unused_result, is the question of that attribute's own tests).
MEASURES = {"n": {"-Wnonnull"}, "rn": {"marker"}}
SIGNALS = {"r": {"-Wunused-result", "-Wdeprecated-declarations"}, "p": {"-Wunused-value"}, "e": {"marker", "folded"}}


def fmt_kind(n):
    if "scanf" in n:
        return "scanf"
    if "strftime" in n:
        return "strftime"
    if "strfmon" in n:
        return "strfmon"
    return "printf"


# C 7.22.6.2: div, ldiv, lldiv and imaxdiv compute from their arguments alone (the compiler does not merge two calls
# that return a structure, so the clobber test cannot tell): const by the standard's own definition.
CONST_BY_STANDARD = {"div", "ldiv", "lldiv", "imaxdiv"}

# strndup's result size is at most n + 1: the compiler's own knowledge of the function answers the alloc_size test.
BUILTIN_SIZE = {"strndup", "strdup"}


def derive(res, pr, names):
    rows = {n: {"nonnull": [], "wur": "", "noreturn": "", "format": "", "malloc": "", "alloc_size": "", "deprecated": "", "sentinel": "", "pure": "",
                "returns_nonnull": "", "format_arg": ""} for n in names}
    fmt = {}
    fa = {}  # name -> {0 (literals) or 1-based string parameter: the pf_fa call was diagnosed}
    conflict = set()
    kept = {}  # name -> {1-based numeric parameter: {"nz", "nv"} tests that kept their marker}
    for ln, (key, flags, err) in sorted(res.items()):
        n, kind = key[0], key[1]
        r = rows[n]
        if kind == "bp":
            if err or flags & {"-Wattributes", "error"}:
                conflict.add(n)
            continue
        if err or kind == "pd":
            continue
        if kind == "r":
            if "-Wunused-result" in flags:
                r["wur"] = "1"
            if "-Wdeprecated-declarations" in flags:
                r["deprecated"] = "1"
        elif kind == "p" and "-Wunused-value" in flags:
            r["pure"] = "1"
        elif kind == "n" and "-Wnonnull" in flags:
            r["nonnull"].append(str(key[2]))
        elif kind == "s" and key[2] == 0:
            if "-Wformat=" in flags:
                r["sentinel"] = "?"
        elif kind == "fa":
            fa.setdefault(n, {})[key[2]] = bool(flags & {"-Wformat-nonliteral", "-Wformat-security"})
        elif kind == "rn" and "marker" not in flags:
            r["returns_nonnull"] = "1"
        elif kind == "s" and r["sentinel"]:
            if "-Wformat=" not in flags and r["sentinel"] == "?":
                r["sentinel"] = "%d" % (key[2] - 1)
        elif kind == "h" and "-Wformat=" in flags:
            fmt.setdefault(n, key[2])
        elif kind == "f" and flags & {"-Wformat-nonliteral", "-Wformat-security"}:
            fmt[n] = key[2]
        elif kind == "g" and "-Wformat" in flags and "sentinel" not in r:
            pass
        elif kind == "nr" and "marker" not in flags:
            r["noreturn"] = "1"
        elif kind in ("nz", "nv") and "marker" in flags:
            kept.setdefault(n, {}).setdefault(key[2], set()).add(kind)
        elif kind == "ct" and "marker" not in flags and r["pure"]:
            r["pure"] = "const"
        elif kind == "ma" and "marker" not in flags:
            r["malloc"] = "1"
        elif kind == "as" and "marker" not in flags and n not in BUILTIN_SIZE:
            r["alloc_size"] = key[2]
    for r in rows.values():
        if r["sentinel"] == "?":
            r["sentinel"] = ""
    # A noreturn F that returns for some argument: `nonzero:k` when exactly parameter k decides (0 and an opaque value
    # both return); any other shape is left for a person (`?`, which headers-gen rejects).
    for n, by in kept.items():
        if rows[n]["noreturn"]:
            ks = sorted(by)
            rows[n]["noreturn"] = "nonzero:%d" % ks[0] if len(ks) == 1 and by[ks[0]] == {"nz", "nv"} else "?"
    for n, j in fmt.items():
        _, ps = split_params(pr[n], n)
        variadic = ps[-1] == "..."
        first = len([p for p in ps if p != "..."]) + 1 if variadic else 0
        rows[n]["format"] = "%s:%d:%d" % (fmt_kind(n), j, first)
    for n in conflict:
        if rows[n]["pure"]:
            rows[n]["pure"] = "const"
    for n in CONST_BY_STANDARD & set(rows):
        if rows[n]["pure"]:
            rows[n]["pure"] = "const"
    # format_arg: the all-literal call passes as a literal format, and the call with the unknown string in
    # parameter j does not (several parameters may carry it: ngettext's singular and plural).
    for n, by in fa.items():
        if by.get(0) is False:
            rows[n]["format_arg"] = ",".join(str(j) for j in sorted(by) if j and by[j])
    # The errno veto, last: a caller of F keeps an errno check after the call in the reference's objects.
    for n in errno_kept(res):
        if n in rows:
            rows[n]["pure"] = ""
    return rows


def errno_kept(res):
    """The functions whose `e` test kept its marker: the call may set errno, so neither pure nor const."""
    return {key[0] for key, flags, err in res.values() if key[1] == "e" and not err and "marker" in flags}


TABLE_COLUMNS = ("name", "nonnull", "wur", "noreturn", "format", "malloc", "alloc_size", "deprecated", "sentinel", "pure", "format_arg")


def nn_sets(inc, pr, cfg, keep):
    """The 1-based parameters the reference's declarations mark nonnull in configuration cfg (the `n.k` tests alone)."""
    names, heads = declared(inc, pr, cfg)
    text, meta = corpus(names, heads, pr, cfg)
    out = {}
    for key, flags, err in results(text, meta, None, keep, "ref-" + cfg, cfg).values():
        if key[1] == "n" and not err and "-Wnonnull" in flags:
            out.setdefault(key[0], set()).add(str(key[2]))
    return out


def wur_off(inc, pr, keep):
    """The functions whose ignored result (the `r` tests alone) draws -Wunused-result in the gnu configuration
    (_FORTIFY_SOURCE off; base has it on)."""
    names, heads = declared(inc, pr, "gnu")
    text, meta = corpus(names, heads, pr, "gnu", ("r",))
    return {key[0] for key, flags, err in results(text, meta, None, keep, "ref-gnu-r", "gnu").values()
            if key[1] == "r" and not err and "-Wunused-result" in flags}


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("mode", choices=["table", "check"])
    ap.add_argument("--include", default=os.path.join(ROOT, "libc-include"))
    ap.add_argument("--out", default=os.path.join(ABI, "diagattrs.tsv"))
    ap.add_argument("--keep", default="")
    ap.add_argument("--columns", default="all",
                    help="table: the comma list of columns this run writes (the others keep the table's values)")
    ap.add_argument("--kinds", default="",
                    help="check: compare only these test kinds (comma list, e.g. n,rn: the nonnull tests)")
    ap.add_argument("--config", default="base", choices=sorted(CONFIGS),
                    help="the build configuration (default base; the table is written from base only)")
    args = ap.parse_args()
    cfg = args.config
    if args.mode == "table" and cfg != "base":
        sys.exit("attr_probe: the table is written from the base configuration")
    pr = protos()
    names, heads = declared(args.include, pr, cfg)
    PTR_TYPEDEFS.update(pointer_typedefs(pr, names, heads, cfg))
    # A table run that writes only columns COLUMN_KINDS names needs only their tests (a fraction of the corpus).
    want = set(args.columns.split(",")) if args.mode == "table" and args.columns != "all" else None
    kinds = tuple(k for c in sorted(want) for k in COLUMN_KINDS[c]) if want and want <= set(COLUMN_KINDS) else None
    text, meta = corpus(names, heads, pr, cfg, kinds)
    if args.mode == "table":
        # Three independent compile sets at once: the corpus, the nonnull tests with _FORTIFY_SOURCE off (when the
        # corpus has the nonnull tests), and (when the wur column is written) the r tests with it off.
        ref, plain, plain_w = parallel([lambda: results(text, meta, None, args.keep, "ref", cfg),
                                        lambda: nn_sets(args.include, pr, "gnu", args.keep) if kinds is None or "n" in kinds else {},
                                        lambda: wur_off(args.include, pr, args.keep)
                                        if kinds is None or "wur" in want else None])
    else:
        # The reference's side and libniji's at once.
        ref, got = parallel([lambda: results(text, meta, None, args.keep, "ref", cfg),
                             lambda: results(text, meta, args.include, args.keep, "niji", cfg)])
    if args.mode == "table":
        rn = sorted(n for n, r in derive(ref, pr, names).items() if r["returns_nonnull"])
        if rn:
            # Not a column: under _FORTIFY_SOURCE the result of memcpy and kin is the destination, itself nonnull, and
            # alloca's is the compiler's own; `check` compares these lines in every configuration.
            print("attr_probe: results known non-null on the reference (rn, compared by check): %s" % " ".join(rn), file=sys.stderr)
        bad = sorted({ref[ln][0][0] for ln in ref if ref[ln][2]})
        if bad:
            print("attr_probe: %d functions have a test that did not compile on the reference side: %s" % (len(bad), " ".join(bad[:40])), file=sys.stderr)
        rows = derive(ref, pr, names)
        for r in rows.values():
            r["nonnull"] = ",".join(sorted(set(r["nonnull"]), key=int))
        # The nonnull tests again with _FORTIFY_SOURCE off (base has it on). The table has one nonnull column, so a
        # parameter marked in one build only cannot be written: stop and name it rather than pick a side.
        split = []
        for n in sorted(set(rows) | set(plain)):
            fort = set(filter(None, rows[n]["nonnull"].split(","))) if n in rows else set()
            off = plain.get(n, set())
            if fort != off:
                split.append("%s (fortify on %s, off %s)" % (n, ",".join(sorted(fort, key=int)) or "-",
                                                            ",".join(sorted(off, key=int)) or "-"))
        if split:
            sys.exit("attr_probe: the reference marks these nonnull in one _FORTIFY_SOURCE build only, which the table "
                     "cannot say: %s" % "; ".join(split))
        if plain_w is not None:
            # The `r` tests again with _FORTIFY_SOURCE off: wur `1` where the result is still checked, `fortify` where
            # only the fortified build checks it (headers-gen emits __NIJI_FWUR). Checked off only: stop and name it.
            odd = sorted(n for n in plain_w if n in rows and rows[n]["wur"] != "1")
            if odd:
                sys.exit("attr_probe: the reference checks these results with _FORTIFY_SOURCE off only: %s" % " ".join(odd))
            for n, r in rows.items():
                if r["wur"] == "1" and n not in plain_w:
                    r["wur"] = "fortify"
        cols = list(TABLE_COLUMNS[1:])
        if args.columns != "all":
            # Only the named columns come from this run; every other column keeps the table's value.
            cols = args.columns.split(",")
            old = {}
            if os.path.exists(args.out):
                with open(args.out) as f:
                    old = {r["name"]: r for r in csv.DictReader(f, delimiter="\t")}
            merged = {}
            for n in sorted(set(old) | set(rows)):
                m = {c: (old.get(n) or {}).get(c) or "" for c in TABLE_COLUMNS[1:]}
                for c in cols:
                    m[c] = rows[n][c] if n in rows else ""
                merged[n] = m
            rows, names = merged, sorted(merged)
        with open(args.out, "w") as f:
            f.write("\t".join(TABLE_COLUMNS) + "\n")
            for n in names:
                r = rows[n]
                if any(r[k] for k in TABLE_COLUMNS[1:]):
                    f.write("\t".join([n] + [r[k] for k in TABLE_COLUMNS[1:]]) + "\n")
        print("attr_probe: %d functions probed, table written to %s" % (len(names), args.out))
        return
    diff = 0
    unseen = {}  # outside base: a test line that builds on one side only (the function is not declared alike there)
    opened = {}
    known = {}
    vetoed = errno_kept(ref)
    added = additions()
    table = derive(ref, pr, names)
    kinds = args.kinds.split(",") if args.kinds else []
    focus = set().union(*(MEASURES[k] for k in kinds)) if kinds and all(k in MEASURES for k in kinds) else None
    for ln in sorted(ref):
        if args.kinds and ref[ln][0][1] not in args.kinds.split(","):
            continue
        if ref[ln][0][1] in ("bp", "pd"):
            continue  # redeclarations the table's tests rely on (bp: is the builtin const?), not compared lines
        # A prototype beyond the reference (a prototypes-additions.tsv row) has nothing to compare with where the
        # reference does not declare it: its line fails there and builds here. Printed with its decision, not counted;
        # once the reference declares it, its lines are compared like every other.
        if ref[ln][0][0] in added and ref[ln][2] and not got[ln][2]:
            known[ref[ln][0][0]] = ADDED % added[ref[ln][0][0]]
            continue
        for f in ref[ln][1] ^ got[ln][1]:
            if f not in DECIDED and f != "note":
                opened[f] = opened.get(f, 0) + 1
        # `nz`/`nv` judge only whether control returns (the marker): a warning their 0 or opaque argument draws from
        # another attribute (nonnull on a parameter whose typedef hides the pointer, qsort's comparator) is the
        # question of that attribute's own tests.
        if ref[ln][0][1] in ("nz", "nv") and ("marker" in ref[ln][1]) == ("marker" in got[ln][1]) and ref[ln][2] == got[ln][2]:
            continue
        if (cfg != "base" or focus) and ref[ln][2] != got[ln][2]:
            unseen.setdefault("reference only" if got[ln][2] else "libniji only", set()).add(ref[ln][0][0])
            continue
        # A nonnull line (n, rn) is compared on the signal it measures only, in every mode: its unit is built with
        # -fno-builtin and its null and zero arguments wake other attributes (a sentinel, a format, a deprecation),
        # which their own tests judge. The program's own build (builtins on) is compared on the DECIDED signals only,
        # through the ob line with literal arguments and the f, h and nr lines with unknown ones. A line that builds
        # on one side only is still a difference below.
        if focus is not None or (ref[ln][0][1] in MEASURES and ref[ln][2] == got[ln][2]):
            if ref[ln][1] & MEASURES[ref[ln][0][1]] != got[ln][1] & MEASURES[ref[ln][0][1]]:
                diff += 1
                print("line %d %s: reference %s, libniji %s" % (ln, " ".join(map(str, ref[ln][0])), sorted(ref[ln][1]), sorted(got[ln][1])))
            continue
        # The r, pure and errno units are built with -fno-builtin: an `r`, `p` or `e` line is judged on the signal it
        # measures (a pure F's ignored result on an r line is the p line's question; what the builtins add, the ob
        # line's).
        sig = SIGNALS.get(ref[ln][0][1])
        rf, gf = (ref[ln][1] & sig, got[ln][1] & sig) if sig else (ref[ln][1], got[ln][1])
        if decided(rf) != decided(gf) or ref[ln][2] != got[ln][2]:
            why = open_reason(ref[ln][0][0])
            n, kind = ref[ln][0][0], ref[ln][0][1]
            if not why and ref[ln][2] == got[ln][2]:
                only = decided(rf) ^ decided(gf)
                if n in vetoed and only == {"-Wunused-value"}:
                    why = ERRNO_VETO
                elif kind == "e" and "folded" in ref[ln][1] and "marker" in got[ln][1] and not table[n]["pure"]:
                    why = ERRNO_INLINE
                elif kind == "s" and only == {"-Wformat-extra-args"} and table[n]["format"]:
                    why = SENTINEL_FORMAT
            if why:
                known[ref[ln][0][0]] = why
                continue
            diff += 1
            print("line %d %s: reference %s%s, libniji %s%s" % (ln, " ".join(map(str, ref[ln][0])), sorted(ref[ln][1]), " ERR" if ref[ln][2] else "", sorted(got[ln][1]), " ERR" if got[ln][2] else ""))
    for n, why in sorted(known.items()):
        print("attr_probe: known difference, %s: %s" % (n, why))
    print("attr_probe: open (not decided by attributes, not compared): %s" % (", ".join("%s x%d" % kv for kv in sorted(opened.items())) or "none"))
    for side, ns in sorted(unseen.items()):
        print("attr_probe: %s: %d functions build their test lines on the %s side only (declared differently there; not "
              "compared): %s" % (cfg, len(ns), side.split()[0], " ".join(sorted(ns)[:30])))
    print("attr_probe: %s: %d functions, %d tests, %d differ" % (cfg, len(names), len(ref), diff))
    sys.exit(1 if diff else 0)


if __name__ == "__main__":
    main()
