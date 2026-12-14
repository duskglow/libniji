#!/bin/bash
# The interpreter's trace of a trace-at-build `cargo xtask so` (LAYOUT-LDSO-ORDER):
# usage: NIJI_HOT_LISTS=<lists dir> tools/hottext/ldso_trace.sh <tree> --products <dir> --config <path>...
#   <dir> holds this build's interpreter linked ungrouped (ld-linux-x86-64.so.2), its libc.so.6 and
#   niji-crt1.o. Each --config names a configuration file this interpreter opens (its build prefix joined
#   with each of niji_ld::search::CONFIG_FILES, as `cargo xtask so` passes them): every trace sees none.
#   Two dynamic programs of this build, run by that interpreter, are traced with trace_gdb.py
#   (HOT_TEXT_LDSO: the interpreter's functions, first-touch order, every CPU class merged):
#     true   main returns at once: libc.so.6 alone (every dynamic program's start-up);
#     libs3  main calls one function in each of three trivial libraries (the per-object paths).
#   Writes <lists dir>/ldso.<mode>.names; `cargo xtask so` makes ldso-text.list and ldso-text.signatures from
#   them and links the interpreter grouped.
#   LAYOUT-DYN-TRACE: the same `true` start and `tool` (dyn_tool.c, ls-shaped over a fixed 12-entry directory)
#   are also traced for libc.so.6's own functions (HOT_TEXT_LIB); <lists dir>/libc.dyn.<mode>.names lay out
#   libc.so.6 (not libc.a). libc.so.6 is a pinned soname (crates/ld/src/search.rs: no run path serves it), so
#   the programs name the by-path copy `cargo xtask so` passes (DT_SONAME rewritten, libc_by_path). Run it only through `cargo xtask so`. libniji binaries only.
#   As regen.sh: the trace is a function of the tree, not of the host or of how fast the trace ran. The
#   `true` trace again with 2 s at every time read (HOT_TEXT_SLOW) and on a simulated one-node host
#   (HOT_TEXT_HOST_NODES=1) must give the same names (TRACE-TIME-PIN, TRACE-NUMA-PIN).
set -eu
export PYTHONDONTWRITEBYTECODE=1
here=$(cd "$(dirname "$0")" && pwd)
T=$(cd "$1" && pwd); shift
L=${NIJI_HOT_LISTS:-}
if [ -z "$L" ] || [ ! -d "$L" ]; then
    echo "ldso_trace: NIJI_HOT_LISTS must name the lists directory of this build (cargo xtask so sets it)" >&2
    exit 1
fi
P=
configs=()
while [ $# -gt 0 ]; do
    case $1 in --products) P=$(cd "$2" && pwd); shift 2;;
        --config) case $2 in /*) configs+=("$2");; *) echo "ldso_trace: --config $2: not an absolute path" >&2; exit 1;; esac; shift 2;;
        *) echo "ldso_trace: unknown argument $1 (usage: NIJI_HOT_LISTS=<dir> ldso_trace.sh <tree> --products <dir> --config <path>...)" >&2; exit 1;; esac
done
[ -n "$P" ] || { echo "ldso_trace: --products <dir> is required" >&2; exit 1; }
[ ${#configs[@]} -gt 0 ] || { echo "ldso_trace: --config <path> is required (the configuration files of the interpreter; cargo xtask so passes them)" >&2; exit 1; }
for f in ld-linux-x86-64.so.2 libc.so.6 niji-crt1.o libc_nonshared.a; do
    [ -f "$P/$f" ] || { echo "ldso_trace: $P/$f missing" >&2; exit 1; }
done
cc=${CC:-cc}
# Under /tmp with a fixed-length name: the programs' interpreter path and run path have the same length on
# every host and in every role (the interpreter reads both).
work=$(mktemp -d /tmp/ldso-trace.XXXXXX)
trap 'rm -rf "$work"' EXIT
cd "$work"
# shellcheck source=tools/hottext/runner.sh
. "$here/runner.sh"
canon_prepare
# The interpreter reads its configuration files (preload list, cache) below its build prefix when they
# exist: every trace sees none (a file of the emptied run directory, never created), whatever the host has.
k=0
for c in "${configs[@]}"; do
    k=$((k + 1))
    hot_redirect="${hot_redirect:+$hot_redirect:}$c=@run/loader-config.$k"
done
# libc.so.6 of <dir> names itself by path (no DT_SONAME): the programs need it at $work/libc.so.6.
cp "$P/ld-linux-x86-64.so.2" "$work/ld.so"
cp "$P/libc.so.6" "$work/libc.so.6"
probe() { # <name> <libraries>: a program of this build calling one function in each library
    local name=$1 n=$2 k libs="" decl="" body=""
    for k in $(seq 1 "$n"); do
        printf 'int f%d(void){return %d;}\n' "$k" "$k" > "l$k.c"
        "$cc" -O1 -fPIC -shared -nostdlib -Wl,-soname,"libl$k.so" "l$k.c" -o "libl$k.so"
        libs="$libs -l:libl$k.so"; decl="$decl int f$k(void);"; body="$body s+=f$k();"
    done
    printf '%s int main(void){long s=0;%s return s==%d?0:1;}\n' "$decl" "$body" $((n * (n + 1) / 2)) > "$name.c"
    # Linked as the compiler links every position-independent program (its crtbeginS.o and crtendS.o,
    # libc_nonshared.a), as the start-up fault probe of crates/products/tests/image/hot_text_products.rs
    # is: crtbeginS.o's weak references (`_ITM_*`, `__cxa_finalize`) take the interpreter's full lookup
    # at start, so those functions are traced and grouped, not left wherever the rest of .text puts them.
    # shellcheck disable=SC2086
    "$cc" -O1 -fno-stack-protector -fcf-protection=none -nostdlib -fPIE -pie -Wl,--no-as-needed \
        -Wl,--dynamic-linker="$work/ld.so" "$P/niji-crt1.o" "$crtbegin" "$name.c" -L. $libs -Wl,-rpath,"$work" \
        "$P/libc_nonshared.a" "$work/libc.so.6" "$work/ld.so" -lgcc "$crtend" -o "$name"
}
crtbegin=$("$cc" -print-file-name=crtbeginS.o)
crtend=$("$cc" -print-file-name=crtendS.o)
for f in "$crtbegin" "$crtend"; do
    [ -f "$f" ] || { echo "ldso_trace: $cc has no $f" >&2; exit 1; }
done
probe true 0
probe libs3 3
# LAYOUT-DYN-TRACE: the tool probe (dyn_tool.c, `ls <dir>`-shaped), over a directory of fixed names made here
# before any trace runs (the work directory itself gains the traces' logs while they run).
"$cc" -O2 -fno-stack-protector -fcf-protection=none -nostdlib -fPIE -pie -Wl,--dynamic-linker="$work/ld.so" \
    "$P/niji-crt1.o" "$here/dyn_tool.c" -Wl,-rpath,"$work" "$P/libc_nonshared.a" "$work/libc.so.6" "$work/ld.so" -lgcc -o tool
mkdir "$work/dir"
for f in alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu; do echo "$f" > "$work/dir/$f"; done
mkdir "$work/dir/sub"
run_traced "$work/true.names" "$work/gdb.true.log" HOT_TEXT_LDSO="$work/ld.so" LANG=C -- ./true
run_traced "$work/libs3.names" "$work/gdb.libs3.log" HOT_TEXT_LDSO="$work/ld.so" LANG=C -- ./libs3
run_traced "$work/slow.names" "$work/gdb.slow.log" HOT_TEXT_LDSO="$work/ld.so" HOT_TEXT_SLOW=2 LANG=C -- ./true
run_traced "$work/numa1.names" "$work/gdb.numa1.log" HOT_TEXT_LDSO="$work/ld.so" HOT_TEXT_HOST_NODES=1 LANG=C -- ./true
# LAYOUT-DYN-TRACE: libc.so.6's functions in the same dynamic start (HOT_TEXT_LIB) and in the tool probe, the
# start again under the time and topology checks; `cargo xtask so` lays libc.so.6 (not libc.a) out from them.
run_traced "$work/libc.true.names" "$work/gdb.libc.true.log" HOT_TEXT_LIB="$work/libc.so.6" HOT_TEXT_CLASS_FREE=1 LANG=C -- ./true
run_traced "$work/libc.tool.names" "$work/gdb.libc.tool.log" HOT_TEXT_LIB="$work/libc.so.6" LANG=C -- ./tool "$work/dir"
run_traced "$work/libc.slow.names" "$work/gdb.libc.slow.log" HOT_TEXT_LIB="$work/libc.so.6" HOT_TEXT_CLASS_FREE=1 HOT_TEXT_SLOW=2 LANG=C -- ./true
run_traced "$work/libc.numa1.names" "$work/gdb.libc.numa1.log" HOT_TEXT_LIB="$work/libc.so.6" HOT_TEXT_CLASS_FREE=1 HOT_TEXT_HOST_NODES=1 LANG=C -- ./true
traces_wait
for m in slow numa1; do
    for t in "" libc.; do
        if ! cmp -s "$work/${t}true.names" "$work/$t$m.names"; then
            what=${t:+libc.so.6 }; what=${what:-interpreter }
            echo "ldso_trace: the $what$m trace differs from its true trace (a host input trace_gdb.py does not answer):" \
                 "$(diff "$work/${t}true.names" "$work/$t$m.names" | grep '^[<>]' | head -20 | tr '\n' ' ')" >&2
            exit 1
        fi
    done
done
for m in true libs3; do
    [ -s "$work/$m.names" ] || { echo "ldso_trace: the $m trace ran no function of the interpreter" >&2; exit 1; }
    cp "$work/$m.names" "$L/ldso.$m.names"
    echo "ldso-text: $m: $(wc -l < "$work/$m.names") names"
done
for m in true tool; do
    grep -qx __niji_libc_early_init "$work/libc.$m.names" ||
        { echo "ldso_trace: the libc.so.6 $m trace never ran __niji_libc_early_init (armed after the library's first code?)" >&2; exit 1; }
    cp "$work/libc.$m.names" "$L/libc.dyn.$m.names"
    echo "libc-dyn-text: $m: $(wc -l < "$work/libc.$m.names") names"
done
grep -h "^trace_gdb:" "$work"/gdb.*.log | sort | uniq -c | sed 's/^/ldso-text: /' || true
