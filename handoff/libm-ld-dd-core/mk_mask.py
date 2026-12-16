"""Make the FMA variant with ruling 3's check: a long double head refuses (falls back) unless every
MXCSR exception is masked, one stmxcsr per call."""
import sys

t = open(sys.argv[1]).read()
for f in ("expl", "sinhl"):
    old = "long double proto_%s(long double x)\n{" % f
    if t.count(old) != 1:
        sys.exit("expected one head " + f)
    t = t.replace(old, old + "\n    if ((_mm_getcsr() & 0x1f80) != 0x1f80) /* ruling 3: every exception masked */"
                  "\n        FALLBACK(%s(x));" % f)
t = t.replace("#include <fenv.h>", "#include <fenv.h>\n#include <xmmintrin.h>", 1)
open(sys.argv[2], "w").write(t)
