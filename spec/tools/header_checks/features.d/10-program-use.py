"""A program's own `__USE_*` definition after <features.h> (libniji#40; records/decisions/D-X/D-X.1003.toml).

Spec: no clause; the reference's behaviour, black-box: spec/tools/use_macro_probe.py wrote
spec/abi/use-macro-effects.tsv on the reference system (each row: the definition, made in mode `base`, adds `+` or
removes `-` the name after `#include <header>`).

* `units(ctx)`: `USE-MACROS <macro> <base> <header>`, one unit per (macro, base, header) of the table (the EVIDENCE
  names; headers/use-macro-known.tsv lists the measured differences left, the follow-up of D-X.1003), compiled in that
  configuration with the harness's flags: `#include <features.h>`, the program's `#undef`/`#define` as the probe made
  it, `#include <header>`, then one line per row that compiles only when the name is there (`+`) or not (`-`).
* `USE-MACROS ipmitool`: libniji#40 itself, ipmitool's lib/ipmi_sel.c order (<string.h>, `#define __USE_XOPEN`,
  <time.h>), and strptime is called.
"""
import csv
import os
from collections import defaultdict

TABLE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..", "abi", "use-macro-effects.tsv")
KNOWN = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..", "..", "headers", "use-macro-known.tsv")
VALUES = {"__USE_FORTIFY_LEVEL": "0"}
# The names consumer source defines itself (D-X.1003 step 1); the probe's other names have no user to match.
EVIDENCE = {"__USE_GNU", "__USE_MISC", "__USE_XOPEN", "__USE_XOPEN2K", "__USE_XOPEN2K8", "__USE_UNIX98",
            "__USE_POSIX199309", "__USE_LARGEFILE64", "__USE_EXTERN_INLINES"}

IPMITOOL = """#include <string.h>
#define __USE_XOPEN
#include <time.h>
#include <stddef.h>
int use_macros_ipmitool(void)
{
\tstruct tm tm;
\tmemset(&tm, 0, sizeof tm);
\tif (strptime("2026-12-16", "%Y-%m-%d", &tm) == NULL)
\t\treturn -1;
\treturn tm.tm_year + 1900;
}
"""


def test_line(i, name, kind, effect):
    """One line that compiles only when (name, kind) is visible (`+`) or not (`-`)."""
    if kind == "macro":
        return f"#if{'n' if effect == '+' else ''}def {name}\n#error {name}\n#endif"
    if kind in ("struct", "union", "enum"):
        if effect == "+":
            return f"extern char use_t{i}[sizeof({kind} {name})];"
        return None  # a tag's absence has no one-line positive test; the probe saw none in the reference
    if effect == "+":
        return f"extern __typeof__({name}) *use_p{i};"
    # An ordinary name that is not declared takes any declaration (header_probe.py's test, inverted).
    return f"struct use_g{i}; extern struct use_g{i} {name};"


def read(path):
    with open(path, newline="") as f:
        return list(csv.DictReader(f, delimiter="\t"))


def rows():
    """The table's rows of the EVIDENCE names, less groups whose header the definition breaks in the reference and
    the measured differences of headers/use-macro-known.tsv (a row, or a whole group as name `*`)."""
    key = lambda r: tuple(r[c] for c in ("macro", "base", "header", "name", "kind", "effect"))
    known = {key(r) for r in read(KNOWN)}
    skip = {k[:3] for k in known if k[3] == "*"}
    table = [r for r in read(TABLE) if r["macro"] in EVIDENCE]
    skip |= {(r["macro"], r["base"], r["header"]) for r in table if r["kind"] == "include-error"}
    return [r for r in table if (r["macro"], r["base"], r["header"]) not in skip and key(r) not in known]


def units(ctx):
    groups = defaultdict(list)
    for r in rows():
        groups[(r["macro"], r["base"], r["header"])].append(r)
    out = []
    for (macro, base, header), rs in sorted(groups.items()):
        lines = ["#include <features.h>", f"#undef {macro}", f"#define {macro} {VALUES.get(macro, '')}".rstrip(),
                 f"#include <{header}>",
                 # A row may name a deprecated function (inet6_option_alloc): its presence is the test, not its use.
                 '#pragma GCC diagnostic ignored "-Wdeprecated-declarations"',
                 # An absence test (`extern struct use_gN name;`) redeclares an undeclared library builtin (strftime).
                 '#pragma GCC diagnostic ignored "-Wbuiltin-declaration-mismatch"']
        lines += [t for i, r in enumerate(rs) if (t := test_line(i, r["name"], r["kind"], r["effect"]))]
        out.append((base, f"USE-MACROS {macro} {base} {header}", "\n".join(lines) + "\n"))
    out.append(("gnu17", "USE-MACROS ipmitool", IPMITOOL))
    return out
