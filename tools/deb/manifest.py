#!/usr/bin/env python3
"""tools/deb/manifest.py: the Debian packages' contents as data (PKG-MANIFEST). No spec clause:
release packaging. The data: tools/deb/manifest.tsv (one row per shipped file) and
tools/deb/control.tsv (the control fields), each documented in its header.

  manifest.py lint [--products DIR]
      The tables are well formed and sorted; every text source and description exists; the
      charmap rows are exactly spec/encoding/charmaps.tsv's (SYS-ICONV-COVERAGE); with
      --products, every product a file row names is in DIR (the build's products, target/niji),
      and every product in DIR (its top level and each directory a file row reads from) is
      named by a file row or listed in UNSHIPPED. debian/control has one binary stanza per package
      of either flavour, with exactly control.tsv's Architecture, Section, Priority, Essential and
      Multi-Arch and its description's synopsis.
  manifest.py rows FLAVOUR
      The flavour's rows, resolved (both rows mapped to the coexist packages and sysroot):
      package, path, kind, source, mode, strip, tab-separated (build.sh installs them).
  manifest.py packages FLAVOUR | debug-package FLAVOUR | symbols-package FLAVOUR
      The flavour's packages; the one holding the detached debugging information; the one with
      a symbols file (each empty when there is none).
  manifest.py control FLAVOUR PACKAGE --version V --abi A --maint M --installed-size N [--provides P] [--binnmu S]
                      [--source-version SV]
      The package's DEBIAN/control. V is the flavour's version; with a binNMU suffix S (tools/deb/build.sh,
      NIJI_DEB_BINNMU) an Architecture: all package keeps V and every other is V followed by S, and each
      `$version` in a relation is the version of the package it names (package_version, relations).
      SV is the source package's version (default V; required for coexist, whose V is never the
      source's): Source is `niji (SV)` when the package's version differs from SV, else `niji`.
  manifest.py member FLAVOUR PACKAGE conffiles|triggers
      The member's text (empty: the package has no such member).
  manifest.py check FLAVOUR DEBDIR [--binnmu S]
      The .debs in DEBDIR against the tables (with S: a binNMU's, whose versions and relations are
      control()'s with S, all of one source version): exactly the flavour's packages; in each, exactly the
      rows' paths and their directories (root:root, the rows' types, modes, link targets, text
      contents), every file row stripped as its strip column says, each charmap naming itself
      in its <code_set_name> line (SYS-ICONV-COVERAGE), the control members and their
      contents, the control text (Source: `niji (<source version>)` exactly when the version
      differs from it; a coexist package's source version is the system flavour's of the same
      date and serial, <abi>+niji<date>.<n>-<rev>), Installed-Size and md5sums. Prints one "check: FAIL ..." line per
      problem and exits 1 when there is any.
"""
import gzip
import hashlib
import io
import os
import re
import subprocess
import sys
import tarfile
import tempfile
import textwrap

HERE = os.path.dirname(os.path.abspath(__file__))
FLAVOURS = ("both", "coexist", "system")
KINDS = ("file", "text", "gzip", "link", "changelog", "dir")
STRIPS = ("none", "unneeded", "debug", "archive")
SYSROOT = "usr/lib/niji/"
# A both row's package in the coexist flavour (its path goes under SYSROOT).
COEXIST = {"libc6": "niji6", "libc6-dev": "niji6-dev"}
# Control fields after the fixed ones, in the order the build writes them (deb-control(5)).
FIXED = ("Package", "Source", "Version", "Architecture", "Maintainer", "Installed-Size")
ORDER = ("Essential", "Multi-Arch", "Pre-Depends", "Depends", "Recommends", "Suggests", "Provides",
         "Breaks", "Conflicts", "Replaces", "Section", "Priority")
# The relation fields: each `$version` in them is the version of the package it names (relations()).
RELATIONS = ("Pre-Depends", "Depends", "Recommends", "Suggests", "Breaks", "Conflicts", "Replaces")
MEMBERS = ("triggers", "symbols", "debug")
REQUIRED = ("Architecture", "Section", "Priority")
# The products (regular files at the top of the build's products directory or in a directory a
# file row reads from, dot files and symbolic links aside) that no file row ships, each with why; lint --products refuses any other product no
# file row names, so a new product cannot be left out of the packages unnoticed.
# The charmaps iconv_open reads (SYS-ICONV-COVERAGE, D-6.8): `cargo xtask so` writes one product
# charmaps/<name> per row of CHARMAP_SPEC, and libc6 ships each as CHARMAPS<name> (lint checks the
# rows against the table; check, that each shipped charmap names itself in its <code_set_name> line).
CHARMAP_SPEC = "spec/encoding/charmaps.tsv"
CHARMAPS = "usr/share/i18n/charmaps/"
UNSHIPPED = {
    "libc.so": "the packages ship the linker script tools/deb/<flavour>/libc-so.ld as libc.so",
    "libm.so.6.source-digest": "the build's cache key for libm.so.6, not a library file",
    "include/niji/native.h": "the native C ABI's header (include/), staged beside the C headers for the build's own "
                             "programs; shipping it is a new public interface, not decided",
}


def die(msg):
    sys.stderr.write("manifest.py: %s\n" % msg)
    sys.exit(2)


def table(name, ncol):
    """The data rows of tools/deb/NAME: (line number, fields)."""
    rows = []
    with open(os.path.join(HERE, name), encoding="utf-8") as f:
        for n, line in enumerate(f, 1):
            line = line.rstrip("\n")
            if not line or line.startswith("#"):
                continue
            rows.append((n, line.split("\t")))
    return rows


def lint_errors(products=None):
    errs = []
    man = table("manifest.tsv", 8)
    ctl = table("control.tsv", 3)
    for name, rows, ncol in (("manifest.tsv", man, 8), ("control.tsv", ctl, 3)):
        prev = None
        for n, f in rows:
            line = "\t".join(f)
            if len(f) != ncol or any(x == "" for x in f):
                errs.append("%s:%d: %d non-empty tab-separated fields expected, %d given" % (name, n, ncol, len(f)))
            if prev is not None and line.encode() <= prev.encode():
                errs.append("%s:%d: not sorted (LC_ALL=C sort) or a duplicate: %s" % (name, n, line[:80]))
            prev = line
    seen = {}
    for n, f in man:
        if len(f) != 8:
            continue
        fl, pkg, path, kind, src, mode, strip, _note = f
        where = "manifest.tsv:%d" % n
        if fl not in FLAVOURS:
            errs.append("%s: flavour %s (%s)" % (where, fl, ", ".join(FLAVOURS)))
        if fl == "both" and pkg not in COEXIST:
            errs.append("%s: a both row's package is one of %s, not %s" % (where, ", ".join(COEXIST), pkg))
        if not re.fullmatch(r"[a-z0-9][a-z0-9+.-]+", pkg):
            errs.append("%s: package name %s" % (where, pkg))
        if path.startswith("/") or path.endswith("/") or ".." in path.split("/") or "//" in path or path.startswith("./"):
            errs.append("%s: path %s is not a relative path without . or .. parts" % (where, path))
        if path.startswith("DEBIAN/") and (path.count("/") != 1 or kind != "text"):
            errs.append("%s: a maintainer script is DEBIAN/<name> of kind text" % where)
        if kind not in KINDS:
            errs.append("%s: kind %s (%s)" % (where, kind, ", ".join(KINDS)))
        if strip not in STRIPS:
            errs.append("%s: strip %s (%s)" % (where, strip, ", ".join(STRIPS)))
        if kind != "file" and strip != "none":
            errs.append("%s: strip %s on a %s row (only a file is stripped)" % (where, strip, kind))
        if kind == "link":
            if mode != "-":
                errs.append("%s: a link's mode is -, not %s" % (where, mode))
        elif not re.fullmatch(r"0[0-7]{3}", mode):
            errs.append("%s: mode %s is not four octal digits" % (where, mode))
        if kind == "file":
            # `@` inside a name: the locale sources' modifiers (ca_ES@valencia, LOCALE-SOURCES-GEN).
            # include/<path>: libniji's C headers (slice 20), staged by `cargo xtask so` in subdirectories.
            if not re.fullmatch(r"[A-Za-z0-9_+-][A-Za-z0-9_.+-]*(/[A-Za-z0-9_+-][A-Za-z0-9_.+@-]*)?", src) and not \
                    re.fullmatch(r"include(/[A-Za-z0-9_+-][A-Za-z0-9_.+-]*)+", src):
                errs.append("%s: a file row's source is a product name or <dir>/<name>, not %s" % (where, src))
            elif products is not None and not os.path.isfile(os.path.join(products, src)):
                errs.append("%s: product %s is not in %s (cargo xtask so writes no such file)" % (where, src, products))
        elif kind in ("text", "gzip"):
            if not os.path.isfile(os.path.join(HERE, src)) or ".." in src.split("/"):
                errs.append("%s: %s source %s is not a file under tools/deb/" % (where, kind, src))
        elif kind in ("changelog", "dir") and src != "-":
            errs.append("%s: a %s row's source is -, not %s" % (where, kind, src))
        for flav in (("coexist", "system") if fl == "both" else (fl,)):
            if flav not in ("coexist", "system"):
                continue
            p, q = resolve(flav, fl, pkg, path)
            if (flav, p, q) in seen:
                errs.append("%s: %s %s %s again (first at line %d)" % (where, flav, p, q, seen[(flav, p, q)]))
            seen[(flav, p, q)] = n
    for (flav, p, q), n in seen.items():
        parent = q
        while "/" in parent:
            parent = parent.rsplit("/", 1)[0]
            if (flav, p, parent) in seen:
                errs.append("manifest.tsv:%d: %s is a row and a directory of %s" % (seen[(flav, p, parent)], parent, q))
    errs += charmap_errors(man)
    if products is not None and os.path.isdir(products):
        shipped = {f[4] for (_n, f) in man if len(f) == 8 and f[3] == "file"}
        # The top level, and each product directory a file row reads from (charmaps/): every file
        # of it is shipped.
        dirs = [""] + sorted({s.split("/")[0] for s in shipped if "/" in s})
        # include/ (slice 20's headers) is a tree: each of its subdirectories is checked too.
        if "include" in dirs and os.path.isdir(os.path.join(products, "include")):
            for sub, _ds, _fs in sorted(os.walk(os.path.join(products, "include"))):
                rel = os.path.relpath(sub, products)
                if rel != "include":
                    dirs.append(rel)
        for d in dirs:
            top = os.path.join(products, d)
            for name in (sorted(os.listdir(top)) if os.path.isdir(top) else []):
                # A symbolic link among the products (libresolv.so -> libresolv.so.2, for the
                # build's own links) is not shipped as a file: the packages make their links from
                # link rows.
                q = os.path.join(top, name)
                name = d + "/" + name if d else name
                if name.split("/")[-1].startswith(".") or os.path.islink(q) or not os.path.isfile(q):
                    continue
                if name not in shipped and name not in UNSHIPPED:
                    errs.append("manifest.tsv: product %s is in %s and no file row ships it (add its row, or list it in "
                                "manifest.py's UNSHIPPED with why)" % (name, products))
    pkgs = {p for (_f, p, _q) in seen}
    cpkgs = set()
    for n, f in ctl:
        if len(f) != 3:
            continue
        pkg, field, _value = f
        cpkgs.add(pkg)
        if field not in ORDER + MEMBERS and field != "Architecture":
            errs.append("control.tsv:%d: field %s (Architecture, %s; members %s)" % (n, field, ", ".join(ORDER), ", ".join(MEMBERS)))
        if field == "symbols" and not os.path.isfile(os.path.join(HERE, "..", "..", f[2])):
            errs.append("control.tsv:%d: symbols generator %s does not exist" % (n, f[2]))
    for p in sorted(pkgs | cpkgs):
        if p not in pkgs:
            errs.append("control.tsv: package %s has no manifest row" % p)
            continue
        if p not in cpkgs:
            errs.append("control.tsv: package %s (manifest) has no control fields" % p)
            continue
        have = {f[1] for _n, f in ctl if f[0] == p}
        for r in REQUIRED:
            if r not in have:
                errs.append("control.tsv: package %s has no %s" % (p, r))
        if not os.path.isfile(os.path.join(HERE, "description", p)):
            errs.append("tools/deb/description/%s is missing" % p)
    if not errs:
        errs += debian_control_errors(ctl)
    return errs


# The fields of debian/control's binary stanzas that repeat control.tsv (dpkg-source and dpkg-genchanges
# read them; the packages' own control files come from control.tsv through build.sh).
DEBIAN_FIELDS = ("Architecture", "Section", "Priority", "Essential", "Multi-Arch")


def toolchain_errors(build_depends):
    """The compiler the tree declares, in step with the ones it is built with (owner 2026-11-30, D-X.185): the
    workspace's rust-version is the minimum, an exact release X.Y.Z (cargo refuses an older compiler up front;
    `cargo xtask precheck`'s `msrv` builds the tree with that release), no newer than rust-toolchain.toml's pin
    (what the gate tests), and debian/control's Build-Depends name cargo (>= X.Y.Z) and rustc (>= X.Y.Z)."""
    top = os.path.join(HERE, "..", "..")
    try:
        with open(os.path.join(top, "rust-toolchain.toml"), encoding="utf-8") as f:
            pin = re.search(r'^channel = "(\d+)\.(\d+)\.(\d+)"$', f.read(), re.M)
        with open(os.path.join(top, "Cargo.toml"), encoding="utf-8") as f:
            declared = re.findall(r'^rust-version = "([^"]*)"$', f.read(), re.M)
    except OSError as e:
        return ["toolchain: %s" % e]
    if not pin:
        return ['rust-toolchain.toml: no channel = "X.Y.Z" (an exact stable release)']
    if len(declared) != 1 or not re.fullmatch(r"\d+\.\d+\.\d+", declared[0]):
        return ['Cargo.toml: rust-version %s: want one exact release "X.Y.Z", the minimum compiler (D-X.185)' % (declared or "missing")]
    full, low = ".".join(pin.groups()), declared[0]
    errs = []
    if tuple(map(int, low.split("."))) > tuple(map(int, pin.groups())):
        errs.append("Cargo.toml: rust-version %s is newer than rust-toolchain.toml's pin %s" % (low, full))
    deps = {d.strip() for d in build_depends.split(",")}
    for tool in ("cargo", "rustc"):
        if "%s (>= %s)" % (tool, low) not in deps:
            errs.append("debian/control: Build-Depends has no %s (>= %s) (Cargo.toml's rust-version)" % (tool, low))
    return errs


def debian_control_errors(ctl):
    """debian/control's binary stanzas against the tables: one per package of either flavour, each with
    exactly control.tsv's DEBIAN_FIELDS and its description's synopsis, no other field."""
    path = os.path.join(HERE, "..", "..", "debian", "control")
    try:
        with open(path, encoding="utf-8") as f:
            text = f.read()
    except OSError as e:
        return ["debian/control: %s" % e]
    stanzas, cur, key = [], {}, None
    for line in text.split("\n"):
        if line.startswith("#"):
            continue
        if not line.strip():
            if cur:
                stanzas.append(cur)
            cur, key = {}, None
        elif line[0] in " \t" and key:
            cur[key] += "\n" + line
        elif ":" in line:
            key, value = line.split(":", 1)
            cur[key] = value.strip()
        else:
            return ["debian/control: not a field: %s" % line[:80]]
    if cur:
        stanzas.append(cur)
    errs = []
    if not stanzas or "Source" not in stanzas[0]:
        return ["debian/control: the first stanza is not the Source stanza"]
    errs += toolchain_errors(stanzas[0].get("Build-Depends", ""))
    want = set(packages("coexist")) | set(packages("system"))
    got = [s.get("Package", "") for s in stanzas[1:]]
    if sorted(got) != sorted(want):
        errs.append("debian/control: binary stanzas %s, the tables' packages %s" % (" ".join(sorted(got)), " ".join(sorted(want))))
    for s in stanzas[1:]:
        p = s.get("Package", "")
        if p not in want:
            continue
        fs = {k: v for k, v in fields(p) if k in DEBIAN_FIELDS}
        have = {k: v for k, v in s.items() if k in DEBIAN_FIELDS}
        if have != fs:
            errs.append("debian/control: %s has %s, control.tsv %s" % (p, sorted(have.items()), sorted(fs.items())))
        extra = sorted(set(s) - set(DEBIAN_FIELDS) - {"Package", "Description"})
        if extra:
            errs.append("debian/control: %s has %s (the package's control file comes from control.tsv)" % (p, ", ".join(extra)))
        with open(os.path.join(HERE, "description", p), encoding="utf-8") as f:
            synopsis = f.readline().rstrip("\n")
        if s.get("Description") != synopsis:
            errs.append("debian/control: %s's Description is not tools/deb/description/%s's synopsis %r" % (p, p, synopsis))
    return errs


def charmap_errors(man):
    """SYS-ICONV-COVERAGE: the system flavour's libc6 ships exactly one charmap row per row of
    spec/encoding/charmaps.tsv, CHARMAPS/<name> from the product charmaps/<name>."""
    errs = []
    spec = os.path.join(HERE, "..", "..", CHARMAP_SPEC)
    try:
        with open(spec, encoding="utf-8") as f:
            want = {ln.split("\t")[0] for ln in f.read().splitlines()
                    if ln and not ln.startswith("#") and ln.split("\t")[0] != "name"}
    except OSError as e:
        return ["%s: %s" % (CHARMAP_SPEC, e)]
    got = {}
    for n, f in man:
        if len(f) == 8 and f[3] == "file" and f[4].startswith("charmaps/"):
            name = f[4].split("/", 1)[1]
            got[name] = n
            if (f[0], f[1], f[2], f[5], f[6]) != ("system", "libc6", CHARMAPS + name, "0644", "none"):
                errs.append("manifest.tsv:%d: the charmap %s is system libc6 %s%s, mode 0644, strip none" % (n, name, CHARMAPS, name))
    # LOCALE-CHARMAPS-GEN: the charmaps generated from the built-in codecs, gzipped, in locales;
    # never a second file for a charset libc6 already ships in the same directory.
    for n, f in man:
        if len(f) == 8 and f[3] == "file" and f[4].startswith("locale-charmaps/"):
            name = f[4].split("/", 1)[1]
            if not name.endswith(".gz") or (f[0], f[1], f[2], f[5], f[6]) != ("system", "locales", CHARMAPS + name, "0644", "none"):
                errs.append("manifest.tsv:%d: the generated charmap %s is system locales %s%s (<name>.gz), mode 0644, strip none"
                            % (n, name, CHARMAPS, name))
            elif name[:-len(".gz")] in want:
                errs.append("manifest.tsv:%d: the generated charmap %s is also %s's charmap %s" % (n, name, CHARMAP_SPEC, name[:-3]))
    for name in sorted(want - set(got)):
        errs.append("manifest.tsv: no row ships the charmap %s (%s)" % (name, CHARMAP_SPEC))
    for name in sorted(set(got) - want):
        errs.append("manifest.tsv:%d: the charmap %s is not a row of %s" % (got[name], name, CHARMAP_SPEC))
    return errs


def resolve(flavour, fl, pkg, path):
    if fl == "both" and flavour == "coexist":
        return COEXIST[pkg], SYSROOT + path
    return pkg, path


def rows(flavour):
    out = []
    for _n, f in table("manifest.tsv", 8):
        fl, pkg, path, kind, src, mode, strip, _note = f
        if fl == flavour or fl == "both":
            p, q = resolve(flavour, fl, pkg, path)
            out.append((p, q, kind, src, mode, strip))
    return out


def packages(flavour):
    return sorted({r[0] for r in rows(flavour)})


def fields(pkg):
    return [(f[1], f[2]) for _n, f in table("control.tsv", 3) if f[0] == pkg]


def member_package(flavour, member):
    pk = [p for p in packages(flavour) if any(k == member for k, _v in fields(p))]
    if len(pk) > 1:
        die("%s: more than one package has a %s row: %s" % (flavour, member, " ".join(pk)))
    return pk[0] if pk else ""


def expand(text, subst):
    for k in sorted(subst, key=len, reverse=True):
        text = text.replace("$" + k, subst[k])
    if re.search(r"\$[a-z]", text):
        die("an unknown placeholder in: %s" % text)
    return text


def package_version(pkg, version, binnmu):
    """PKG's version in a build of source version VERSION: a binNMU (BINNMU, its suffix, e.g. +0yohane1)
    rebuilds only the architecture-dependent packages, so an Architecture: all one keeps VERSION."""
    return version if dict(fields(pkg)).get("Architecture") == "all" else version + binnmu


def relations(text, version, binnmu):
    """A relation field with each `$version` the version of the package its atom names: within the
    architecture-dependent packages their binary version, on an Architecture: all package the source
    version (a binNMU leaves those as they were)."""
    def atom(a):
        if "$version" not in a:
            return a
        name = a.split()[0].split(":")[0]
        if not fields(name):
            die("relation '%s': $version of a package control.tsv does not describe" % a.strip())
        return a.replace("$version", package_version(name, version, binnmu))
    return ",".join("|".join(atom(a) for a in alt.split("|")) for alt in text.split(","))


def source_field(own, source):
    """The Source field of a package of version OWN built from source version SOURCE: the version in
    parentheses when the two differ (Debian Policy 5.6.1), so that an archive (reprepro, dak) can match the
    binary to its source: niji6/niji6-dev always, every Architecture: amd64 package of a binNMU."""
    return "niji" if own == source else "niji (%s)" % source


def control(flavour, pkg, version, abi, maint, size, provides, binnmu="", source=None):
    # The administrator's programs (usr/sbin) first, then usr/bin, each sorted by name.
    progs = [os.path.basename(q) for (_d, q) in sorted(
        (q.split("/")[1] != "sbin", q) for (p, q, kind, _s, _m, _t) in rows(flavour)
        if p == pkg and kind == "file" and q.split("/")[:2] in (["usr", "bin"], ["usr", "sbin"]))]
    # The source package's version: the system flavour's own (tools/deb/source.sh); a coexist package's
    # version is never the source's, so it must be named.
    if source is None:
        if flavour == "coexist":
            die("%s: the coexist flavour needs the source version (--source-version)" % pkg)
        source = version
    own = package_version(pkg, version, binnmu)
    subst = {"version": own, "abi": abi, "provides": provides, "programs": ", ".join(progs)}
    fs = dict(fields(pkg))
    if "Provides" in fs and "$provides" in fs["Provides"] and not provides:
        die("%s: Provides names $provides and none was given" % pkg)
    lines = ["Package: " + pkg, "Source: " + source_field(own, source), "Version: " + own, "Architecture: " + fs["Architecture"],
             "Maintainer: " + maint, "Installed-Size: " + str(size)]
    lines += ["%s: %s" % (k, expand(relations(fs[k], version, binnmu) if k in RELATIONS else fs[k], subst))
              for k in ORDER if k in fs]
    with open(os.path.join(HERE, "description", pkg), encoding="utf-8") as f:
        desc = expand(f.read(), subst)
    # An expanded placeholder ($programs) can make a line longer than lintian's 80 columns
    # (extended-description-line-too-long): rewrap such a line, each new line one space in.
    desc = "\n".join(
        l if len(l) <= 80 else "\n".join(textwrap.wrap(l, 79, initial_indent="", subsequent_indent=" ",
                                                       break_long_words=False, break_on_hyphens=False))
        for l in desc.split("\n"))
    return "\n".join(lines) + "\nDescription: " + desc


def member(flavour, pkg, name):
    if name == "conffiles":
        return "".join(sorted("/%s\n" % q for (p, q, _k, _s, _m, _t) in rows(flavour) if p == pkg and q.startswith("etc/")))
    if name == "triggers":
        return "".join(v + "\n" for k, v in fields(pkg) if k == "triggers")
    die("member %s: conffiles or triggers" % name)
    return ""


def sections(data):
    """The section names readelf reports for an ELF file or an archive's members."""
    with tempfile.NamedTemporaryFile() as t:
        t.write(data)
        t.flush()
        out = subprocess.run(["readelf", "-SW", t.name], capture_output=True, text=True, check=False).stdout
    return set(re.findall(r"\]\s+(\.[A-Za-z0-9_.]+)\s", out))


def strip_fault(strip, data):
    secs = sections(data)
    if not secs:
        # An archive without members (libg.a, ...) has no sections to strip.
        return "" if strip == "archive" and data.startswith(b"!<arch>\n") else "readelf reports no sections"
    bad = sorted(s for s in secs if s.startswith(".debug_") or s == ".comment" or (strip != "archive" and s == ".symtab"))
    return "has %s" % " ".join(bad) if bad else ""


def deb_tar(deb, what):
    r = subprocess.run(["dpkg-deb", what, deb], capture_output=True, check=False)
    if r.returncode != 0:
        return None
    return tarfile.open(fileobj=io.BytesIO(r.stdout))


def norm(name):
    name = name[2:] if name.startswith("./") else name
    return name.rstrip("/")


def check(flavour, debdir, binnmu=""):
    fails = []
    fail = fails.append
    for e in lint_errors():
        fail("manifest: " + e)
    if fails:
        return fails
    debs = sorted(os.path.join(debdir, d) for d in os.listdir(debdir) if d.endswith(".deb"))
    by_pkg = {}
    for deb in debs:
        p = subprocess.run(["dpkg-deb", "-f", deb, "Package"], capture_output=True, text=True, check=False).stdout.strip()
        by_pkg[p] = deb
    want = packages(flavour)
    if sorted(by_pkg) != want:
        fail("packages are '%s', not the manifest's '%s'" % (" ".join(sorted(by_pkg)), " ".join(want)))
    dbg = member_package(flavour, "debug")
    ndebug = sum(1 for r in rows(flavour) if r[5] == "debug")
    sources = {}
    for pkg in want:
        if pkg not in by_pkg:
            continue
        sources[pkg] = check_package(flavour, pkg, by_pkg[pkg], pkg == dbg, ndebug, fail, binnmu)
    # One build: every package of one source version (with a binNMU, the version before its suffix).
    if len(set(sources.values()) - {None}) > 1:
        fail("the packages are of more than one source version: %s" % ", ".join("%s %s" % kv for kv in sorted(sources.items())))
    return fails


def check_package(flavour, pkg, deb, is_dbg, ndebug, fail, binnmu=""):
    mine = [r for r in rows(flavour) if r[0] == pkg]
    data = deb_tar(deb, "--fsys-tarfile")
    ctrl = deb_tar(deb, "--ctrl-tarfile")
    if data is None or ctrl is None:
        fail("%s: dpkg-deb cannot read %s" % (pkg, deb))
        return
    # The expected data entries: path -> row (None: a directory a path needs).
    exp = {}
    for r in mine:
        if r[1].startswith("DEBIAN/"):
            continue
        exp[r[1]] = r
        d = r[1]
        while "/" in d:
            d = d.rsplit("/", 1)[0]
            exp.setdefault(d, None)
    members = {}
    size = 0
    files = {}
    ndbg = 0
    for m in data.getmembers():
        name = norm(m.name)
        if name in ("", "."):
            continue
        size += (m.size + 1023) // 1024 if m.isreg() else 1
        if m.uid != 0 or m.gid != 0 or m.uname != "root" or m.gname != "root":
            fail("%s: %s is owned by %s/%s (%d/%d), not root/root" % (pkg, name, m.uname, m.gname, m.uid, m.gid))
        if m.isreg():
            files[name] = data.extractfile(m).read()
        members[name] = m
        if is_dbg and re.fullmatch(r"usr/lib(/debug(/\.build-id(/[0-9a-f]{2}(/[0-9a-f]{2,}\.debug)?)?)?)?", name):
            if name.endswith(".debug"):
                ndbg += 1
                if not m.isreg() or m.mode & 0o7777 != 0o644:
                    fail("%s: %s is not a file of mode 0644" % (pkg, name))
            elif not m.isdir() or m.mode & 0o7777 != 0o755:
                fail("%s: %s is not a directory of mode 0755" % (pkg, name))
            continue
        if name not in exp:
            fail("%s: %s is shipped and the manifest does not list it" % (pkg, name))
            continue
        r = exp[name]
        if r is None or r[2] == "dir":
            if not m.isdir() or m.mode & 0o7777 != 0o755:
                fail("%s: %s is not a directory of mode 0755" % (pkg, name))
            continue
        _p, path, kind, src, mode, strip = r
        if kind == "link":
            if not m.issym() or m.linkname != src:
                fail("%s: %s is not a link to %s (%s)" % (pkg, path, src, m.linkname if m.issym() else "type %s" % m.type.decode()))
            continue
        if not m.isreg():
            fail("%s: %s is not a regular file" % (pkg, path))
            continue
        if m.mode & 0o7777 != int(mode, 8):
            fail("%s: %s has mode %04o, not %s" % (pkg, path, m.mode & 0o7777, mode))
        body = files[name]
        if kind == "text" and body != open(os.path.join(HERE, src), "rb").read():
            fail("%s: %s differs from tools/deb/%s" % (pkg, path, src))
        if kind == "gzip" and gzip.decompress(body) != open(os.path.join(HERE, src), "rb").read():
            fail("%s: %s is not tools/deb/%s compressed" % (pkg, path, src))
        if kind == "changelog" and not gzip.decompress(body).startswith(b"niji ("):
            fail("%s: %s is not a niji changelog" % (pkg, path))
        if kind == "file" and src.startswith(("charmaps/", "locale-charmaps/")):
            name = src.split("/", 1)[1]
            if src.startswith("locale-charmaps/"):
                # LOCALE-CHARMAPS-GEN: gzip -9n of the generated text.
                name = name[:-len(".gz")] if name.endswith(".gz") else name
                body = gzip.decompress(body)
            if ("<code_set_name> %s" % name).encode() not in body.splitlines():
                fail("%s: %s does not name itself in a '<code_set_name> %s' line" % (pkg, path, name))
        if kind == "file" and strip != "none":
            why = strip_fault(strip, body)
            if why:
                fail("%s: %s is not stripped (strip %s): %s" % (pkg, path, strip, why))
    for name in sorted(set(exp) - set(members)):
        fail("%s: the manifest lists %s and the package does not ship it" % (pkg, name))
    if is_dbg and ndbg != ndebug:
        fail("%s: %d detached debugging files, the manifest has %d strip debug rows" % (pkg, ndbg, ndebug))
    # Control members.
    cm = {norm(m.name): m for m in ctrl.getmembers() if norm(m.name) not in ("", ".")}
    want = {"control", "md5sums"}
    if member(flavour, pkg, "conffiles"):
        want.add("conffiles")
    if member(flavour, pkg, "triggers"):
        want.add("triggers")
    if any(k == "symbols" for k, _v in fields(pkg)):
        want |= {"symbols", "shlibs"}
    scripts = {r[1].split("/", 1)[1]: r for r in mine if r[1].startswith("DEBIAN/")}
    want |= set(scripts)
    if set(cm) != want:
        fail("%s: control members '%s', not '%s'" % (pkg, " ".join(sorted(cm)), " ".join(sorted(want))))

    def text(name):
        return ctrl.extractfile(cm[name]).read().decode() if name in cm else ""
    for name, r in scripts.items():
        if name in cm:
            if cm[name].mode & 0o7777 != int(r[4], 8):
                fail("%s: DEBIAN/%s has mode %04o, not %s" % (pkg, name, cm[name].mode & 0o7777, r[4]))
            if text(name).encode() != open(os.path.join(HERE, r[3]), "rb").read():
                fail("%s: DEBIAN/%s differs from tools/deb/%s" % (pkg, name, r[3]))
    for name in sorted(set(cm) - set(scripts)):
        if cm[name].mode & 0o7777 != 0o644:
            fail("%s: DEBIAN/%s has mode %04o, not 0644" % (pkg, name, cm[name].mode & 0o7777))
    for name in ("conffiles", "triggers"):
        if name in want and text(name) != member(flavour, pkg, name):
            fail("%s: %s is '%s', not '%s'" % (pkg, name, text(name).strip().replace("\n", " "), member(flavour, pkg, name).strip().replace("\n", " ")))
    got = text("control")
    f = dict(re.findall(r"^([A-Za-z-]+): (.*)$", got, re.M))
    version = f.get("Version", "")
    abi = version.split("+", 1)[0] if "+niji" in version else "2.39"
    # The source version: an architecture-dependent package of a binNMU carries the suffix (control()
    # then expects it back, and the relations at their targets' versions).
    source = version
    if binnmu and dict(fields(pkg)).get("Architecture") != "all":
        if version.endswith(binnmu):
            source = version[:-len(binnmu)]
        else:
            fail("%s: version %s lacks the binNMU suffix %s" % (pkg, version, binnmu))
    # The source package's version (Source, Debian Policy 5.6.1): the system flavour's version before any
    # suffix; a coexist package names it, and it must be the system version of the same date and serial
    # (tools/deb/version.sh; any revision). control() then expects `niji (...)` exactly when it differs.
    srcv = source
    if flavour == "coexist":
        m = re.match(r"0\.0~snapshot([0-9]{8})\.([1-9][0-9]*)\+", source)
        s = re.fullmatch(r"niji \((%s\+niji([0-9]{8})\.([1-9][0-9]*)-[A-Za-z0-9.+~]+)\)" % re.escape(abi), f.get("Source", ""))
        if not m:
            fail("%s: version %s is not 0.0~snapshot<date>.<n>+<commit>" % (pkg, version))
        elif not s or s.group(2, 3) != m.group(1, 2):
            fail("%s: Source is '%s', not 'niji (%s+niji%s.%s-<revision>)'" % (pkg, f.get("Source", ""), abi, m.group(1), m.group(2)))
        else:
            srcv = s.group(1)
    expect = control(flavour, pkg, source, abi, f.get("Maintainer", ""), f.get("Installed-Size", ""), f.get("Provides", "") or "-",
                     binnmu, srcv)
    if got != expect:
        g, e = got.splitlines(), expect.splitlines()
        i = next((k for k in range(max(len(g), len(e))) if k >= len(g) or k >= len(e) or g[k] != e[k]), 0)
        fail("%s: control line %d is '%s', not '%s'" % (pkg, i + 1, g[i] if i < len(g) else "(none)", e[i] if i < len(e) else "(none)"))
    if f.get("Installed-Size") != str(size):
        fail("%s: Installed-Size %s, the data is %d KiB" % (pkg, f.get("Installed-Size"), size))
    sums = {}
    for line in text("md5sums").splitlines():
        h, _sp, path = line.partition("  ")
        sums[path] = h
    if sums != {k: hashlib.md5(v).hexdigest() for k, v in files.items()}:
        fail("%s: md5sums does not list exactly the package's files with their sums" % pkg)
    return source if srcv == source else "%s (source %s)" % (source, srcv)


def main(argv):
    if not argv:
        die("usage: see the header of tools/deb/manifest.py")
    cmd, args = argv[0], argv[1:]
    if cmd == "lint":
        products = None
        if args[:1] == ["--products"] and len(args) == 2:
            products = args[1]
        elif args:
            die("usage: manifest.py lint [--products DIR]")
        errs = lint_errors(products)
        for e in errs:
            print("manifest: FAIL " + e)
        if errs:
            return 1
        print("manifest: OK (%d rows, %d control rows)" % (len(table("manifest.tsv", 8)), len(table("control.tsv", 3))))
        return 0
    if not args or args[0] not in ("coexist", "system"):
        die("%s: the flavour (coexist or system) first" % cmd)
    flavour = args[0]
    if cmd in ("rows", "packages", "debug-package", "symbols-package", "control", "member") and lint_errors():
        die("the tables are malformed: run tools/deb/manifest.py lint")
    if cmd == "rows":
        for r in rows(flavour):
            print("\t".join(r))
    elif cmd == "packages":
        print(" ".join(packages(flavour)))
    elif cmd == "debug-package":
        print(member_package(flavour, "debug"))
    elif cmd == "symbols-package":
        print(member_package(flavour, "symbols"))
    elif cmd == "control":
        opts = dict(zip(args[2::2], args[3::2]))
        need = ("--version", "--abi", "--maint", "--installed-size")
        if len(args) < 2 or any(k not in opts for k in need):
            die("usage: manifest.py control FLAVOUR PACKAGE --version V --abi A --maint M --installed-size N [--provides P] [--binnmu S] [--source-version SV]")
        sys.stdout.write(control(flavour, args[1], opts["--version"], opts["--abi"], opts["--maint"], opts["--installed-size"],
                                 opts.get("--provides", ""), opts.get("--binnmu", ""), opts.get("--source-version")))
    elif cmd == "member":
        if len(args) != 3:
            die("usage: manifest.py member FLAVOUR PACKAGE conffiles|triggers")
        sys.stdout.write(member(flavour, args[1], args[2]))
    elif cmd == "check":
        if len(args) not in (2, 4) or (len(args) == 4 and args[2] != "--binnmu"):
            die("usage: manifest.py check FLAVOUR DEBDIR [--binnmu S]")
        fails = check(flavour, args[1], args[3] if len(args) == 4 else "")
        for f in fails:
            print("check: FAIL " + f)
        return 1 if fails else 0
    else:
        die("unknown command %s" % cmd)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
