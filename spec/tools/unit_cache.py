"""A result cache for the compiler runs of the header checks (GATE-XTASK-TESTS-PATH): a gcc or g++ run with
`-fsyntax-only` is a function of its command, its input text, the compiler, the files it reads and the names its
include directories hold. `install()` wraps `subprocess.run`; a run whose result is stored for the same inputs
returns that result (return code, standard output and error) without starting the compiler.

    import unit_cache; unit_cache.install(root)      # before any fork or thread; a forked child's records start
                                                      # empty: `flush()` them, or `take()` them for the parent's `give()`
    ...; unit_cache.finish()                          # at the end: merges every process's new results into the store

What a stored result is keyed on, all of it (`Run.key`):
* the command, with every input file replaced by its content and every absolute include directory by its position
  (the run's own scratch paths differ from run to run); the standard input text (`input=`);
* the compiler: the content of the driver (gcc, g++, found on the PATH in effect) and of the cc1 and cc1plus it runs;
* the environment variables gcc reads (search paths, locale, COLUMNS, GCC_*);
* for every include directory, explicit (-I, -iquote, -isystem, -idirafter) or the compiler's own (no `-nostdinc`),
  the sorted list of every file and directory name under it (a header added where a search would find it, or one
  removed, changes the key), and which of them are one directory (gcc drops a repeated one).
A stored result is used only when every file the stored run read (gcc's own `-MD` list, taken on the stored run)
still has the content it had then. A key keeps up to four results, one per content of those files (the ones used
last).

Object runs (HEADER-CHECK-PROBE-CACHE): `object_run(cmd, post)` compiles `cmd` (`-c -o OBJ`) and, when that
succeeds, runs `post + [OBJ]` (form.py: `nm -S`, the sizes of the probe's own objects); a stored run gives the compile's
result and the listing without starting either (the object is not written then: only the listing is the caller's).
Keyed on all of the above, `-c` and `-o <output>` in the command, and also the assembler the compiler runs (`as`: its
content and the content of every library `ldd` lists for it) and the listing program (the same, and its arguments).

Runs that are not cached (they run as they always did): another program; no `-fsyntax-only`, except an object run;
output files (-o, -c, -S, -E, -M*), options that move the search (-B, --sysroot, -iprefix, ...), an unknown option that names a path, an input
file that is not there, a main file that names a header other than as `<...>` (a "..." include searches the main
file's own directory, which is scratch); a standard output or error the caller lets through (not captured, not
discarded); a run whose output is over 256 KiB.

Paths in the output: the input files' and absolute include directories' names are stored as their position and put
back as this run's names, so a stored diagnostic reads as a fresh run's would.

Off: environment NIJI_HEADER_CHECK_CACHE=0 (also under NIJI_TRAIN=1: the train's gate runs every compiler, D-X.192).
The store: NIJI_HEADER_CHECK_CACHE_DIR, else <root>/target/header-check-cache/ (store.pkl; results not used for 30
days are dropped when it is written).

What it does not see, by design: a run during which a directory tree older than ten minutes is changed (a package
install under /usr/include while a check runs), an absolute-path `#include` probe of a file that did not exist, and a
header whose result depends on the length of its own path (`sizeof __FILE__`)."""
import fcntl
import hashlib
import locale
import os
import pickle
import re
import resource
import shutil
import subprocess
import sys
import tempfile
import threading
import time

VERSION = 2
VARIANTS = 4
MAX_OUTPUT = 256 * 1024
KEEP_DAYS = 30
# Seconds: a file or directory younger than this when it is read is read again at the next use (the kernel's file
# times are coarse: a change within one tick can keep the time); a tree whose directories are all older than OLD is
# listed once per process.
RACY = 2.0
OLD = 600.0
COMPILERS = re.compile(r"^(gcc|g\+\+|cc|c\+\+)(-\d+)?$")
ENV = re.compile(r"^(CPATH|C_INCLUDE_PATH|CPLUS_INCLUDE_PATH|OBJC_INCLUDE_PATH|OBJCPLUS_INCLUDE_PATH|COMPILER_PATH|"
                 r"LIBRARY_PATH|COLUMNS|TERM|TERM_URLS|LANG|LANGUAGE|LC_\w+|GCC_\w+|SOURCE_DATE_EPOCH)$")
# The search directory options; the forced includes (a file, by content); options whose next argument is a value.
DIR_OPTS = ("-isystem", "-iquote", "-idirafter", "-I")
FILE_OPTS = ("-include", "-imacros")
VALUE_OPTS = ("-x", "-D", "-U")
REFUSED_OPTS = ("-o", "-c", "-S", "-E", "-M", "-B", "--sysroot", "-isysroot", "-iprefix", "-iwithprefix", "-imultilib",
                "-target", "--target", "-specs", "-wrapper", "-fplugin", "-fdump", "-fprofile", "-save-temps",
                "-fdebug-prefix-map", "-ffile-prefix-map", "-fmacro-prefix-map", "-fworking-directory", "-v", "-###",
                "--help", "--version", "-dump", "-print", "-fcompare-debug", "-flto", "-fcallgraph-info", "-fstack-usage")
# A directive or operator that names a header: the main file may name one only as <...> (see the module text).
NAMES_HEADER = re.compile(rb"\b(?:include|include_next|import|embed|__has_include|__has_include_next|__has_embed)\b")
COMMENT = re.compile(rb"\s*(?:/\*.*?\*/\s*)*", re.S)

_cache = None


def now():
    return time.time()


class Store:
    """The results of earlier runs and this process's new ones. `entries`: key -> list of results, newest first, each
    (dep set id, digest of the deps' contents, rc, stdout, stderr, last use): one key holds a result per content of its
    dependencies (a header edited and put back, or a role moving between branches, reuses the earlier result);
    `depsets`: id -> tuple of deps ((dir position, name) or absolute path)."""

    def __init__(self, path):
        self.dir = path
        self.entries, self.depsets = {}, {}
        self.new, self.used = {}, set()
        self.stats = {"hit": 0, "stored": 0, "ran": 0}
        self.lock = threading.Lock()
        try:
            with open(os.path.join(path, "store.pkl"), "rb") as f:
                data = pickle.load(f)
            if data.get("v") == VERSION:
                self.entries, self.depsets = data["entries"], data["depsets"]
        except (OSError, EOFError, pickle.UnpicklingError, KeyError, AttributeError, TypeError, ValueError):
            pass
        self.files, self.trees, self.idents, self.implicit, self.printed = {}, {}, {}, {}, {}
        # One directory's names, by path: (its signature, (subdirectories, files)), kept once it was older than RACY
        # when listed; and a lock per tree, so that the threads wanting a tree wait for one walk of it.
        self.listings, self.tree_locks = {}, {}

    def count(self, what, since=None):
        """One more `what`; with `since` (a `time.monotonic()` start), its seconds too (as `s:what`)."""
        with self.lock:
            self.stats[what] = self.stats.get(what, 0) + 1
            if since is not None:
                self.stats["s:" + what] = self.stats.get("s:" + what, 0.0) + time.monotonic() - since

    # --- the inputs: files, trees, compilers --------------------------------------------------------------------
    def digest(self, path):
        """sha256 of a file's content, None when it is not a readable file. Remembered while its stat is unchanged
        and it was older than RACY when read."""
        try:
            st = os.stat(path)
        except OSError:
            return None
        sig = (st.st_ino, st.st_size, st.st_mtime_ns, st.st_ctime_ns)
        got = self.files.get(path)
        if got and got[0] == sig:
            return got[1]
        try:
            with open(path, "rb") as f:
                d = hashlib.sha256(f.read()).hexdigest()
        except OSError:
            return None
        if now() - max(st.st_mtime, st.st_ctime) > RACY:
            self.files[path] = (sig, d)
        return d

    def tree(self, top):
        """A digest of every name under `top` (following links), and whether `top` is a directory. Remembered while
        no directory in it changes (not checked again once the youngest is older than OLD)."""
        with self.lock:
            lk = self.tree_locks.setdefault(top, threading.Lock())
        with lk:
            got = self.trees.get(top)
            if got:
                sigs, d, old, racy = got
                if old or not racy and all(dir_sig(p) == s for p, s in sigs):
                    return d
            names, sigs = [], []
            youngest = 0.0
            if os.path.isdir(top):
                todo = [(top, ".")]
                while todo:
                    path, rel = todo.pop()
                    st, (dirs, files) = self.listing(path)
                    sigs.append((path, st))
                    youngest = max(youngest, st[2] / 1e9 if st else now())
                    names += [f"d {rel}/{n}" for n in dirs] + [f"f {rel}/{n}" for n in files]
                    todo += [(os.path.join(path, n), os.path.normpath(os.path.join(rel, n))) for n in reversed(dirs)]
                d = hashlib.sha256("\n".join(names).encode("utf-8", "surrogateescape")).hexdigest()
            else:
                d = "absent" if not os.path.lexists(top) else "not a directory"
                st = dir_sig(top)
                sigs.append((top, st))
                youngest = st[2] / 1e9 if st else now()
            # Kept even when young, but then (racy: a directory's listing was not kept) walked again on the next call,
            # where only the young directories are listed again (`listing`).
            racy = any(st is None or self.listings.get(p, (None,))[0] != st for p, st in sigs)
            self.trees[top] = (sigs, d, not racy and now() - youngest > OLD, racy)
            return d

    def listing(self, path):
        """(signature, (sorted subdirectory names, sorted other names)) of one directory, links followed as os.walk
        follows them. A listing taken more than RACY after the directory's last change is reused while its signature
        is unchanged; a younger one could have missed a change made in the same clock tick, so it is taken again."""
        st = dir_sig(path)
        got = self.listings.get(path)
        if st is not None and got and got[0] == st:
            return got
        t = now()
        dirs, files = [], []
        try:
            with os.scandir(path) as it:
                for e in it:
                    try:
                        is_dir = e.is_dir()
                    except OSError:
                        is_dir = False
                    (dirs if is_dir else files).append(e.name)
        except OSError:
            pass
        got = (st, (sorted(dirs), sorted(files)))
        if st is not None and t - st[2] / 1e9 > RACY:
            self.listings[path] = got
        return got

    def contents(self, trees):
        """A digest of every name and every file's content under each directory of `trees` (in order, links
        followed, a directory reached again by links walked once and named by where it was first walked), None when a
        file cannot be read."""
        h = hashlib.sha256()
        for i, top in enumerate(trees):
            h.update(f"tree {i}\n".encode())
            seen, todo = {}, [(top, ".")]
            while todo:
                path, rel = todo.pop()
                real = os.path.realpath(path)
                h.update(f"d {rel}\n".encode("utf-8", "surrogateescape"))
                if real in seen:
                    h.update(f"seen {seen[real]}\n".encode("utf-8", "surrogateescape"))
                    continue
                seen[real] = rel
                st, (dirs, files) = self.listing(path)
                if st is None:
                    return None
                for n in files:
                    d = self.digest(os.path.join(path, n))
                    if d is None:
                        return None
                    h.update(f"f {rel}/{n} {d}\n".encode("utf-8", "surrogateescape"))
                todo += [(os.path.join(path, n), f"{rel}/{n}") for n in reversed(dirs)]
        return h.hexdigest()

    def ident(self, exe):
        """The compiler's identity: the content of the driver and of the cc1 and cc1plus it runs."""
        got = self.idents.get(exe)
        if got is None:
            parts = [self.digest(exe) or "none"]
            for prog in ("cc1", "cc1plus"):
                r = REAL_RUN([exe, f"-print-prog-name={prog}"], capture_output=True, text=True)
                p = r.stdout.strip()
                parts.append(f"{prog}={self.digest(p) if os.path.isabs(p) else p}")
            got = self.idents[exe] = ":".join(parts)
        return got

    def tool(self, path):
        """A program's identity (the assembler, the object listing program): its content and the content of every
        library `ldd` lists for it (binutils' libbfd, libsframe, ... decide what nm and as do)."""
        got = self.idents.get(("tool", path))
        if got is None:
            parts = [self.digest(path) or "none"]
            r = REAL_RUN(["ldd", path], capture_output=True, text=True, stdin=subprocess.DEVNULL)
            for line in r.stdout.splitlines():
                m = re.search(r"=>\s*(/\S+)", line) or re.match(r"\s*(/\S+)", line)
                if m:
                    parts.append(f"{m.group(1)}={self.digest(m.group(1)) or 'none'}")
            got = self.idents[("tool", path)] = ":".join(parts)
        return got

    def assembler(self, exe, env):
        """The identity of the assembler the compiler `exe` runs for `-c` (its own, else the first on the PATH)."""
        k = ("as", exe, env.get("PATH"))
        got = self.idents.get(k)
        if got is None:
            p = REAL_RUN([exe, "-print-prog-name=as"], capture_output=True, text=True, stdin=subprocess.DEVNULL).stdout.strip()
            if not os.path.isabs(p):
                p = shutil.which(p or "as", path=env.get("PATH", os.defpath))
            got = self.idents[k] = self.tool(p) if p else "none"
        return got

    def implicit_dirs(self, exe, lang, flags):
        """The compiler's own include directories for this language and target flags, in search order."""
        k = (exe, lang, flags)
        got = self.implicit.get(k)
        if got is None:
            r = REAL_RUN([exe, *flags, "-x", lang, "-E", "-v", os.devnull], capture_output=True, text=True, stdin=subprocess.DEVNULL)
            got, on = [], False
            for line in r.stderr.splitlines():
                if line.startswith("#include <...> search starts here:") or line.startswith('#include "..." search starts here:'):
                    on = True
                elif line.startswith("End of search list."):
                    on = False
                elif on and line.startswith(" "):
                    got.append(os.path.normpath(line.strip()))
            self.implicit[k] = got
        return got

    # --- the store ----------------------------------------------------------------------------------------------
    def lookup(self, key, run):
        """The stored result for `key` whose dependencies still have the content they had, or None."""
        seen = {}
        for e in self.new.get(key, []) + self.entries.get(key, []):
            if e[0] not in seen:
                deps = self.depsets.get(e[0])
                seen[e[0]] = None if deps is None else run.deps_digest(self, deps)
            if seen[e[0]] is not None and seen[e[0]] == e[1]:
                with self.lock:
                    self.used.add((key, e[0], e[1]))
                return e
        return None

    def add(self, key, deps, digest, rc, out, err):
        dep_id = hashlib.sha256(repr(deps).encode("utf-8", "surrogateescape")).hexdigest()[:24]
        with self.lock:
            self.depsets.setdefault(dep_id, deps)
            self.new.setdefault(key, []).insert(0, (dep_id, digest, rc, out, err, int(now())))

    def forked(self):
        """In a new forked child: its records (new results, uses, counts) start empty, so that the parent's, which the
        parent hands on itself, are not handed on twice; the parent's new results stay found as stored ones. No lock
        taken (another thread of the parent may have held it at the fork): a new one."""
        self.lock = threading.Lock()
        for k, v in self.new.items():
            self.entries[k] = v + self.entries.get(k, [])
        self.new, self.used, self.stats = {}, set(), {}

    def take(self):
        """This process's records since its fork or the last `take`, for `give` in the process that forked it; cleared
        here (the new results stay found as stored ones)."""
        with self.lock:
            got = (self.new, self.used, self.stats, {e[0]: self.depsets[e[0]] for v in self.new.values() for e in v})
            for k, v in self.new.items():
                self.entries[k] = v + self.entries.get(k, [])
            self.new, self.used, self.stats = {}, set(), {}
        return got

    def give(self, got):
        """A forked child's `take`, added to this process's records."""
        new, used, stats, depsets = got
        with self.lock:
            self.depsets.update(depsets)
            for k, v in new.items():
                self.new[k] = v + self.new.get(k, [])
            self.used |= used
            for k, v in stats.items():
                self.stats[k] = self.stats.get(k, 0) + v

    def shard(self):
        """This process's new results and uses, in a file of its own (a forked child's, read by `finish`)."""
        if not self.new and not self.used:
            return
        # The CPU this process spent itself (its programs' not counted): what the cache's own work costs.
        ru = resource.getrusage(resource.RUSAGE_SELF)
        self.stats["python processes"] = self.stats.get("python processes", 0) + 1
        self.stats["s:python processes"] = self.stats.get("s:python processes", 0.0) + ru.ru_utime + ru.ru_stime
        os.makedirs(self.dir, exist_ok=True)
        deps = {e[0] for v in self.new.values() for e in v}
        data = {"v": VERSION, "new": self.new, "used": self.used, "stats": self.stats,
                "depsets": {d: self.depsets[d] for d in deps}}
        fd, tmp = tempfile.mkstemp(prefix=".shard-", dir=self.dir)
        with os.fdopen(fd, "wb") as f:
            pickle.dump(data, f, protocol=pickle.HIGHEST_PROTOCOL)
        os.rename(tmp, os.path.join(self.dir, f"shard-{os.getpid()}-{os.urandom(4).hex()}.pkl"))
        self.new, self.used = {}, set()

    def merge(self):
        """Under the store's lock: the store as written now, plus every shard (this process's last), less what was not
        used for KEEP_DAYS, written to a new file put in place by rename. Returns the summed statistics."""
        self.shard()
        stats = dict(self.stats)
        if not os.path.isdir(self.dir):
            return stats
        with open(os.path.join(self.dir, "lock"), "a") as lk:
            fcntl.flock(lk, fcntl.LOCK_EX)
            entries, depsets = {}, {}
            try:
                with open(os.path.join(self.dir, "store.pkl"), "rb") as f:
                    data = pickle.load(f)
                if data.get("v") == VERSION:
                    entries, depsets = data["entries"], data["depsets"]
            except (OSError, EOFError, pickle.UnpicklingError, KeyError, AttributeError, TypeError, ValueError):
                pass
            t = int(now())
            merged = []
            for name in sorted(os.listdir(self.dir)):
                if not (name.startswith("shard-") and name.endswith(".pkl")):
                    continue
                p = os.path.join(self.dir, name)
                try:
                    with open(p, "rb") as f:
                        s = pickle.load(f)
                except (OSError, EOFError, pickle.UnpicklingError):
                    s = None
                merged.append(p)
                if not s or s.get("v") != VERSION:
                    continue
                depsets.update(s["depsets"])
                for k, new in s["new"].items():
                    ids = {e[:2] for e in new}
                    entries[k] = new + [e for e in entries.get(k, []) if e[:2] not in ids]
                for k, dep_id, digest in s["used"]:
                    entries[k] = [e[:5] + (t,) if e[:2] == (dep_id, digest) else e for e in entries.get(k, [])]
                if name.split("-")[1] != str(os.getpid()):
                    for k, v in s["stats"].items():
                        stats[k] = stats.get(k, 0) + v
            # Per key the VARIANTS results used last, of those used in the last KEEP_DAYS.
            entries = {k: sorted((e for e in v if t - e[5] < KEEP_DAYS * 86400), key=lambda e: -e[5])[:VARIANTS]
                       for k, v in entries.items()}
            entries = {k: v for k, v in entries.items() if v}
            live = {e[0] for v in entries.values() for e in v}
            depsets = {k: v for k, v in depsets.items() if k in live}
            fd, tmp = tempfile.mkstemp(prefix=".store-", dir=self.dir)
            with os.fdopen(fd, "wb") as f:
                pickle.dump({"v": VERSION, "entries": entries, "depsets": depsets}, f, protocol=pickle.HIGHEST_PROTOCOL)
            os.rename(tmp, os.path.join(self.dir, "store.pkl"))
            for p in merged:
                try:
                    os.unlink(p)
                except OSError:
                    pass
        return stats


def normable(p):
    """Whether a path is stored by position (absolute, not the root); any other path is part of the key as written."""
    return os.path.isabs(p) and os.path.normpath(p) != "/"


def dir_sig(p):
    try:
        st = os.stat(p)
    except OSError:
        return None
    return (st.st_ino, st.st_dev, st.st_mtime_ns)


class NotCached(Exception):
    pass


def names_only_angle(text):
    """Whether every directive or operator in `text` that names a header names it as <...>."""
    t = text.replace(b"\\\n", b"")
    if b"??=" in t or b"%:" in t:
        return False
    for m in NAMES_HEADER.finditer(t):
        i = COMMENT.match(t, m.end()).end()
        if t[i:i + 1] == b"(":
            i = COMMENT.match(t, i + 1).end()
        if t[i:i + 1] != b"<":
            return False
    return True


def lang_of(path, xlang):
    if xlang and xlang != "none":
        return xlang
    ext = os.path.splitext(path)[1]
    if ext == ".c":
        return "c"
    if ext in (".cc", ".cp", ".cxx", ".cpp", ".CPP", ".c++", ".C"):
        return "c++"
    if ext in (".h",):
        return "c-header"
    raise NotCached("input language")


class Run:
    """One compiler run as the caller asked for it, parsed: why it is not cached (`NotCached`), or its key."""

    def __init__(self, store, args, kw, obj=None):
        """`obj`: an object run (`object_run`): `-c -o <output>` is the run's form, and `obj` (strings: the listing
        program's identity and arguments) is part of the key."""
        if not isinstance(args, (list, tuple)) or not args or not all(isinstance(a, str) for a in args):
            raise NotCached("command form")
        if kw.get("shell") or kw.get("executable") or kw.get("pass_fds") or kw.get("preexec_fn"):
            raise NotCached("process options")
        prog = os.path.basename(args[0])
        if not COMPILERS.match(prog):
            raise NotCached("not a compiler" + (f": {prog}" if os.environ.get("NIJI_HEADER_CHECK_CACHE_STATS") == "1" else ""))
        env = kw.get("env")
        env = os.environ if env is None else env
        if env.get("DEPENDENCIES_OUTPUT") or env.get("SUNPRO_DEPENDENCIES"):
            raise NotCached("dependency environment")
        cwd = os.fspath(kw.get("cwd") or os.getcwd())
        exe = args[0] if os.path.isabs(args[0]) else shutil.which(args[0], path=env.get("PATH", os.defpath))
        if not exe:
            raise NotCached("compiler not found")
        self.store, self.args, self.cwd = store, list(args), cwd
        canon, dirs, inputs, files = [], [], [], []
        xlang, langs, target, syntax, nostdinc, nostdincxx = None, [], [], False, False, False
        compile_only, output = False, None
        i = 1  # args[0] is the compiler
        while i < len(args):
            a = args[i]
            i += 1
            if a == "-fsyntax-only":
                syntax = True
                canon.append(a)
            elif a == "-nostdinc":
                nostdinc = True
                canon.append(a)
            elif a == "-nostdinc++":
                nostdincxx = True
                canon.append(a)
            elif a == "-":
                if xlang is None:
                    raise NotCached("stdin without -x")
                inputs.append(("-", xlang))
                canon.append("<stdin>")
            elif a.startswith("@"):
                raise NotCached("response file")
            elif not a.startswith("-"):
                p = os.path.join(cwd, a)
                lang = lang_of(a, xlang)
                if not os.path.isfile(p):
                    raise NotCached("input not a file")
                inputs.append((a, lang))
                canon.append(f"<input {len(files)} {lang} {os.path.splitext(a)[1]}>" if normable(a) else a)
                files.append((a, p, True))
            elif any(a.startswith(o) for o in DIR_OPTS):
                o = next(o for o in DIR_OPTS if a.startswith(o))
                d = a[len(o):]
                if not d:
                    if i >= len(args):
                        raise NotCached("option without value")
                    d, i = args[i], i + 1
                if d.startswith("="):
                    raise NotCached("sysroot-relative directory")
                canon.append(f"{o} <dir {len(dirs)}>" if normable(d) else f"{o} {d}")
                dirs.append((o, d))
            elif any(a.startswith(o) for o in FILE_OPTS):
                o = next(o for o in FILE_OPTS if a.startswith(o))
                f = a[len(o):]
                if not f:
                    if i >= len(args):
                        raise NotCached("option without value")
                    f, i = args[i], i + 1
                if not os.path.isabs(f):
                    raise NotCached("relative forced include")
                canon.append(f"{o} <file {len(files)}>")
                files.append((f, f, False))
            elif a in VALUE_OPTS:
                if i >= len(args):
                    raise NotCached("option without value")
                v, i = args[i], i + 1
                if a == "-x":
                    xlang = v
                canon += [a, v]
            elif obj is not None and a == "-c":
                compile_only = True
                canon.append(a)
            elif obj is not None and a == "-o":
                if output is not None or i >= len(args):
                    raise NotCached("output form")
                output, i = args[i], i + 1
                canon.append("-o <output>")
            elif any(a == o or a.startswith(o) for o in REFUSED_OPTS):
                raise NotCached(f"option {a.split('=')[0]}")
            elif "/" in a and not a.startswith(("-D", "-U")):
                raise NotCached("option names a path")
            else:
                if a.startswith("-x"):
                    xlang = a[2:]
                if a.startswith("-m"):
                    target.append(a)
                canon.append(a)
        if obj is not None:
            if syntax or not compile_only or output is None:
                raise NotCached("object run form")
        elif not syntax:
            raise NotCached("not -fsyntax-only")
        if not inputs:
            raise NotCached("no input")
        langs = sorted({lang for _, lang in inputs})
        stdin_text = b""
        if any(n == "-" for n, _ in inputs):
            if "input" in kw and kw["input"] is not None:
                stdin_text = kw["input"] if isinstance(kw["input"], bytes) else kw["input"].encode(*text_codec(kw))
            elif kw.get("stdin") != subprocess.DEVNULL:
                raise NotCached("standard input")
        self.inputs, self.files, self.stdin_text = inputs, files, stdin_text
        contents = []
        for _, p, _ in files:
            try:
                with open(p, "rb") as f:
                    contents.append(f.read())
            except OSError:
                raise NotCached("input unreadable") from None
        for (_, _, main), data in zip(files, contents):
            if main and not names_only_angle(data):
                raise NotCached("main file names a header other than as <...>")
        if any(n == "-" for n, _ in inputs) and not names_only_angle(stdin_text):
            raise NotCached("main file names a header other than as <...>")
        # The search: the explicit directories, then the compiler's own unless -nostdinc.
        order = [(o, os.path.normpath(os.path.join(cwd, d))) for o, d in dirs]
        implicit = []
        if not nostdinc:
            for lang in langs:
                if lang not in ("c", "c++", "c-header", "c++-header"):
                    raise NotCached("input language")
                implicit += [("implicit", d) for d in store.implicit_dirs(exe, lang, tuple(target + (["-nostdinc++"] if nostdincxx else [])))]
        listing = [(o, store.tree(d)) for o, d in order + implicit]
        same = []
        sigs = [dir_sig(d) for _, d in order + implicit]
        for j, s in enumerate(sigs):
            same.append(next((k for k in range(j) if s is not None and sigs[k] is not None and sigs[k][:2] == s[:2]), j))
        self.exe, self.output = exe, output
        self.dirs = [d for _, d in dirs]  # as given: the spelling gcc's output and dep list use
        envs = sorted((k, v) for k, v in env.items() if ENV.match(k))
        h = hashlib.sha256()
        parts = [repr(VERSION), store.ident(exe), repr(canon), repr(listing), repr(same), repr(envs)]
        if obj is not None:
            parts += ["object run", store.assembler(exe, env), *obj]
        for part in parts:
            h.update(part.encode("utf-8", "surrogateescape") + b"\0")
        for c in contents:
            h.update(hashlib.sha256(c).digest())
        h.update(hashlib.sha256(stdin_text).digest())
        self.key = h.hexdigest()

    # Paths in outputs and deps: the run's input files and absolute directories, by position.
    def names(self):
        out = [(f"\0i{j}\0", given) for j, (given, _, _) in enumerate(self.files) if normable(given)]
        out += [(f"\0d{j}\0", d) for j, d in enumerate(self.dirs) if normable(d)]
        if self.output and normable(self.output):
            out.append(("\0o\0", self.output))
        return sorted(out, key=lambda x: -len(x[1]))

    def normalize(self, data):
        for tok, p in self.names():
            data = re.sub(rb"(?<![\w./-])" + re.escape(os.fsencode(p)) + rb"(?=[/:\"'\s,)]|$)", tok.encode(), data)
        return data

    def restore(self, data):
        for tok, p in self.names():
            data = data.replace(tok.encode(), os.fsencode(p))
        return data

    def norm_dep(self, p):
        for j, d in sorted(enumerate(self.dirs), key=lambda x: -len(x[1])):
            if normable(d) and p.startswith(d.rstrip("/") + "/"):
                return (j, p[len(d.rstrip("/")) + 1:])
        return os.path.normpath(os.path.join(self.cwd, p))

    def dep_path(self, dep):
        if isinstance(dep, tuple):
            j, rel = dep
            if j >= len(self.dirs):
                return None
            return os.path.join(self.cwd, self.dirs[j].rstrip("/") + "/" + rel)
        return dep

    def deps_digest(self, store, deps):
        h = hashlib.sha256()
        for dep in deps:
            p = self.dep_path(dep)
            d = store.digest(p) if p else None
            if d is None:
                return None
            h.update(d.encode())
        return h.hexdigest()


def text_codec(kw):
    enc = kw.get("encoding") or ("utf-8" if sys.flags.utf8_mode else locale.getencoding())
    return enc, kw.get("errors") or "strict"


def as_text(kw, data):
    """Captured output as `subprocess.run` with these arguments gives it (text mode decodes, newlines translated)."""
    if kw.get("text") or kw.get("universal_newlines") or kw.get("encoding") or kw.get("errors"):
        enc, errors = text_codec(kw)
        return data.decode(enc, errors).replace("\r\n", "\n").replace("\r", "\n")
    return data


def deliver(run, kw, rc, out, err):
    """The CompletedProcess (or CalledProcessError) the caller's `subprocess.run` would have given."""

    def shape(data, stream):
        if not (kw.get("capture_output") or kw.get(stream) == subprocess.PIPE):
            return None
        return as_text(kw, data)
    cp = subprocess.CompletedProcess(run.args, rc, shape(out, "stdout"), shape(err, "stderr"))
    if kw.get("check") and rc:
        raise subprocess.CalledProcessError(rc, run.args, cp.stdout, cp.stderr)
    return cp


def streams_ok(kw):
    """The caller captures or discards each output on its own (a stream it lets through cannot be replayed, nor the
    interleaving of two it merges)."""
    if kw.get("capture_output"):
        return True
    ok = (subprocess.PIPE, subprocess.DEVNULL)
    return kw.get("stdout") in ok and kw.get("stderr") in ok


def cached_run(args, **kw):
    """`subprocess.run` with the store in front of it (module text)."""
    store = _cache
    if store is None or not streams_ok(kw) or kw.get("stdin") not in (None, subprocess.DEVNULL) and "input" not in kw:
        return NEXT_RUN(args, **kw)
    if isinstance(args, (list, tuple)) and len(args) == 2 and args[1].startswith("-print-file-name=") and COMPILERS.match(os.path.basename(args[0])):
        k = (tuple(args), (kw.get("env") or os.environ).get("PATH"), kw.get("text"))
        with store.lock:
            got = store.printed.get(k)
        if got is None:
            got = NEXT_RUN(args, **kw)
            if got.returncode == 0:
                with store.lock:
                    store.printed[k] = got
        return got
    t0 = time.monotonic()
    try:
        run = Run(store, args, kw)
    except NotCached as e:
        got = NEXT_RUN(args, **kw)
        store.count(f"not cached: {e}", t0)
        return got
    e = store.lookup(run.key, run)
    if e is not None:
        got = deliver(run, kw, e[2], run.restore(e[3]), run.restore(e[4]))
        store.count("hit", t0)
        return got
    fd, mf = tempfile.mkstemp(prefix="niji-unit-deps-", suffix=".d")
    os.close(fd)
    try:
        kw2 = {k: v for k, v in kw.items() if k not in ("capture_output", "stdout", "stderr", "text", "universal_newlines",
                                                       "encoding", "errors", "check")}
        if "input" in kw2 and kw2["input"] is not None:
            kw2["input"] = run.stdin_text
        r = NEXT_RUN([*args, "-MD", "-MF", mf], stdout=subprocess.PIPE, stderr=subprocess.PIPE, **kw2)
        out, err = r.stdout, r.stderr
        deps = read_deps(mf)
        if deps is None and r.returncode == 0 and any(n == "-" for n, _ in run.inputs) and os.path.getsize(mf) == 0:
            # A unit on standard input that read no file: gcc writes no list for it (it writes none either when a
            # fatal error stops it, so only a run that succeeded means "nothing read").
            deps = []
        if deps is not None and len(out) + len(err) <= MAX_OUTPUT:
            inputs = {g for g, _, _ in run.files} | {os.path.join(run.cwd, g) for g, _, _ in run.files}
            nd = tuple(run.norm_dep(p) for p in deps if p not in inputs and p != "-")
            digest = run.deps_digest(store, nd)
            if digest is not None:
                store.add(run.key, nd, digest, r.returncode, run.normalize(out), run.normalize(err))
                store.count("stored")
        got = deliver(run, kw, r.returncode, out, err)
        store.count("ran", t0)
        return got
    finally:
        try:
            os.unlink(mf)
        except OSError:
            pass


def object_run(args, post):
    """Compile `args` (a gcc or g++ command with `-c -o OBJ`) and, when it succeeds, run `post + [OBJ]` (a program
    listing the object, `nm -S`). Returns (the compile's CompletedProcess, output captured as text; the listing's
    standard output as text, None when the compile failed), as those two `subprocess.run` calls would give them. With
    the store on, a run whose inputs (module text) are unchanged gives both without starting either program, and OBJ is
    then not written."""
    kw = {"capture_output": True, "text": True}
    store = _cache

    def fresh(runner):
        r = runner(args, **kw)
        listing = None
        if r.returncode == 0:
            obj = next((args[j + 1] for j in range(len(args) - 1) if args[j] == "-o"), None)
            listing = runner([*post, obj], **kw).stdout if obj else ""
        return r, listing
    if store is None:
        return fresh(subprocess.run)
    t0 = time.monotonic()
    try:
        prog = post[0] if os.path.isabs(post[0]) else shutil.which(post[0])
        if not prog:
            raise NotCached("listing program not found")
        run = Run(store, args, kw, obj=(store.tool(prog), repr(list(post[1:]))))
    except NotCached as e:
        got = fresh(NEXT_RUN)
        store.count(f"not cached: object run, {e}", t0)
        return got
    e = store.lookup(run.key, run)
    if e is not None:
        out, listing = e[3]
        got = deliver(run, kw, e[2], run.restore(out), run.restore(e[4]))
        store.count("hit", t0)
        return got, None if listing is None else as_text(kw, run.restore(listing))
    fd, mf = tempfile.mkstemp(prefix="niji-unit-deps-", suffix=".d")
    os.close(fd)
    try:
        r = NEXT_RUN([*args, "-MD", "-MF", mf], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        out, err, listing, ok = r.stdout, r.stderr, None, True
        if r.returncode == 0:
            ls = NEXT_RUN([*post, run.output], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            # A listing that failed or complained is given as the program gave it, never stored.
            listing, ok = ls.stdout, ls.returncode == 0 and not ls.stderr
        deps = read_deps(mf)
        if ok and deps is not None and len(out) + len(err) + len(listing or b"") <= MAX_OUTPUT:
            inputs = {g for g, _, _ in run.files} | {os.path.join(run.cwd, g) for g, _, _ in run.files}
            nd = tuple(run.norm_dep(p) for p in deps if p not in inputs and p != "-")
            digest = run.deps_digest(store, nd)
            if digest is not None:
                stored_listing = None if listing is None else run.normalize(listing)
                store.add(run.key, nd, digest, r.returncode, (run.normalize(out), stored_listing), run.normalize(err))
                store.count("stored")
        got = deliver(run, kw, r.returncode, out, err)
        store.count("ran", t0)
        return got, None if listing is None else as_text(kw, listing)
    finally:
        try:
            os.unlink(mf)
        except OSError:
            pass


def memo(key, trees, compute, compilers=(), files=()):
    """`compute()`'s value, stored when it is a function of these alone: `key` (strings and numbers: what is computed,
    with which options), every name and every file's content under the directories `trees` (links followed), the
    identity of the `compilers` (as for a compiler run, and the environment variables gcc reads) and the content of
    `files` (the computing code). A stored value is used while all of them are what they were when it was computed;
    otherwise, with the store off, or when a file in them cannot be read, `compute()` runs. A value is stored only
    when the trees were the same before and after `compute()`. Returns (value, whether it came from the store)."""
    store = _cache
    if store is None:
        return compute(), False
    t0 = time.monotonic()
    ids = []
    for c in compilers:
        exe = shutil.which(c)
        ids.append(store.ident(exe) if exe else f"{c}: none")
    env = sorted((k, v) for k, v in os.environ.items() if ENV.match(k))
    k = "memo:" + hashlib.sha256(repr((key, ids, env, [store.digest(f) for f in files])).encode(
        "utf-8", "surrogateescape")).hexdigest()
    before = store.contents(trees)
    if before is not None:
        for e in store.new.get(k, []) + store.entries.get(k, []):
            if e[1] == before:
                with store.lock:
                    store.used.add((k, e[0], e[1]))
                store.count("memo reused", t0)
                return e[3], True
    value = compute()
    if before is not None and store.contents(trees) == before:
        store.add(k, (), before, 0, value, b"")
    store.count("memo computed", t0)
    return value, False


def read_deps(path):
    """The prerequisites of a gcc `-MD` file, None when there is none."""
    try:
        with open(path, "rb") as f:
            data = f.read()
    except OSError:
        return None
    if not data:
        return None
    text = data.decode("utf-8", "surrogateescape").replace("\\\n", " ")
    _, sep, rest = text.partition(": ")
    if not sep:
        return None
    out, cur, i = [], "", 0
    while i < len(rest):
        c = rest[i]
        if c == "\\" and i + 1 < len(rest) and rest[i + 1] in " #":
            cur += rest[i + 1]
            i += 2
            continue
        if c == "$" and rest[i + 1:i + 2] == "$":
            cur += "$"
            i += 2
            continue
        if c in " \t\n":
            if cur:
                out.append(cur)
            cur = ""
            if c == "\n":
                break
        else:
            cur += c
        i += 1
    if cur:
        out.append(cur)
    return out


REAL_RUN = subprocess.run
NEXT_RUN = subprocess.run


def enabled():
    return os.environ.get("NIJI_HEADER_CHECK_CACHE", "1") != "0" and os.environ.get("NIJI_TRAIN", "") in ("", "0")


def install(root):
    """Wrap `subprocess.run` (whatever wraps it now, the compiler limit of header_check.py, runs on a miss). Returns
    whether the cache is on."""
    global _cache, NEXT_RUN
    if not enabled() or _cache is not None:
        return _cache is not None
    path = os.environ.get("NIJI_HEADER_CHECK_CACHE_DIR") or os.path.join(root, "target", "header-check-cache")
    _cache = Store(path)
    NEXT_RUN = subprocess.run
    subprocess.run = cached_run
    for cc in ("gcc", "g++"):
        exe = shutil.which(cc)
        if exe:
            _cache.ident(exe)
    os.register_at_fork(after_in_child=lambda: _cache.forked())
    return True


def flush():
    """A forked child's new results to a shard (call it before `os._exit`)."""
    if _cache is not None:
        _cache.shard()


def take():
    """A forked child's records since its fork or the last `take` (None when the cache is off), for `give` in its
    parent: a worker that returns them with its result instead of writing a shard."""
    return None if _cache is None else _cache.take()


def give(records):
    """Add a forked child's `take` to this process's records."""
    if _cache is not None and records is not None:
        _cache.give(records)


def finish():
    """Merge every process's new results into the store. Returns a one-line summary, or None when the cache is off."""
    if _cache is None:
        return None
    s = _cache.merge()
    skipped = sum(v for k, v in s.items() if k.startswith("not cached"))
    line = f"compile cache: {s.get('hit', 0)} reused, {s.get('ran', 0)} ran ({s.get('stored', 0)} stored), {skipped} not cacheable"
    if s.get("memo reused") or s.get("memo computed"):
        line += f", {s.get('memo reused', 0)} memo reused, {s.get('memo computed', 0)} computed"
    if os.environ.get("NIJI_HEADER_CHECK_CACHE_STATS") == "1":
        # Counts, and for the timed ones the seconds their calls took (summed over every thread and process).
        rows = sorted(((v, k) for k, v in s.items() if not k.startswith("s:")), key=lambda x: -x[0])
        line += "".join(f"\n  {v:7d} {k}" + (f" ({s['s:' + k]:.1f} s)" if "s:" + k in s else "") for v, k in rows)
    return line


def self_test(inc, base):
    """The cache's answers against the compiler's, on units of a copy of the headers `inc` (it changes files in it and
    puts them back), work files and store under `base`. Each step runs a unit through the cache and once without
    it, each run in a work directory of its own: the results (return code, output with the work directory as <w>)
    must be the same, and the cache must have reused, run or passed by as the step says. Returns the failures."""
    os.environ["NIJI_HEADER_CHECK_CACHE_DIR"] = os.path.join(base, "cache")
    for k in ("NIJI_HEADER_CHECK_CACHE", "NIJI_TRAIN"):
        os.environ.pop(k, None)
    if not install(base):
        return ["the cache did not install"]
    gccinc = REAL_RUN(["gcc", "-print-file-name=include"], capture_output=True, text=True).stdout.strip()
    fails, n = [], [0]

    def unit(text, real, stdin=False, obj=False):
        n[0] += 1
        w = os.path.join(base, f"w{n[0]}")
        os.makedirs(w)
        kw = {"capture_output": True, "text": True}
        if obj:
            # An object run as form.py makes one: the compile, then `nm -S` of the object when it compiled.
            with open(os.path.join(w, "u.c"), "w") as f:
                f.write(text)
            o = os.path.join(w, "u.o")
            cmd = ["gcc", "-std=gnu11", "-nostdinc", "-isystem", inc, "-isystem", gccinc, "-c", "-o", o, os.path.join(w, "u.c")]
            before = dict(_cache.stats)
            if real:
                r = REAL_RUN(cmd, **kw)
                listing = REAL_RUN(["nm", "-S", o], **kw).stdout if r.returncode == 0 else None
            else:
                r, listing = object_run(cmd, ["nm", "-S"])
            how = next((k for k in ("hit", "ran") if _cache.stats.get(k, 0) > before.get(k, 0)), "passed by")
            return how, r.returncode, r.stdout.replace(w, "<w>"), r.stderr.replace(w, "<w>"), listing
        if stdin:
            cmd = ["gcc", "-std=gnu11", "-nostdinc", "-isystem", inc, "-isystem", gccinc, "-fsyntax-only", "-x", "c", "-"]
            kw["input"] = text
        else:
            with open(os.path.join(w, "u.c"), "w") as f:
                f.write(text)
            cmd = ["gcc", "-std=gnu11", "-nostdinc", "-isystem", inc, "-isystem", gccinc, "-fsyntax-only", os.path.join(w, "u.c")]
        before = dict(_cache.stats)
        r = (REAL_RUN if real else subprocess.run)(cmd, **kw)
        how = next((k for k in ("hit", "ran") if _cache.stats.get(k, 0) > before.get(k, 0)), "passed by")
        return how, r.returncode, r.stdout.replace(w, "<w>"), r.stderr.replace(w, "<w>")

    def step(what, want, text="#include <stdio.h>\nint niji_u;\n", rc=None, stdin=False, obj=False):
        global _cache
        got, ref = unit(text, False, stdin, obj), unit(text, True, stdin, obj)
        if got[0] != want or got[1:] != ref[1:] or rc is not None and ref[1] != rc:
            fails.append(f"{what}: cache {got}, compiler {ref[1:]}, want {want} rc {rc}")
        # The next step reads the store as written to disk (as the next run of a check would), with this process's
        # memo of files, trees and compilers kept (as a long-running check keeps it).
        old = _cache
        old.merge()
        _cache = Store(old.dir)
        for k in ("files", "trees", "listings", "tree_locks", "idents", "implicit", "printed"):
            setattr(_cache, k, getattr(old, k))

    features = os.path.join(inc, "features.h")
    with open(features) as f:
        text = f.read()
    step("first run", "ran", rc=0)
    step("unchanged", "hit", rc=0)
    with open(features, "w") as f:
        f.write(text + "\n#error niji planted\n")
    step("features.h changed", "ran", rc=1)
    step("failing result replayed", "hit", rc=1)
    with open(features, "w") as f:
        f.write(text)
    step("features.h put back", "hit", rc=0)
    shadow = os.path.join(inc, "stdarg.h")
    with open(shadow, "w") as f:
        f.write("#error niji shadow\n")
    step("stdarg.h added ahead of the compiler's", "ran", rc=1)
    os.unlink(shadow)
    step("stdarg.h removed", "hit", rc=0)
    # Another compiler: a gcc of other content first on PATH (it runs the real one).
    bin_dir = os.path.join(base, "bin")
    os.makedirs(bin_dir)
    with open(os.path.join(bin_dir, "gcc"), "w") as f:
        f.write(f"#!/bin/sh\n# niji: another compiler\nexec {shutil.which('gcc')} \"$@\"\n")
    os.chmod(os.path.join(bin_dir, "gcc"), 0o755)
    path = os.environ["PATH"]
    os.environ["PATH"] = bin_dir + ":" + path
    step("another compiler", "ran", rc=0)
    os.environ["PATH"] = path
    # A "..." include searches the main file's own directory first (scratch): never cached.
    step("main file naming a header as \"...\"", "passed by", text='#include "stdio.h"\nint niji_u;\n', rc=0)
    # Units on standard input: keyed on their text.
    step("standard input", "ran", text="int niji_a;\n", rc=0, stdin=True)
    step("standard input, other text", "ran", text="#error niji\n", rc=1, stdin=True)
    step("standard input, first text again", "hit", text="int niji_a;\n", rc=0, stdin=True)
    # A fatal error after the unit read headers: gcc writes no dependency list, so nothing may be stored (stored with
    # none, it would be reused after a header it read changed).
    fatal = "#include <stdio.h>\n#include <niji_absent.h>\n"
    step("standard input, fatal error", "ran", text=fatal, rc=1, stdin=True)
    with open(features, "w") as f:
        f.write(text + "\n#error niji planted\n")
    step("standard input, fatal error, features.h changed", "ran", text=fatal, rc=1, stdin=True)
    with open(features, "w") as f:
        f.write(text)
    # Object runs (form.py's `-c` units and their `nm -S` listing): the listing is compared with a real run's, so a
    # stored one used after a header the unit read changed (the object's size follows NIJI_PLANT) is a failure.
    sized = "#include <stdio.h>\n#ifdef NIJI_PLANT\nchar niji_s[NIJI_PLANT];\n#else\nchar niji_s[2];\n#endif\n"
    step("object run", "ran", text=sized, rc=0, obj=True)
    step("object run unchanged", "hit", text=sized, rc=0, obj=True)
    with open(features, "w") as f:
        f.write(text + "\n#define NIJI_PLANT 5\n")
    step("object run, features.h changes the object's size", "ran", text=sized, rc=0, obj=True)
    with open(features, "w") as f:
        f.write(text + "\n#error niji planted\n")
    step("object run, features.h fails it", "ran", text=sized, rc=1, obj=True)
    with open(features, "w") as f:
        f.write(text)
    step("object run, features.h put back", "hit", text=sized, rc=0, obj=True)
    # Another assembler (the one gcc runs for -c) or another listing program first on PATH: each runs the real one.
    for tool, what in (("as", "another assembler"), ("nm", "another listing program")):
        tool_dir = os.path.join(base, "bin-" + tool)
        os.makedirs(tool_dir)
        with open(os.path.join(tool_dir, tool), "w") as f:
            f.write(f"#!/bin/sh\n# niji: {what}\nexec {shutil.which(tool)} \"$@\"\n")
        os.chmod(os.path.join(tool_dir, tool), 0o755)
        os.environ["PATH"] = tool_dir + ":" + path
        step(f"object run, {what}", "ran", text=sized, rc=0, obj=True)
        os.environ["PATH"] = path
    step("object run, the tools back", "hit", text=sized, rc=0, obj=True)
    # A forked worker (header_probe.fork_map): its records start empty and reach the parent whole through take/give.
    # This process holds one new result when it forks; the child runs one other unit.
    unit("int niji_f;\n", False, stdin=True)
    ran = _cache.stats.get("ran", 0)
    taken = os.path.join(base, "taken.pkl")
    pid = os.fork()
    if pid == 0:
        try:
            unit("int niji_g;\n", False, stdin=True)
            with open(taken, "wb") as f:
                pickle.dump(take(), f)
        finally:
            os._exit(0)
    os.waitpid(pid, 0)
    n[0] += 1  # the child's work directory
    with open(taken, "rb") as f:
        records = pickle.load(f)
    if len(records[0]) != 1 or records[2].get("ran") != 1:
        fails.append(f"forked child: took {len(records[0])} new results and {records[2].get('ran')} runs, want 1 and 1")
    give(records)
    if len(_cache.new) != 2 or _cache.stats.get("ran") != ran + 1:
        fails.append(f"forked child given: {len(_cache.new)} new results and {_cache.stats.get('ran')} runs, want 2 and {ran + 1}")
    step("forked child's unit, from the store", "hit", text="int niji_g;\n", rc=0, stdin=True)
    # Memos (alias_matrix.py's UAPI-PAIR sweep): a value over two trees (`inc` and one of its own) is reused only while
    # every name and content in both is unchanged; the value given is always the one a fresh computation gives.
    other = os.path.join(base, "other")
    os.makedirs(other)
    with open(os.path.join(other, "k.h"), "w") as f:
        f.write("int niji_k;\n")
    probe = os.path.join(inc, "sys", "types.h")
    with open(probe) as f:
        probe_text = f.read()

    def memo_step(what, want):
        calls = []

        def compute():
            calls.append(1)
            h = hashlib.sha256()
            for top in (inc, other):
                for d, ds, fs in sorted(os.walk(top, followlinks=True)):
                    for name in sorted(fs):
                        with open(os.path.join(d, name), "rb") as f:
                            h.update(os.path.relpath(os.path.join(d, name), top).encode() + f.read())
            return h.hexdigest()
        got, reused = memo(["self-test"], [inc, other], compute, compilers=("gcc",))
        how = "hit" if reused else "ran"
        if how != want or len(calls) != (0 if reused else 1) or got != compute():
            fails.append(f"memo, {what}: {how} (want {want}), value {'right' if got == compute() else 'stale'}")
    memo_step("first", "ran")
    memo_step("unchanged", "hit")
    for path, text_of, what in ((probe, probe_text, "a header of the first tree"),
                                (os.path.join(other, "k.h"), "int niji_k;\n", "a header of the second tree")):
        with open(path, "w") as f:
            f.write(text_of.replace("niji_k", "niji_j") if path != probe else text_of + "\n/* niji */\n")
        memo_step(f"{what} changed", "ran")
        with open(path, "w") as f:
            f.write(text_of)
        memo_step(f"{what} put back", "hit")
    added = os.path.join(other, "added.h")
    open(added, "w").close()
    memo_step("a file added", "ran")
    os.unlink(added)
    memo_step("the file removed", "hit")
    # A link moved from one walked directory to another changes what is read through it (Z sorts after P and Q, so
    # the walk reaches its target a second time).
    for d, text in (("P", "int niji_p;\n"), ("Q", "int niji_q;\n")):
        os.makedirs(os.path.join(other, d))
        with open(os.path.join(other, d, "a.h"), "w") as f:
            f.write(text)
    link = os.path.join(other, "Z")
    os.symlink("P", link)
    memo_step("a link to a walked directory added", "ran")
    for target, want in (("Q", "ran"), ("P", "hit")):
        os.unlink(link)
        os.symlink(target, link)
        memo_step(f"the link retargeted to {target}", want)
    return fails


if __name__ == "__main__":
    # unit_cache.py --self-test <copy of the headers> <scratch directory>
    if len(sys.argv) == 4 and sys.argv[1] == "--self-test":
        got = self_test(os.path.abspath(sys.argv[2]), os.path.abspath(sys.argv[3]))
        print("\n".join(got) if got else "unit_cache self-test: ok")
        sys.exit(1 if got else 0)
    sys.exit("usage: unit_cache.py --self-test <headers copy> <scratch dir>")
