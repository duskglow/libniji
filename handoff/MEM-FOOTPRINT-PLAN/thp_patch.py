#!/usr/bin/env python3
"""Scratch only (never committed): ask for huge pages on every heap mapping, which makes the heap behave
as it would under a system-wide THP setting of `always`. usage: thp_patch.py <crates/boundary/src/heap.rs>"""
import sys

path = sys.argv[1]
src = open(path).read()
adv = "let _ = raw::madvise({a}, {l}, 14); // MADV_HUGEPAGE (scratch THP emulation)\n        "
# map(): before its final `Some(addr)`
i = src.index("fn map(&self")
j = src.index("        Some(addr)\n", i)
src = src[:j] + "        " + adv.format(a="addr", l="len") + src[j + 8:]
# map_room(): before its final `Some(addr)`
i = src.index("fn map_room(&self")
j = src.index("        Some(addr)\n", i)
src = src[:j] + "        " + adv.format(a="start", l="head.saturating_add(len)") + src[j + 8:]
# grow(): before its final `true`
i = src.index("fn grow(&self")
j = src.index("        true\n    }", i)
src = src[:j] + "        " + adv.format(a="addr", l="len") + src[j + 8:]
open(path, "w").write(src)
print("patched", src.count("scratch THP emulation"))
