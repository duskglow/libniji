"""A result cache for the compiler runs of the header checks (GATE-XTASK-TESTS-PATH): a gcc or g++ run with
`-fsyntax-only` is a function of its command, its input text, the compiler, the files it reads and the names its
include directories hold. `install()` wraps `subprocess.run`; a run whose result is stored for the same inputs
returns that result (return code, standard output and error) without starting the compiler.

    import unit_cache; unit_cache.install(root)      # before any fork or thread; `flush()` in a forked child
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
still has the content it had then.

Runs that are not cached (they run as they always did): another program; no `-fsyntax-only`; output files (-o, -c, -S,
-E, -M*), options that move the search (-B, --sysroot, -iprefix, ...), an unknown option that names a path, an input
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
import shutil
import subprocess
import sys
import tempfile
import threading
import time

VERSION = 1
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
    """The results of earlier runs and this process's new ones. `entries`: key -> (dep set id, digest of the deps'
    contents, rc, stdout, stderr, last use); `depsets`: id -> tuple of deps ((dir position, name) or absolute path)."""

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

    def count(self, what):
        with self.lock:
            self.stats[what] = self.stats.get(what, 0) + 1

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
        """A digest of every name under `top` (following links), and whether `top` is a directory."""
        got = self.trees.get(top)
        if got:
            sigs, d, old = got
            if old:
                return d
            if all(dir_sig(p) == s for p, s in sigs):
                return d
        names, sigs = [], []
        youngest = 0.0
        if os.path.isdir(top):
            for dirpath, dirnames, filenames in os.walk(top, followlinks=True):
                dirnames.sort()
                rel = os.path.relpath(dirpath, top)
                st = dir_sig(dirpath)
                sigs.append((dirpath, st))
                youngest = max(youngest, st[2] / 1e9 if st else now())
                names += [f"d {rel}/{n}" for n in dirnames] + [f"f {rel}/{n}" for n in sorted(filenames)]
            d = hashlib.sha256("\n".join(names).encode("utf-8", "surrogateescape")).hexdigest()
        else:
            d = "absent" if not os.path.lexists(top) else "not a directory"
            st = dir_sig(top)
            sigs.append((top, st))
            youngest = st[2] / 1e9 if st else now()
        age = now() - youngest
        if age > RACY:
            self.trees[top] = (sigs, d, age > OLD)
        return d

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
        e = self.new.get(key) or self.entries.get(key)
        if e is None:
            return None
        deps = self.depsets.get(e[0])
        if deps is None or run.deps_digest(self, deps) != e[1]:
            return None
        with self.lock:
            self.used.add(key)
        return e

    def add(self, key, deps, digest, rc, out, err):
        dep_id = hashlib.sha256(repr(deps).encode("utf-8", "surrogateescape")).hexdigest()[:24]
        with self.lock:
            self.depsets.setdefault(dep_id, deps)
            self.new[key] = (dep_id, digest, rc, out, err, int(now()))

    def shard(self):
        """This process's new results and uses, in a file of its own (a forked child's, read by `finish`)."""
        if not self.new and not self.used:
            return
        os.makedirs(self.dir, exist_ok=True)
        deps = {self.new[k][0] for k in self.new}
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
                entries.update(s["new"])
                for k in s["used"]:
                    if k in entries:
                        entries[k] = entries[k][:5] + (t,)
                if name.split("-")[1] != str(os.getpid()):
                    for k, v in s["stats"].items():
                        stats[k] = stats.get(k, 0) + v
            entries = {k: v for k, v in entries.items() if t - v[5] < KEEP_DAYS * 86400}
            live = {v[0] for v in entries.values()}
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

    def __init__(self, store, args, kw):
        if not isinstance(args, (list, tuple)) or not args or not all(isinstance(a, str) for a in args):
            raise NotCached("command form")
        if kw.get("shell") or kw.get("executable") or kw.get("pass_fds") or kw.get("preexec_fn"):
            raise NotCached("process options")
        prog = os.path.basename(args[0])
        if not COMPILERS.match(prog):
            raise NotCached("not a compiler")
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
        if not syntax:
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
        self.exe = exe
        self.dirs = [d for _, d in dirs]  # as given: the spelling gcc's output and dep list use
        envs = sorted((k, v) for k, v in env.items() if ENV.match(k))
        h = hashlib.sha256()
        for part in (repr(VERSION), store.ident(exe), repr(canon), repr(listing), repr(same), repr(envs)):
            h.update(part.encode("utf-8", "surrogateescape") + b"\0")
        for c in contents:
            h.update(hashlib.sha256(c).digest())
        h.update(hashlib.sha256(stdin_text).digest())
        self.key = h.hexdigest()

    # Paths in outputs and deps: the run's input files and absolute directories, by position.
    def names(self):
        out = [(f"\0i{j}\0", given) for j, (given, _, _) in enumerate(self.files) if normable(given)]
        out += [(f"\0d{j}\0", d) for j, d in enumerate(self.dirs) if normable(d)]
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


def deliver(run, kw, rc, out, err):
    """The CompletedProcess (or CalledProcessError) the caller's `subprocess.run` would have given."""
    text = kw.get("text") or kw.get("universal_newlines") or kw.get("encoding") or kw.get("errors")

    def shape(data, stream):
        if not (kw.get("capture_output") or kw.get(stream) == subprocess.PIPE):
            return None
        if text:
            enc, errors = text_codec(kw)
            return data.decode(enc, errors).replace("\r\n", "\n").replace("\r", "\n")
        return data
    cp =subprocess.CompletedProcess(run.args, rc, shape(out, "stdout"), shape(err, "stderr"))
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
    try:
        run = Run(store, args, kw)
    except NotCached as e:
        store.count(f"not cached: {e}")
        return NEXT_RUN(args, **kw)
    e = store.lookup(run.key, run)
    if e is not None:
        store.count("hit")
        return deliver(run, kw, e[2], run.restore(e[3]), run.restore(e[4]))
    fd, mf = tempfile.mkstemp(prefix="niji-unit-deps-", suffix=".d")
    os.close(fd)
    try:
        kw2 = {k: v for k, v in kw.items() if k not in ("capture_output", "stdout", "stderr", "text", "universal_newlines",
                                                       "encoding", "errors", "check")}
        if "input" in kw2 and kw2["input"] is not None:
            kw2["input"] = run.stdin_text
        r = NEXT_RUN([*args, "-MD", "-MF", mf], stdout=subprocess.PIPE, stderr=subprocess.PIPE, **kw2)
        store.count("ran")
        out, err = r.stdout, r.stderr
        deps = read_deps(mf)
        if deps is not None and len(out) + len(err) <= MAX_OUTPUT:
            inputs = {g for g, _, _ in run.files} | {os.path.join(run.cwd, g) for g, _, _ in run.files}
            nd = tuple(run.norm_dep(p) for p in deps if p not in inputs and p != "-")
            digest = run.deps_digest(store, nd)
            if digest is not None:
                store.add(run.key, nd, digest, r.returncode, run.normalize(out), run.normalize(err))
                store.count("stored")
        return deliver(run, kw, r.returncode, out, err)
    finally:
        try:
            os.unlink(mf)
        except OSError:
            pass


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
    return True


def flush():
    """A forked child's new results to a shard (call it before `os._exit`)."""
    if _cache is not None:
        _cache.shard()


def finish():
    """Merge every process's new results into the store. Returns a one-line summary, or None when the cache is off."""
    if _cache is None:
        return None
    s = _cache.merge()
    skipped = sum(v for k, v in s.items() if k.startswith("not cached"))
    line = f"compile cache: {s.get('hit', 0)} reused, {s.get('ran', 0)} ran ({s.get('stored', 0)} stored), {skipped} not cacheable"
    if os.environ.get("NIJI_HEADER_CHECK_CACHE_STATS") == "1":
        line += "".join(f"\n  {v:7d} {k}" for k, v in sorted(s.items(), key=lambda x: -x[1]))
    return line
