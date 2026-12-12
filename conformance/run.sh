#!/bin/sh
# C conformance suite (implementation-plan.md §4.3).
#
# Each conformance/c/*.c file is a self-checking C program that includes only standard headers
# (the installed glibc 2.39 headers: libniji is ABI-compatible with them) and libniji's own
# `include/` (the native C ABI's `niji/native.h`, D-X.10), links statically
# against libniji's libc.a with libniji's start object, and is started by libniji's own runtime.
# These tests exercise the library exactly as compiled C code does: real headers, real calling
# convention, real data-symbol access, real process start and exit.
#
# Directives, one per comment line in the source (all optional):
#   /* RUN-ARGS: a b c */          arguments after the program name
#   /* RUN-ENV: A=1 B=2 */         the whole environment, exactly (repeated names are kept;
#                                  passed by tools/execenv.c through execve)
#   /* EXPECT-EXIT: n */           the exit status (default 0)
#   /* EXPECT-SIGNAL: n */         the process must die of signal n instead
#   /* EXPECT-STDERR: text */      standard error must contain text (repeatable)
#   /* RUN-SECURE: yes */          run in secure-execution mode (AT_SECURE): a setgid copy in
#                                  $TMPDIR owned by a supplementary group of the caller; skipped
#                                  (and reported) if the caller has no such group
#   /* RUN-WRAP: cmd args */       run under cmd (e.g. `unshare -U --map-auto --map-root-user`,
#                                  a user namespace with several IDs); skipped (and reported)
#                                  if `cmd args true` fails here
#   /* LINK-LIBM: yes */           also link libniji's libm.a (before libc.a), for a program that
#                                  calls a libm export (fesetround, ...); FAIL if it is missing
#   /* LINK-UNWIND: yes */         also link the compiler's unwinder (libgcc_eh)
#   /* LINK-CXX: yes */            the source is C++17 (compiled by $CXX, default c++) and links
#                                  the compiler's static libstdc++ before libniji's libraries;
#                                  use with LINK-LIBM and LINK-UNWIND
#   /* LINK-NOW: yes */            link with -z now -z relro (the GOT, .got.plt included, lies
#                                  in PT_GNU_RELRO)
#   /* LINK-STATIC-PIE: relr */    link a static PIE (-static-pie), relative relocations packed
#                                  (relr) or as RELA entries (rela); it relocates itself
#   /* LINK-HELPERS: a b */        dynamic-link mode: the program links dynamically and runs twice,
#                                  on the reference C library and under libniji's ld.so with
#                                  libniji's libc.so.6; both runs must meet the EXPECT-* directives.
#                                  Each name is a helper source conformance/c/helpers/<name>.c,
#                                  built as a shared object and linked into the program by path
#                                  (DT_NEEDED, in this order, even if unused by name).
#   /* DLOPEN-HELPERS: c d */      dynamic-link mode: helpers built like LINK-HELPERS but not
#                                  linked (the program dlopens them)
#   /* HELPER-FLAGS: c -DX=1 */    extra compiler and linker flags for helper c (repeatable, one
#                                  line per helper), given in conformance/c/helpers (relative
#                                  files resolve there) with -L at the helper directory
#   /* LINK-EXPORT-DYNAMIC: yes */ dynamic-link mode: the program exports its symbols (-rdynamic)
#   /* NIJI-HEADERS: yes */        always build this program against libniji's staged headers,
#                                  as --niji-headers does (for a test of a header's own
#                                  declarations); FAIL if `cargo xtask so` has not staged them
#   /* OPT: -O2 */                 extra optimisation flags after the default -O1 (for a test whose
#                                  defect shows only when the compiler optimises across a call)
#   /* PENDING-NIJI: STORY */    dynamic-link mode: libniji's run is expected to fail until STORY
#                                  lands. The reference must pass; libniji's run failing is reported
#                                  PENDING and counted, and libniji's run passing is a FAIL (drop
#                                  the directive). A build failure is a FAIL either way.
#                                  The program finds its helpers in $CONF_HELPERS (also on
#                                  LD_LIBRARY_PATH). See conformance/README.md.
#
# CONF_SANDBOX, when set, is a command prefix for every run (each static program, and both runs of a
# dynamic-link program): tools/sandbox/seccomp_run.c with its options and `--`, so the suite runs
# under a server's system-call profile (tools/sandbox/README.md).
#
# `sh conformance/run.sh [name ...]` runs only the named tests. Until `cargo xtask so` has
# produced libc.a and the start object, the suite reports SKIPPED and succeeds.
#
# `sh conformance/run.sh --niji-headers [name ...]` (plan/headers.md P6) builds the programs
# against libniji's own headers instead of the build host's: `-nostdinc`, then the tree `cargo
# xtask so` staged in target/niji/include, the compiler's own include directory and the staged
# kernel UAPI headers (target/niji/uapi). Only the programs whose every `#include <...>` one of
# those directories holds are built (C programs; C++ needs the C++ library's headers); the others
# are listed NOT-COVERED and are not counted, unless named on the command line (then a FAIL).
# Logs carry `.lh` (conformance/build/<name>.lh.log), apart from the default mode's; executables go
# in conformance/build/lh/ under the program's own name, so a message that names the program (assert,
# err, the stack protector) reads as in the default mode.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/.." && pwd)
target=${CARGO_TARGET_DIR:-$root/target}
libc="$target/niji/libc.a"
crt="$target/niji/niji-crt1.o"
# A static PIE's start object (D-27.10: its _start relocates the executable first).
rcrt="$target/niji/niji-rcrt1.o"
cc=${CC:-cc}
lh=""
if [ "${1:-}" = "--niji-headers" ]; then
    lh=1; shift
fi
# The header search path, as up to four words (a path may hold blanks; the joined `-isystem<dir>`
# keeps each one word): the build host's headers plus libniji's `include/` (niji/native.h), or
# in --niji-headers mode libniji's staged headers alone.
inc1="-I$root/include"; inc2=""; inc3=""; inc4=""
stage="$target/niji/include"; uapi="$target/niji/uapi"; gccinc=$("$cc" -print-file-name=include)
# The staged headers' key part (computed once, only when a program needs it).
lhash=""
lh_hash() {
    [ -n "$lhash" ] || lhash=lh-$(cd "$target/niji" && find include uapi -type f | LC_ALL=C sort | xargs cat | sha256sum | cut -d' ' -f1)
}
if [ -n "$lh" ]; then
    if [ ! -f "$stage/features.h" ] || [ ! -d "$uapi" ]; then
        echo "conformance: FAIL --niji-headers ($stage or $uapi is missing; run cargo xtask so)"
        exit 1
    fi
    inc1="-nostdinc"; inc2="-isystem$stage"; inc3="-isystem$gccinc"; inc4="-isystem$uapi"
fi

if [ ! -f "$libc" ] || [ ! -f "$crt" ] || [ ! -f "$rcrt" ]; then
    count=$(ls "$here"/c/*.c 2>/dev/null | wc -l)
    echo "conformance: SKIPPED ($count C tests; run cargo xtask so to build libc.a and the start object)"
    exit 0
fi

directive() { sed -n "s|^/\* $1: \(.*\) \*/\$|\1|p" "$2"; }
# The `#include <...>` names of a source and of the local files it includes with `#include "..."`
# (resolved beside the including file; at most 8 deep). A subshell, so the recursion keeps its own
# variables.
angle_includes() (
    depth=$1; f=$2
    [ "$depth" -lt 8 ] || exit 0
    sed -n 's|^[[:space:]]*#[[:space:]]*include[[:space:]]*<\([^>]*\)>.*|\1|p' "$f"
    for q in $(sed -n 's|^[[:space:]]*#[[:space:]]*include[[:space:]]*"\([^"]*\)".*|\1|p' "$f"); do
        if [ -f "$(dirname "$f")/$q" ]; then angle_includes $((depth + 1)) "$(dirname "$f")/$q"; fi
    done
)

# Dynamic-link mode, libniji's side, linked and run the way a program is linked and run against
# libniji: the program and its helpers link against the products' own libc.so script
# (target/niji/libc.so: libc.so.6, libniji's libc_nonshared.a and the loader as needed; "-L"
# names target/niji, where the script's relative names resolve), so they need libc.so.6 by name
# (DT_NEEDED), and libniji's ld.so finds it on LD_LIBRARY_PATH (the helpers' directory, then
# target/niji). No other C library is named, so the one that runs is libniji's.
ldso="$target/niji/ld-linux-x86-64.so.2"
dynlibc=""
# dyn_setup: whether the products dynamic-link mode needs are there; sets dynlibc to the
# products' libc.so script.
dyn_setup() {
    [ -z "$dynlibc" ] || return 0
    for f in libc.so libc.so.6 libc_nonshared.a ld-linux-x86-64.so.2; do
        [ -f "$target/niji/$f" ] || return 1
    done
    dynlibc="$target/niji/libc.so"
}
# build_helper NAME DIR [ARGS...]: conformance/c/helpers/NAME.c as DIR/libNAME.so, with the
# program's HELPER-FLAGS for NAME, then ARGS (the C library of libniji's builds).
build_helper() {
    bh=$1; bd=$2; shift 2
    bflags=$(sed -n "s|^/\* HELPER-FLAGS: $bh \(.*\) \*/\$|\1|p" "$src")
    # shellcheck disable=SC2086
    (cd "$here/c/helpers" && "$cc" -std=c17 -O1 -shared -fPIC "$bh.c" -L "$bd" $bflags "$@" -o "$bd/lib$bh.so.$$") >>"$log" 2>&1 &&
        mv -f "$bd/lib$bh.so.$$" "$bd/lib$bh.so" || { rm -f "$bd/lib$bh.so.$$"; return 1; }
}
# run_dyn EXE DIR SUFFIX [LIBDIR]: run a dynamic-link program with its helpers in DIR (and the
# C library in LIBDIR: libniji's run; the reference's finds the host's by its own rules); its
# status in rc, its output in $log.SUFFIX.stdout and .stderr.
run_dyn() {
    set +e
    lpath="$2${4:+:$4}"
    if [ -n "$envs" ]; then
        # shellcheck disable=SC2086
        $sandbox "$execenv" $envs "LD_LIBRARY_PATH=$lpath" "CONF_HELPERS=$2" -- "$1" $args 2>"$log.$3.stderr" >"$log.$3.stdout" 9>&-
    else
        # shellcheck disable=SC2086
        $sandbox env LD_LIBRARY_PATH="$lpath" CONF_HELPERS="$2" "$1" $args 2>"$log.$3.stderr" >"$log.$3.stdout" 9>&-
    fi
    rc=$?
    set -e
}
# verdict LABEL STDERR: whether status $rc and STDERR meet the EXPECT-* directives (1 or 0 in
# ok), each miss printed.
verdict() {
    ok=1
    if [ -n "$want_sig" ]; then
        [ "$rc" -eq $((128 + want_sig)) ] || { ok=0; echo "conformance: $1: status $rc, expected signal $want_sig"; }
    else
        [ "$rc" -eq "$want_exit" ] || { ok=0; echo "conformance: $1: status $rc, expected $want_exit"; }
    fi
    directive EXPECT-STDERR "$src" > "$log.want"
    while IFS= read -r text; do
        grep -qF -- "$text" "$2" || { ok=0; echo "conformance: $1: stderr lacks: $text"; }
    done < "$log.want"
}

mkdir -p "$here/build"
[ -z "$lh" ] || mkdir -p "$here/build/lh"
execenv="$here/build/execenv"
sandbox=${CONF_SANDBOX:-}
# Executables are linked under a temporary name and renamed into place: a concurrent run
# (another test binary) may be executing the previous copy, which a rewrite in place would
# make fail with ETXTBSY.
[ "$execenv" -nt "$here/tools/execenv.c" ] ||
    { "$cc" -O1 -o "$execenv.$$" "$here/tools/execenv.c" && mv -f "$execenv.$$" "$execenv"; }
# The link drops the library sections a program never reaches (libc.a has a section per function
# and data object): ~5x smaller programs, far less written per run (CONF-DIET).
cflags="-std=c17 -O1 -static -nostdlib -fno-builtin -fstack-protector-strong -Wl,--gc-sections"
# A program is relinked only when an input changed. Its key: the products' contents, the headers,
# the source, the compiler and the flags. The products' hash is cached by their size, mtime and
# inode, so it is computed once per build of the products, not once per run.
pstat=$(stat -c '%s %y %i' "$libc" "$crt" "$rcrt" | tr '\n' ' ')
pcache="$here/build/.products.key"
if [ -f "$pcache" ] && [ "$(sed -n 1p "$pcache")" = "$pstat" ]; then
    phash=$(sed -n 2p "$pcache")
else
    phash=$(cat "$libc" "$crt" "$rcrt" | sha256sum | cut -d' ' -f1)
    printf '%s\n%s\n' "$pstat" "$phash" > "$pcache.$$" && mv -f "$pcache.$$" "$pcache"
fi
if [ -n "$lh" ]; then
    lh_hash; ihash=$lhash
else
    ihash=$(cd "$root" && find include -type f | LC_ALL=C sort | xargs cat | sha256sum | cut -d' ' -f1)
fi
# The mode's header path and key part; a NIJI-HEADERS program replaces them for itself.
g_inc1=$inc1; g_inc2=$inc2; g_inc3=$inc3; g_inc4=$inc4; g_ihash=$ihash
pass=0; fail=0; pending=0; uncovered=0
named=$#
# A set-group-ID copy (RUN-SECURE) is removed even if the runner stops in the middle of a test.
trap '[ -z "${secure:-}" ] || rm -f "$secure"' EXIT
# Test names (file names without .c) never contain blanks; the repository path may.
if [ $# -eq 0 ]; then
    set -- $(cd "$here/c" && ls *.c | sed 's/\.c$//')
fi
for name in "$@"; do
    src="$here/c/$name.c"
    exe="$here/build/${lh:+lh/}$name"
    log="$here/build/$name.log"
    # --niji-headers: its own log (the default line above is the format `cargo xtask affected` reads).
    [ -z "$lh" ] || log="$here/build/$name.lh.log"
    if [ -n "$lh" ]; then
        miss=""
        for h in $(angle_includes 0 "$src" | LC_ALL=C sort -u); do
            [ -f "$stage/$h" ] || [ -f "$uapi/$h" ] || [ -f "$gccinc/$h" ] || miss="$miss $h"
        done
        [ -z "$(directive LINK-CXX "$src")" ] || miss="$miss (C++)"
        if [ -n "$miss" ]; then
            if [ "$named" -gt 0 ]; then
                echo "conformance: FAIL $name (not covered by libniji's headers:$miss)"
                fail=$((fail + 1))
            else
                echo "conformance: NOT-COVERED $name:$miss"
                uncovered=$((uncovered + 1))
            fi
            continue
        fi
    fi
    inc1=$g_inc1; inc2=$g_inc2; inc3=$g_inc3; inc4=$g_inc4; ihash=$g_ihash
    if [ -n "$(directive NIJI-HEADERS "$src")" ]; then
        if [ ! -f "$stage/features.h" ] || [ ! -d "$uapi" ]; then
            echo "conformance: FAIL $name (NIJI-HEADERS: $stage or $uapi is missing; run cargo xtask so)"
            fail=$((fail + 1))
            continue
        fi
        inc1="-nostdinc"; inc2="-isystem$stage"; inc3="-isystem$gccinc"; inc4="-isystem$uapi"
        lh_hash; ihash=$lhash
    fi
    # OPT: extra optimisation flags, in every build of the program (they join the key via $flags).
    opt=$(directive OPT "$src")
    # One run of a program at a time across processes (nextest runs tests that share a program
    # concurrently): its executable, logs and RUN-SECURE copy are per name. Opening fd 9 again
    # for the next name releases this one; the program itself does not inherit it.
    exec 9>"$exe.lock"
    if command -v flock >/dev/null 2>&1; then flock 9; fi
    # LINK-LIBM: libniji's libm.a goes before libc.a (its undefined symbols resolve in libc.a);
    # its hash joins the key, so a rebuilt libm.a relinks the program.
    libm=""; mhash=""
    if [ -n "$(directive LINK-LIBM "$src")" ]; then
        libm="$target/niji/libm.a"
        if [ ! -f "$libm" ]; then
            echo "conformance: FAIL $name (LINK-LIBM: $libm is missing; run cargo xtask so)"
            fail=$((fail + 1))
            continue
        fi
        mhash=$(sha256sum < "$libm" | cut -d' ' -f1)
    fi
    # LINK-UNWIND: the compiler's unwinder (libgcc_eh) for a program that raises exceptions through
    # the library, with the index it finds call-frame information by (a static link has none
    # otherwise); libc.a again after it, for the unwinder's own references.
    unwind=""
    if [ -n "$(directive LINK-UNWIND "$src")" ]; then
        unwind="-Wl,--eh-frame-hdr -lgcc_eh $libc"
    fi
    # LINK-CXX: a C++ program (std::call_once, exceptions): the C++ compiler and its static
    # runtime; "-x none" makes the libraries after the source plain link inputs again.
    comp=$cc; flags=$cflags; lang=""; lang_end=""; cxxlibs=""; cxxbegin=""; cxxend=""
    if [ -n "$(directive LINK-CXX "$src")" ]; then
        comp=${CXX:-c++}; flags=$(printf '%s' "$cflags" | sed 's/-std=c17/-std=c++17/')
        lang="-x c++"; lang_end="-x none"; cxxlibs="-lstdc++"
        # The compiler's static-program begin/end objects (__dso_handle, which libstdc++ uses).
        cxxbegin=$("$comp" -print-file-name=crtbeginT.o); cxxend=$("$comp" -print-file-name=crtend.o)
    fi
    [ -z "$opt" ] || flags="$flags $opt"
    # LINK-NOW: bind now, so the linker puts the whole GOT (with the IRELATIVE target words of the
    # program's own ifuncs) inside PT_GNU_RELRO; without it they sit in .got.plt, outside RELRO.
    if [ -n "$(directive LINK-NOW "$src")" ]; then
        flags="$flags -Wl,-z,now -Wl,-z,relro"
    fi
    # LINK-STATIC-PIE: a static PIE that relocates itself at start (D-27.10), its relative
    # relocations as RELA entries (rela) or packed (relr, -z pack-relative-relocs). It starts from
    # niji-rcrt1.o, as a -static-pie link with the system's C library starts from its rcrt1.o.
    start=$crt
    case "$(directive LINK-STATIC-PIE "$src")" in
        "") ;;
        rela) flags="$(printf '%s' "$flags" | sed 's/ -static / -static-pie -fPIE /')"; start=$rcrt ;;
        relr) flags="$(printf '%s' "$flags" | sed 's/ -static / -static-pie -fPIE /') -Wl,-z,pack-relative-relocs"; start=$rcrt ;;
        *) echo "conformance: FAIL $name (LINK-STATIC-PIE: rela or relr)"; fail=$((fail + 1)); continue ;;
    esac
    # A C++ static PIE takes the compiler's position-independent begin/end objects, as the
    # compiler's own -static-pie link does (crtbeginT.o is for a fixed-address static program).
    if [ "$start" = "$rcrt" ] && [ -n "$cxxbegin" ]; then
        cxxbegin=$("$comp" -print-file-name=crtbeginS.o); cxxend=$("$comp" -print-file-name=crtendS.o)
    fi
    # LINK-HELPERS / DLOPEN-HELPERS: dynamic-link mode. Two builds of the helpers and the program:
    # the reference's (the host's C library and loader) and libniji's (the products' libc.so
    # script, libniji's ld.so as the program interpreter). Each helper is checked to exist after its build,
    # in both sets: a helper left unbuilt fails the test, whichever run would have noticed.
    dyn=""; linked=$(directive LINK-HELPERS "$src"); opened=$(directive DLOPEN-HELPERS "$src")
    helpers="$linked $opened"
    if [ -n "$linked" ] || [ -n "$opened" ]; then
        dyn=1; : > "$log"
        hdir="$exe.helpers"; ldir="$exe.helpers-niji"; mkdir -p "$hdir" "$ldir"
        rm -f "$hdir"/*.so "$ldir"/*.so
        hbad=""
        dyn_setup || hbad="no libc.so, libc.so.6, libc_nonshared.a or ld.so in target/niji for libniji's build; run cargo xtask so"
        for h in $helpers; do
            [ -z "$hbad" ] || break
            if [ ! -f "$here/c/helpers/$h.c" ]; then hbad="missing helper source conformance/c/helpers/$h.c"; break; fi
            build_helper "$h" "$hdir" || { hbad="helper $h does not build"; break; }
            build_helper "$h" "$ldir" -nodefaultlibs "-L$target/niji" "$dynlibc" -lgcc || { hbad="helper $h does not build against libniji"; break; }
            [ -f "$hdir/lib$h.so" ] && [ -f "$ldir/lib$h.so" ] || { hbad="helper $h was not built"; break; }
        done
        rdyn=""; [ -z "$(directive LINK-EXPORT-DYNAMIC "$src")" ] || rdyn="-rdynamic"
        pend=$(directive PENDING-NIJI "$src")
        # A pending program may call what libniji does not export yet: its run fails, not its link.
        unres=""; [ -z "$pend" ] || unres="-Wl,--unresolved-symbols=ignore-all"
        # The linked helpers by path, one per line (the repository path may hold blanks):
        # --no-as-needed keeps a helper the program reaches only through dlsym as DT_NEEDED.
        hlibs=""; llibs=""
        for h in $linked; do
            hlibs="$hlibs
$hdir/lib$h.so"; llibs="$llibs
$ldir/lib$h.so"
        done
        if [ -z "$hbad" ]; then
            oldifs=$IFS; IFS='
'
            # shellcheck disable=SC2086
            if ! "$cc" -std=c17 -O1 $opt $rdyn "$inc1" ${inc2:+"$inc2"} ${inc3:+"$inc3"} ${inc4:+"$inc4"} "$src" -Wl,--no-as-needed $hlibs -o "$exe.$$" >>"$log" 2>&1 \
                  || ! mv -f "$exe.$$" "$exe"; then
                rm -f "$exe.$$"; hbad="does not build"
            # shellcheck disable=SC2086
            elif ! "$cc" -std=c17 -O1 $opt $rdyn -nodefaultlibs "-Wl,--dynamic-linker=$ldso" $unres "$inc1" ${inc2:+"$inc2"} ${inc3:+"$inc3"} ${inc4:+"$inc4"} "$src" \
                  -Wl,--no-as-needed $llibs "-L$target/niji" "$dynlibc" -lgcc -o "$exe-niji.$$" >>"$log" 2>&1 \
                  || ! mv -f "$exe-niji.$$" "$exe-niji"; then
                rm -f "$exe-niji.$$"; hbad="does not build against libniji"
            fi
            IFS=$oldifs
        fi
        if [ -n "$hbad" ]; then
            echo "conformance: FAIL $name ($hbad; see ${log#"$root/"})"
            fail=$((fail + 1))
            continue
        fi
    fi
    key="$phash $mhash $ihash $(sha256sum < "$src" | cut -d' ' -f1) $comp $flags $lang $cxxlibs $unwind ${cxxbegin:-} ${cxxend:-}"
    if [ -n "$dyn" ] || { [ -x "$exe" ] && [ -f "$exe.key" ] && [ "$(cat "$exe.key")" = "$key" ]; }; then
        :   # unchanged: no relink, nothing written
    # shellcheck disable=SC2086
    elif ! "$comp" $flags "$inc1" ${inc2:+"$inc2"} ${inc3:+"$inc3"} ${inc4:+"$inc4"} "$start" $cxxbegin $lang "$src" $lang_end $cxxlibs $libm "$libc" $unwind -lgcc $cxxend -o "$exe.$$" >"$log" 2>&1 \
          || ! mv -f "$exe.$$" "$exe" || ! printf '%s\n' "$key" > "$exe.key"; then
        rm -f "$exe.$$" "$exe.key"
        echo "conformance: FAIL $name (does not build; see ${log#"$root/"})"
        fail=$((fail + 1))
        continue
    fi
    args=$(directive RUN-ARGS "$src")
    envs=$(directive RUN-ENV "$src")
    wrap=$(directive RUN-WRAP "$src")
    if [ -n "$wrap" ]; then
        # shellcheck disable=SC2086
        if ! $wrap true >/dev/null 2>&1; then
            echo "conformance: SKIP $name (RUN-WRAP unavailable: $wrap)"
            continue
        fi
    fi
    want_exit=$(directive EXPECT-EXIT "$src"); want_exit=${want_exit:-0}
    want_sig=$(directive EXPECT-SIGNAL "$src")
    # Dynamic-link mode: the reference's run, then libniji's, each judged as a static program is.
    if [ -n "$dyn" ]; then
        run_dyn "$exe" "$hdir" ref
        verdict "$name (reference)" "$log.ref.stderr"
        if [ "$ok" -ne 1 ]; then
            echo "conformance: FAIL $name on the reference (stderr: ${log#"$root/"}.ref.stderr)"
            fail=$((fail + 1))
            continue
        fi
        run_dyn "$exe-niji" "$ldir" niji "$target/niji"
        verdict "$name (libniji)" "$log.niji.stderr"
        if [ -n "$pend" ] && [ "$ok" -eq 1 ]; then
            echo "conformance: FAIL $name (PENDING-NIJI: $pend, but libniji's run meets the expectations now: remove the directive and the pending mark of its clause test)"
            fail=$((fail + 1))
        elif [ -n "$pend" ]; then
            echo "conformance: PENDING $name on libniji until $pend (fails as expected; stderr: $(head -c 200 "$log.niji.stderr" | head -n 1))"
            pass=$((pass + 1)); pending=$((pending + 1))
        elif [ "$ok" -eq 1 ]; then
            pass=$((pass + 1))
        else
            echo "conformance: FAIL $name on libniji (stderr: ${log#"$root/"}.niji.stderr)"
            fail=$((fail + 1))
        fi
        continue
    fi
    if [ -n "$(directive RUN-SECURE "$src")" ]; then
        group=$(id -Gn | tr ' ' '\n' | grep -vx "$(id -gn)" | head -n 1)
        if [ -z "$group" ]; then
            echo "conformance: SKIP $name (secure mode needs a supplementary group)"
            continue
        fi
        secure="${TMPDIR:-/tmp}/niji-conformance-$name-$$"   # per run: concurrent gates shared one path and removed each other's copy
        cp "$exe" "$secure" && chgrp "$group" "$secure" && chmod g+s "$secure" && exe="$secure"
    fi
    set +e
    if [ -n "$envs" ]; then
        # shellcheck disable=SC2086
        $sandbox "$execenv" $envs -- "$exe" $args 2>"$log.stderr" >"$log.stdout" 9>&-
    else
        # shellcheck disable=SC2086
        $sandbox $wrap "$exe" $args 2>"$log.stderr" >"$log.stdout" 9>&-
    fi
    rc=$?
    set -e
    # The set-group-ID copy is not left behind in $TMPDIR.
    if [ "$exe" = "${secure:-}" ]; then
        rm -f "$secure"
    fi
    verdict "$name" "$log.stderr"
    if [ "$ok" -eq 1 ]; then
        pass=$((pass + 1))
    else
        echo "conformance: FAIL $name (stderr: ${log#"$root/"}.stderr)"
        fail=$((fail + 1))
    fi
done
# The pending count (PENDING-NIJI programs, counted in passed) is reported apart.
if [ -n "$lh" ]; then
    echo "conformance: libniji's headers: $uncovered programs not covered (not counted)"
fi
if [ "$pending" -gt 0 ]; then
    echo "conformance: $pass passed, $fail failed ($pending of them pending on libniji)"
else
    echo "conformance: $pass passed, $fail failed"
fi
[ "$fail" -eq 0 ]
