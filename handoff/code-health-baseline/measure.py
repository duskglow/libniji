#!/usr/bin/env python3
"""CODE-HEALTH-BASELINE: compute candidate cleanliness signals over libniji's source (planning prototype).

Usage: python3 -I measure.py <repo root> <output dir>

Writes <output dir>/health.json (every number) and <output dir>/summary.txt (the readable view). Reads the tree only;
builds nothing. A token-level approximation (comment- and string-stripped text, brace matching), like the policy
audits: a measurement for trends and hot spots, not a proof. The production tool proposed in
handoff/code-health-baseline/CODE-HEALTH-TOOL.md replaces it.

Scope: Rust and C under crates/ (library code) and xtask/ (tooling), each file classed `src` or `test`
(a path under tests/, benches/, examples/, or a file named tests.rs/test_*.rs). Files marked `@generated` in their
first lines are counted but not measured.
"""

from __future__ import annotations

import json
import os
import re
import sys
from collections import Counter, defaultdict

LONG_FN = 80          # code lines: a function a reviewer cannot hold on one screen
HUGE_FN = 200
CC_HIGH = 25          # decision points
NEST_DEEP = 6         # brace depth inside the function body
LONG_LINE = 120       # characters (rustfmt's default width is 100)
HUGE_FILE = 2000      # code lines
CLONE_WINDOW = 8      # significant consecutive lines for a clone
CLONE2_WINDOW = 12    # the same with names and constants abstracted (a renamed copy)
SHORTCUT_SUFFIXES = ("_n", "_fast", "_short", "_quick", "_head", "_small", "_fastpath", "_slow", "_simple", "_lite",
                     "_cached", "_memo", "_opt", "2", "_v2", "_alt", "_hot", "_cold", "_inline", "_once", "_raw")
SHORTCUT_PREFIXES = ("fast_", "quick_", "short_", "small_", "cached_", "try_fast_")

RUST_KW = {"if", "while", "for", "loop"}
# a function whose name marks it as a tier in front of another implementation of the same job
TIER_RE = re.compile(r"(^|_)(fast|short|quick|head|cold|slow|onepass|cached|memo|simple|shortcut|tier|fastpath|small)(_|\d|$)")
# a static that remembers an earlier answer (a memo or cache in front of a structure)
MEMO_RE = re.compile(r"^\s*(pub(\([a-z]+\))?\s+)?static\s+(mut\s+)?([A-Z0-9_]*(CACHE|MEMO|LAST|PREV|REMEMBER|SEEN|HINT)[A-Z0-9_]*)\s*:")
C_KW = {"if", "while", "for", "case"}


def strip(text: str, rust: bool) -> tuple[str, list[bool]]:
    """Blank comments and string/char literal contents (newlines kept); also return, per line, whether it holds a
    comment."""
    out = []
    n = len(text)
    i = 0
    comment_lines: set[int] = set()
    line = 0
    while i < n:
        c = text[i]
        nx = text[i + 1] if i + 1 < n else ""
        if c == "\n":
            out.append(c)
            line += 1
            i += 1
            continue
        if c == "/" and nx == "/":
            j = text.find("\n", i)
            j = n if j < 0 else j
            comment_lines.add(line)
            out.append(" " * (j - i))
            i = j
            continue
        if c == "/" and nx == "*":
            depth = 1
            j = i + 2
            while j < n and depth:
                if rust and text.startswith("/*", j):
                    depth += 1
                    j += 2
                elif text.startswith("*/", j):
                    depth -= 1
                    j += 2
                else:
                    j += 1
            seg = text[i:j]
            for k in range(seg.count("\n") + 1):
                comment_lines.add(line + k)
            out.append("".join("\n" if ch == "\n" else " " for ch in seg))
            line += seg.count("\n")
            i = j
            continue
        if rust and c == "r" and re.match(r'r#*"', text[i:i + 10]) and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")
                                                                        or text[i - 1] == "b"):
            m = re.match(r'r(#*)"', text[i:])
            close = '"' + m.group(1)
            j = text.find(close, i + len(m.group(0)))
            j = n if j < 0 else j + len(close)
            seg = text[i:j]
            out.append('""' + "".join("\n" if ch == "\n" else " " for ch in seg[2:]))
            line += seg.count("\n")
            i = j
            continue
        if c == '"':
            j = i + 1
            while j < n and text[j] != '"':
                j += 2 if text[j] == "\\" else 1
            seg = text[i:j + 1]
            out.append('"' + "".join("\n" if ch == "\n" else " " for ch in seg[1:-1]) + '"')
            line += seg.count("\n")
            i = j + 1
            continue
        if c == "'":
            # char literal ('x', '\n', '\u{..}') versus a Rust lifetime ('a)
            if nx == "\\":
                j = text.find("'", i + 2)
                if j > 0 and j - i < 14:
                    out.append("' '" + " " * (j - i - 2))
                    i = j + 1
                    continue
            elif i + 2 < n and text[i + 2] == "'":
                out.append("' '")
                i += 3
                continue
            out.append(c)
            i += 1
            continue
        out.append(c)
        i += 1
    s = "".join(out)
    nl = s.count("\n") + 1
    return s, [k in comment_lines for k in range(nl)]


def classify(path: str) -> str:
    p = "/" + path
    base = os.path.basename(path)
    if any(x in p for x in ("/tests/", "/benches/", "/examples/", "/fuzz/")) or base in ("tests.rs", "test.rs") or \
            base.startswith("test_") or base.endswith("_tests.rs"):
        return "test"
    return "src"


def area(path: str) -> str:
    parts = path.split("/")
    if parts[0] == "crates" and len(parts) > 1:
        return parts[1]
    return parts[0]


def find_functions_rust(code: str):
    """(name, start line, end line, body start offset, body end offset, is_export) for each `fn` with a body."""
    res = []
    for m in re.finditer(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)", code):
        j = m.end()
        depth_p = 0
        depth_a = 0
        while j < len(code):
            ch = code[j]
            if ch == "(":
                depth_p += 1
            elif ch == ")":
                depth_p -= 1
            elif ch == "<":
                depth_a += 1
            elif ch == ">" and code[j - 1] != "-" and code[j - 1] != "=":
                depth_a = max(0, depth_a - 1)
            elif depth_p == 0 and ch == ";":
                j = -1
                break
            elif depth_p == 0 and ch == "{":
                break
            j += 1
        if j < 0 or j >= len(code):
            continue
        end = match_brace(code, j)
        if end < 0:
            continue
        pre = code[max(0, m.start() - 300):m.start()]
        # strings are blanked by strip(), so `extern "C"` reads `extern " "` here
        export = bool(re.search(r'(no_mangle|export_name|extern\s+"\s*"\s*$)', pre.split("}")[-1].split(";")[-1]))
        res.append((m.group(1), code.count("\n", 0, m.start()) + 1, code.count("\n", 0, end) + 1, j, end, export))
    return res


C_NOT_FN = re.compile(r"^\s*(struct|union|enum|typedef|static\s+const|const)\b|=\s*$|=\s*\{?$")


def find_functions_c(code: str):
    res = []
    depth = 0
    last = 0
    i = 0
    n = len(code)
    while i < n:
        ch = code[i]
        if ch == "#" and (i == 0 or code[i - 1] == "\n") and depth == 0:
            j = code.find("\n", i)
            while j > 0 and code[j - 1] == "\\":
                j = code.find("\n", j + 1)
            i = n if j < 0 else j
            last = i
            continue
        if ch == "{":
            if depth == 0:
                head = code[last:i]
                m = re.search(r"([A-Za-z_]\w*)\s*\([^;{}]*\)\s*(__attribute__\s*\(\(.*\)\)\s*)?$", head, re.S)
                if m and "=" not in head and not C_NOT_FN.search(head.strip().split("\n")[0] if head.strip() else ""):
                    end = match_brace(code, i)
                    if end > 0:
                        res.append((m.group(1), code.count("\n", 0, i) + 1 - head.rstrip().count("\n") + head.rstrip().count("\n"),
                                    code.count("\n", 0, end) + 1, i, end, True))
                        i = end + 1
                        last = i
                        continue
            depth += 1
        elif ch == "}":
            depth = max(0, depth - 1)
            if depth == 0:
                last = i + 1
        elif ch == ";" and depth == 0:
            last = i + 1
        i += 1
    return res


def match_brace(code: str, j: int) -> int:
    depth = 0
    for k in range(j, len(code)):
        ch = code[k]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return k
    return -1


def fn_metrics(code: str, b0: int, b1: int, rust: bool):
    body = code[b0:b1 + 1]
    lines = [ln for ln in body.split("\n") if ln.strip() not in ("", "{", "}", "};", "},", ")", ");", "),")]
    kws = RUST_KW if rust else C_KW
    words = Counter(re.findall(r"\b[a-z]+\b", body))
    decisions = sum(words[k] for k in kws) + body.count("&&") + body.count("||")
    if rust:
        decisions += body.count("=>")
    else:
        decisions += body.count("?")
    depth = 0
    maxd = 0
    for ch in body:
        if ch == "{":
            depth += 1
            maxd = max(maxd, depth)
        elif ch == "}":
            depth -= 1
    return len(lines), decisions, maxd - 1


def significant(norm: str) -> bool:
    if len(norm) < 12:
        return False
    if norm.startswith(("use ", "#[", "#![", "pub use ", "mod ", "pub mod ", "extern crate", "#include", "#define")):
        return False
    if re.fullmatch(r"[\s{}()\[\];,]*", norm):
        return False
    return True


ALLOW_RE = re.compile(r"#!?\[\s*(allow|expect)\s*\((.*?)\)\s*\]")
CFG_ALLOW_RE = re.compile(r"#!?\[\s*cfg_attr\s*\(.*?,\s*(allow|expect)\s*\((.*?)\)\s*\)\s*\]")
PROGRAM_NAMES = ["sshd", "bash", "dash", "python", "perl", "firefox", "chrome", "systemd", "gcc", "cc1", "make", "ld.so",
                 "ldconfig", "apt", "dpkg", "sudo", "login", "nscd", "busybox", "valgrind", "gdb", "java", "node", "emacs",
                 "vim", "git", "rustc", "cargo", "clang", "Xorg", "zsh", "ls", "coreutils", "getconf", "localedef"]
PROG_CMP = re.compile(r"(progname|program_invocation|argv\s*\[\s*0\s*\]|argv0|comm\b|exe_name|basename)\s*.*(==|starts_with|ends_with|eq\()")
CPU_RE = re.compile(r"(cpu|cpuid)\w*\W{0,2}(family|model|stepping)\b|\b(family|model)_id\b|GenuineIntel|AuthenticAMD|Hygon|"
                    r"\b(zen[1-5]?|skylake|haswell|icelake|sapphire_?rapids|alderlake|cascadelake)\b", re.I)
STORY_RE = re.compile(r"\b[A-Z][A-Z0-9]{2,}(?:-[A-Z0-9]{2,}){1,}(?:-\d+)?\b")
STORY_STOP = re.compile(r"^(UTF|ISO|EUC|KOI|CP\d|IBM|GB|BIG|SHIFT|JIS|TIS|ARMSCII|GEORGIAN|ANSI|RFC|IEEE|CVE|ECMA|MS|WINDOWS|"
                        r"MAC|ASCII|LATIN|HP|DEC|NATS|CSN|PT|ES|IT|DIN|EBCDIC|NF|BS|CWI|GOST|INIS|JUS|KSC|MSZ|NC|SEN|T\.|"
                        r"ANSI_X|US|UCS|X86|AMD|SSE|AVX|POSIX|XSI|LC_|C-|GNU|TCP|UDP|IP|IPV|NUL|EOF|ABI|API|ELF|DWARF|"
                        r"TLS|PIE|PIC|SIG|S_|O_|AF|SOCK|MAP|PROT|CLOCK|PATH|LD|GLIBC|R_X86|E[A-Z]+-)")
DATE_RE = re.compile(r"\((owner|coordinator)[ ,]|\bowner,? (1[0-2]|0?[1-9])-[0-3]\d\b|\b20\d\d-[01]\d-[0-3]\d\b|"
                     r"\b(1[0-2])-[0-3]\d\b(?=[:,;) ])")


CALL_RE = re.compile(r"(?<!fn )\b([A-Za-z_][A-Za-z0-9_]*)\s*(?:::<[^;{}()]*>)?\s*\(")
KEYWORDS = set("as break const continue crate else enum extern false fn for if impl in let loop match mod move mut pub ref "
               "return self Self static struct super trait true type unsafe use where while dyn Some None Ok Err".split())


def type2(norm: str) -> str:
    """A line with identifiers and numbers abstracted: two lines match when they differ only in names and constants."""
    norm = re.sub(r"\b\d[\w.]*", "N", norm)
    return re.sub(r"\b[A-Za-z_][A-Za-z0-9_]*\b", lambda m: m.group(0) if m.group(0) in KEYWORDS else "I", norm)


GEN_RE = re.compile(r"@generated|^\W*generated (by|from)\b", re.I | re.M)


def test_mod_prefixes(root: str) -> list[str]:
    """Paths of modules declared `#[cfg(test)] mod x;` (their file, or their directory with a trailing slash): test
    code that lives under src/ (regex_oracle, oracle tables)."""
    out = []
    for path in walk(root):
        if not path.endswith(".rs"):
            continue
        lines = open(os.path.join(root, path), encoding="utf-8", errors="replace").read().split("\n")
        for k, ln in enumerate(lines):
            m = re.match(r"\s*(pub(\([a-z]+\))?\s+)?mod\s+(\w+)\s*;", ln)
            if not m:
                continue
            j = k - 1
            attrs = ""
            while j >= 0 and lines[j].strip().startswith(("#[", "//")):
                attrs += lines[j]
                j -= 1
            if "#[cfg(test)]" not in attrs:
                continue
            d = os.path.dirname(path)
            stem = os.path.splitext(os.path.basename(path))[0]
            base = d if stem in ("lib", "main", "mod") else os.path.join(d, stem)
            x = m.group(3)
            out += [os.path.join(base, x + ".rs"), os.path.join(base, x) + "/"]
    return out


def walk(root: str):
    for top in ("crates", "xtask"):
        for dp, dns, fns in os.walk(os.path.join(root, top)):
            dns[:] = sorted(d for d in dns if d not in ("target", ".git"))
            for f in sorted(fns):
                if f.endswith((".rs", ".c", ".h")):
                    yield os.path.relpath(os.path.join(dp, f), root)


def main() -> int:
    root, outdir = sys.argv[1], sys.argv[2]
    os.makedirs(outdir, exist_ok=True)
    files = {}
    generated = []
    idents = Counter()           # every identifier token in stripped code, all files (src and test)
    idents_src = Counter()       # src files only
    calls_src = Counter()        # `name(` call sites in src (and generated) files
    windows2 = defaultdict(list) # renamed-identifier clone key -> [(path, i)]
    fns = []                     # dict per function
    allows = []
    long_lines = defaultdict(int)
    huge_lines = []
    windows = defaultdict(list)  # clone key -> [(path, line)]
    sig_lines = {}               # path -> list of (line, norm)
    special_prog, special_cpu = [], []
    memos = []
    hist = defaultdict(lambda: Counter())
    per_area = defaultdict(lambda: Counter())

    test_mods = test_mod_prefixes(root)
    for path in walk(root):
        with open(os.path.join(root, path), encoding="utf-8", errors="replace") as fh:
            text = fh.read()
        rust = path.endswith(".rs")
        kind = classify(path)
        if any(path == t or (t.endswith("/") and path.startswith(t)) for t in test_mods):
            kind = "test"
        ar = area(path)
        if GEN_RE.search("\n".join(text.split("\n")[:8])):
            generated.append(path)
            # a generated file's calls are still references (s10_math_gen.rs calls mathret's helpers)
            gcode, _ = strip(text, rust)
            gt = re.findall(r"\b[A-Za-z_][A-Za-z0-9_]*\b", gcode)
            idents.update(gt)
            idents_src.update(gt)
            calls_src.update(CALL_RE.findall(gcode))
            per_area[(ar, kind)]["generated_lines"] += text.count("\n")
            continue
        code, cmt = strip(text, rust)
        raw_lines = text.split("\n")
        code_lines = code.split("\n")
        ncode = sum(1 for ln in code_lines if ln.strip())
        ncmt = sum(1 for k, ln in enumerate(code_lines) if cmt[k] and k < len(raw_lines))
        files[path] = {"area": ar, "kind": kind, "code_lines": ncode, "rust": rust}
        pa = per_area[(ar, kind)]
        pa["files"] += 1
        pa["code_lines"] += ncode
        pa["comment_lines"] += ncmt
        toks = re.findall(r"\b[A-Za-z_][A-Za-z0-9_]*\b", code)
        idents.update(toks)
        if kind == "src":
            idents_src.update(toks)
            calls_src.update(CALL_RE.findall(code))
        # long lines (raw text, so comments count: a reviewer reads them too)
        for k, ln in enumerate(raw_lines):
            L = len(ln)
            if L > LONG_LINE:
                pa["long_lines"] += 1
                if L > 400:
                    pa["huge_lines"] += 1
                    huge_lines.append((L, path, k + 1))
        # history in comments: story ids and dated owner/coordinator narration
        for k, ln in enumerate(raw_lines):
            if k < len(cmt) and cmt[k]:
                ids = [x for x in STORY_RE.findall(ln) if not STORY_STOP.match(x)]
                dated = bool(DATE_RE.search(ln))
                if ids or dated:
                    pa["history_comment_lines"] += 1
                    hist[path]["lines"] += 1
                if re.search(r"\bD-[0-9X]+\.\d+", ln):
                    pa["decision_ref_lines"] += 1
        # functions
        found = find_functions_rust(code) if rust else find_functions_c(code)
        # in-file unit tests (`#[cfg(test)] mod x { ... }` and `#[test] fn`) are test code, not src
        test_ranges = []
        if rust:
            for m in re.finditer(r"#\[cfg\(test\)\]\s*(#\[[^\]]*\]\s*)*(pub(\([a-z]+\))?\s+)?mod\s+\w+\s*\{", code):
                e = match_brace(code, m.end() - 1)
                if e > 0:
                    test_ranges.append((code.count("\n", 0, m.start()) + 1, code.count("\n", 0, e) + 1))
        in_test = (lambda ln: any(a <= ln <= b for a, b in test_ranges))
        for a, b in test_ranges:
            moved = sum(1 for ln in code_lines[a - 1:b] if ln.strip())
            pa["code_lines"] -= moved
            per_area[(ar, "test")]["code_lines"] += moved
        for name, l0, l1, b0, b1, export in found:
            nl, dec, nest = fn_metrics(code, b0, b1, rust)
            attrs = " ".join(code_lines[max(0, l0 - 4):l0])
            fk = "test" if kind == "test" or in_test(l0) or "#[test]" in attrs else "src"
            fns.append({"name": name, "path": path, "line": l0, "lines": nl, "decisions": dec, "nest": nest,
                        "export": export, "area": ar, "kind": fk, "rust": rust})
        # exception sites
        if rust:
            for k, ln in enumerate(code_lines):
                for rx in (ALLOW_RE, CFG_ALLOW_RE):
                    for m in rx.finditer(ln):
                        lints = [x.strip() for x in re.split(r",", m.group(2)) if x.strip() and "reason" not in x]
                        rawl = raw_lines[k] if k < len(raw_lines) else ""
                        reason = ("reason" in rawl) or (k < len(cmt) and cmt[k]) or \
                            any(k - d >= 0 and cmt[k - d] for d in (1, 2))
                        for lint in lints:
                            allows.append({"path": path, "line": k + 1, "lint": lint, "reason": bool(reason),
                                           "area": ar, "kind": "test" if in_test(k + 1) else kind,
                                           "crate_level": ln.lstrip().startswith("#![")})
        # memo statics
        if rust and kind == "src":
            for k, ln in enumerate(code_lines):
                m = MEMO_RE.match(ln)
                if m and not in_test(k + 1):
                    memos.append((path, k + 1, m.group(4)))
                    per_area[(ar, "src")]["memo_statics"] += 1
        # special cases
        if kind == "src":
            for k, ln in enumerate(raw_lines):
                if k < len(cmt) and cmt[k] and not code_lines[k].strip():
                    continue
                for p in PROGRAM_NAMES:
                    if re.search(r'b?"' + re.escape(p) + r'(\\0)?"', ln) and (PROG_CMP.search(ln) or "==" in ln or "matches!" in ln):
                        special_prog.append((path, k + 1, ln.strip()[:160]))
                        break
                cl = code_lines[k] if k < len(code_lines) else ""
                if CPU_RE.search(cl):
                    special_cpu.append((path, k + 1, ln.strip()[:160]))
        # clone windows (src only)
        if kind == "src":
            sl = []
            for k, ln in enumerate(code_lines):
                norm = " ".join(ln.split())
                if significant(norm) and not in_test(k + 1):
                    sl.append((k + 1, norm))
            sig_lines[path] = sl
            for i in range(len(sl) - CLONE_WINDOW + 1):
                key = hash(tuple(x[1] for x in sl[i:i + CLONE_WINDOW]))
                windows[key].append((path, i))
            t2 = [type2(x[1]) for x in sl]
            for i in range(len(t2) - CLONE2_WINDOW + 1):
                win = t2[i:i + CLONE2_WINDOW]
                if len(set(win)) < CLONE2_WINDOW // 2:   # tables and repeated rows are not logic
                    continue
                windows2[hash(tuple(win))].append((path, i))

    # clones: mark covered significant lines; pair totals
    covered = defaultdict(set)
    pair_lines = Counter()
    for key, locs in windows.items():
        if len(locs) < 2:
            continue
        for path, i in locs:
            for d in range(CLONE_WINDOW):
                covered[path].add(i + d)
        uniq = sorted(set(p for p, _ in locs))
        for a in range(len(uniq)):
            for b in range(a + 1, len(uniq)):
                pair_lines[(uniq[a], uniq[b])] += 1
        if len(uniq) == 1:
            pair_lines[(uniq[0], uniq[0])] += 1
    for path, s in covered.items():
        per_area[(files[path]["area"], "src")]["dup_lines"] += len(s)
    covered2 = defaultdict(set)
    pair2 = Counter()
    for key, locs in windows2.items():
        if len(locs) < 2:
            continue
        for path, i in locs:
            for d in range(CLONE2_WINDOW):
                covered2[path].add(i + d)
        uniq = sorted(set(p for p, _ in locs))
        for a in range(len(uniq)):
            for b in range(a + 1, len(uniq)):
                pair2[(uniq[a], uniq[b])] += 1
        if len(uniq) == 1:
            pair2[(uniq[0], uniq[0])] += 1
    for path, s2 in covered2.items():
        per_area[(files[path]["area"], "src")]["dup2_lines"] += len(s2)
    for path, sl in sig_lines.items():
        per_area[(files[path]["area"], "src")]["sig_lines"] += len(sl)

    # function-level signals
    defs = Counter(f["name"] for f in fns)
    defs_src = Counter(f["name"] for f in fns if f["kind"] == "src")
    for f in fns:
        pa = per_area[(f["area"], f["kind"])]
        pa["functions"] += 1
        pa["fn_lines_total"] += f["lines"]
        if f["lines"] > LONG_FN:
            pa["long_fns"] += 1
            pa["long_fn_lines"] += f["lines"]
        if f["lines"] > HUGE_FN:
            pa["huge_fns"] += 1
        if f["decisions"] > CC_HIGH:
            pa["complex_fns"] += 1
        if f["nest"] >= NEST_DEEP:
            pa["deep_fns"] += 1
        if f["kind"] == "src" and TIER_RE.search(f["name"]):
            pa["tier_fns"] += 1
    # unreferenced functions (by name): src fns, not exported, the name never appears outside its definitions
    unref = []
    test_only = []
    for f in fns:
        if f["kind"] != "src" or f["export"] or f["name"] in ("main", "new", "drop", "fmt", "default", "from", "next"):
            continue
        uses = idents[f["name"]] - defs[f["name"]]
        uses_src = idents_src[f["name"]] - defs_src[f["name"]]
        if uses <= 0:
            unref.append(f)
            per_area[(f["area"], "src")]["unreferenced_fns"] += 1
        elif uses_src <= 0:
            test_only.append(f)
            per_area[(f["area"], "src")]["test_only_fns"] += 1
    # shortcuts beside an idiom
    shortcuts = []
    names_src = set(defs_src)
    for v in sorted(names_src):
        for suf in SHORTCUT_SUFFIXES:
            if v.endswith(suf) and v[:-len(suf)] in names_src and len(v) > len(suf) + 2 and \
                    defs_src[v] <= 2 and defs_src[v[:-len(suf)]] <= 2:
                base = v[:-len(suf)]
                shortcuts.append((base, v, calls_src[base], calls_src[v]))
        for pre in SHORTCUT_PREFIXES:
            if v.startswith(pre) and v[len(pre):] in names_src and defs_src[v] <= 2 and defs_src[v[len(pre):]] <= 2:
                base = v[len(pre):]
                shortcuts.append((base, v, calls_src[base], calls_src[v]))
    # name twins: one free-function name defined in 2+ src areas (candidate second implementation)
    by_name = defaultdict(set)
    for f in fns:
        if f["kind"] == "src" and not f["export"] and len(f["name"]) > 5 and f["lines"] >= 8:
            by_name[f["name"]].add((f["area"], f["path"], f["line"], f["lines"]))
    twins = {n: sorted(v) for n, v in by_name.items() if len({a for a, *_ in v}) >= 2}

    for a in allows:
        pa = per_area[(a["area"], a["kind"])]
        pa["allows"] += 1
        if not a["reason"]:
            pa["allows_no_reason"] += 1
    for p, _, _ in special_prog:
        per_area[(files[p]["area"], "src")]["program_special_cases"] += 1
    for p, _, _ in special_cpu:
        per_area[(files[p]["area"], "src")]["cpu_special_cases"] += 1

    # dependency graph (path deps of each crate)
    deps = {}
    for c in sorted(os.listdir(os.path.join(root, "crates"))):
        ct = os.path.join(root, "crates", c, "Cargo.toml")
        if not os.path.exists(ct):
            continue
        txt = open(ct).read()
        name = re.search(r'^name\s*=\s*"([^"]+)"', txt, re.M).group(1)
        sec = re.split(r"^\[", txt, flags=re.M)
        normal = [s for s in sec if s.startswith("dependencies]") or s.startswith("target.") and "dependencies]" in s.split("\n")[0]
                  and "dev-" not in s.split("\n")[0]]
        dev = [s for s in sec if s.startswith("dev-dependencies]")]
        deps[name] = {"dir": c, "deps": sorted(set(re.findall(r'^([A-Za-z0-9_-]+)\s*=\s*\{[^}]*(?:path|workspace)', "".join(normal), re.M))),
                      "dev_deps": sorted(set(re.findall(r'^([A-Za-z0-9_-]+)\s*=\s*\{[^}]*(?:path|workspace)', "".join(dev), re.M)))}

    totals = Counter()
    for (ar, kind), c in per_area.items():
        if kind == "src":
            totals.update(c)
    report = {
        "thresholds": {"long_fn": LONG_FN, "huge_fn": HUGE_FN, "cc_high": CC_HIGH, "nest_deep": NEST_DEEP,
                       "long_line": LONG_LINE, "huge_file": HUGE_FILE, "clone_window": CLONE_WINDOW},
        "totals_src": dict(totals),
        "per_area": {f"{a}/{k}": dict(c) for (a, k), c in sorted(per_area.items())},
        "generated_files": len(generated),
        "huge_files": sorted([(v["code_lines"], p) for p, v in files.items() if v["code_lines"] > HUGE_FILE and v["kind"] == "src"],
                             reverse=True),
        "top_long_fns": sorted([(f["lines"], f["decisions"], f["nest"], f["path"], f["line"], f["name"]) for f in fns
                                if f["kind"] == "src"], reverse=True)[:60],
        "top_complex_fns": sorted([(f["decisions"], f["lines"], f["path"], f["line"], f["name"]) for f in fns
                                   if f["kind"] == "src"], reverse=True)[:40],
        "allows_by_lint": Counter(a["lint"] for a in allows if a["kind"] == "src").most_common(),
        "allows_no_reason_by_lint": Counter(a["lint"] for a in allows if a["kind"] == "src" and not a["reason"]).most_common(),
        "allows_no_reason_sites": [(a["path"], a["line"], a["lint"]) for a in allows if a["kind"] == "src" and not a["reason"]],
        "unreferenced_fns": sorted((f["path"], f["line"], f["name"], f["lines"]) for f in unref),
        "test_only_fns": sorted((f["path"], f["line"], f["name"], f["lines"]) for f in test_only),
        "shortcuts": sorted([t for t in shortcuts if t[2] >= 10 and 1 <= t[3] <= t[2] / 4], key=lambda x: -x[2]),
        "name_twins": twins,
        "clone_pairs": [(a, b, n) for (a, b), n in pair_lines.most_common(60)],
        "clone2_pairs": [(a, b, n) for (a, b), n in pair2.most_common(80)],
        "special_program": special_prog,
        "tier_fns": sorted((f["path"], f["line"], f["name"], f["lines"]) for f in fns if f["kind"] == "src" and TIER_RE.search(f["name"])),
        "memo_statics": memos,
        "special_cpu": special_cpu,
        "history_comment_files": sorted(((c["lines"], p) for p, c in hist.items()), reverse=True)[:40],
        "huge_lines": sorted(huge_lines, reverse=True)[:40],
        "deps": deps,
    }
    with open(os.path.join(outdir, "health.json"), "w") as fh:
        json.dump(report, fh, indent=1, default=list)

    out = []
    w = out.append
    w("CODE-HEALTH-BASELINE measurement (measure.py); src = non-test, non-generated Rust and C")
    w(f"thresholds: {report['thresholds']}")
    keys = ["files", "code_lines", "functions", "long_fns", "huge_fns", "complex_fns", "deep_fns", "long_lines",
            "huge_lines", "sig_lines", "dup_lines", "dup2_lines", "allows", "allows_no_reason", "unreferenced_fns", "test_only_fns",
            "tier_fns", "memo_statics", "program_special_cases", "cpu_special_cases", "comment_lines", "history_comment_lines", "decision_ref_lines"]
    w("\nper area (src):")
    w("area".ljust(14) + " ".join(k[:9].rjust(9) for k in keys))
    for (a, k), c in sorted(per_area.items(), key=lambda x: -x[1]["code_lines"]):
        if k == "src":
            w(a.ljust(14) + " ".join(str(c[x]).rjust(9) for x in keys))
    w("TOTAL".ljust(14) + " ".join(str(totals[x]).rjust(9) for x in keys))
    w(f"\ngenerated files skipped: {len(generated)}")
    w("\nhuge files (code lines > %d):" % HUGE_FILE)
    for n, p in report["huge_files"][:30]:
        w(f"  {n:6d} {p}")
    w("\nlongest functions (lines, decisions, nest, where):")
    for t in report["top_long_fns"][:30]:
        w(f"  {t[0]:5d} {t[1]:5d} {t[2]:3d} {t[3]}:{t[4]} {t[5]}")
    w("\nmost decisions:")
    for t in report["top_complex_fns"][:20]:
        w(f"  {t[0]:5d} {t[1]:5d} {t[2]}:{t[3]} {t[4]}")
    w("\nallow by lint (src): " + ", ".join(f"{a}={n}" for a, n in report["allows_by_lint"][:25]))
    w("allow without a reason (src): " + ", ".join(f"{a}={n}" for a, n in report["allows_no_reason_by_lint"][:25]))
    w("\nshortcut beside an idiom (base, variant, base sites, variant sites):")
    for b, v, nb, nv in report["shortcuts"][:40]:
        w(f"  {b} ({nb}) / {v} ({nv})")
    w(f"\nname twins (same fn name, >= 8 lines, 2+ areas): {len(twins)}")
    for nme, v in sorted(twins.items(), key=lambda x: -sum(t[3] for t in x[1]))[:25]:
        w(f"  {nme}: " + "; ".join(f"{p}:{ln} ({n})" for _, p, ln, n in v))
    w(f"\nunreferenced fns (by name): {len(unref)}; test-only fns: {len(test_only)}")
    for t in sorted(unref, key=lambda f: -f["lines"])[:25]:
        w(f"  {t['lines']:4d} {t['path']}:{t['line']} {t['name']}")
    w("\nclone pairs (shared %d-line windows):" % CLONE_WINDOW)
    for a, b, n in report["clone_pairs"][:30]:
        w(f"  {n:5d} {a} <-> {b}")
    w("\nrenamed-copy pairs (shared %d-line windows, names abstracted):" % CLONE2_WINDOW)
    for a, b, n in report["clone2_pairs"][:40]:
        w(f"  {n:5d} {a} <-> {b}")
    w(f"\nprogram-keyed special cases: {len(special_prog)}")
    for t in special_prog[:30]:
        w(f"  {t[0]}:{t[1]} {t[2]}")
    w(f"\nCPU-keyed special cases: {len(special_cpu)}")
    for t in special_cpu[:30]:
        w(f"  {t[0]}:{t[1]} {t[2]}")
    w("\nfiles with most history comment lines:")
    for n, p in report["history_comment_files"][:20]:
        w(f"  {n:5d} {p}")
    w("\nlongest lines:")
    for L, p, ln in report["huge_lines"][:15]:
        w(f"  {L:6d} {p}:{ln}")
    w("\ncrate deps (path, normal):")
    for n, d in deps.items():
        w(f"  {n}: {', '.join(d['deps'])}")
    with open(os.path.join(outdir, "summary.txt"), "w") as fh:
        fh.write("\n".join(out) + "\n")
    print(f"code-health: {totals['code_lines']} src code lines, {totals['functions']} fns; summary in {outdir}/summary.txt")
    return 0


if __name__ == "__main__":
    sys.exit(main())
