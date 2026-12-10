#!/bin/bash
# LAB-ONLY: self-test of validation/loader_proof.c (MEASURE-LOADER-PROOF), the check every dynamic measurement makes
# that libniji's loader is what starts the measured program. Spec clause: no spec clause (a measurement tool).
#
#   bash validation/loader_proof_test.sh        (from the tree root; exit 0 and a pass line, or 1)
#
# Host programs stand in for the cases that need no build: the host's own loader is the "expected" loader of a host
# program (proved), and any other object with a build id is a wrong one (refused). Section 4 uses libniji's built
# loader (target/niji/ld-linux-x86-64.so.2) and the host's: a program whose interpreter is libniji's is proved, the
# same program linked with the host's interpreter (what PERF-GAPS-1210 measured without noticing) is refused.
# Section 5 runs validation/wl_kits.sh itself beside stand-ins: its proof step refuses a dynamic kit that the products'
# loader does not start, before anything is measured (SNAPSHOT-KIT-LOADER-PROOF).
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/.." && pwd)
fails=0
check() { # name want got
    if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: want [$2] got [$3]"; fails=$((fails + 1)); fi
}
for t in cc readelf; do
    command -v $t > /dev/null || { echo "loader_proof_test: SKIP: $t is not installed (the tool is built with cc)"; exit 0; }
done
tmp=$(mktemp -d) || exit 1
trap 'rm -rf "$tmp"' EXIT
P=$tmp/loader_proof
cc -O2 -Wall -Wextra -Werror -o "$P" "$here/loader_proof.c" || { echo "FAIL loader_proof.c does not build"; exit 1; }
interp() { readelf -lW "$1" | sed -n 's/.*Requesting program interpreter: \(.*\)]/\1/p'; }

# 1. A host dynamic program (built here, so it has a build id and an interpreter on every host).
printf 'int main(void) { return 3; }\n' > "$tmp/main.c"
cc -o "$tmp/prog" "$tmp/main.c" -Wl,--build-id
host_ld=$(interp "$tmp/prog")
[ -n "$host_ld" ] || { echo "FAIL the host compiler's program has no PT_INTERP"; exit 1; }
"$P" "$host_ld" "$tmp/prog" > "$tmp/out" 2> "$tmp/err"; check "host program, host loader expected: proved (rc)" 0 "$?"
check "proof names the loader" 1 "$(grep -c "started by libniji's loader $host_ld (build id [0-9a-f]*, mapped at 0x" "$tmp/out")"
check "the program never ran (no output of it)" "" "$(cat "$tmp/err")"

# 2. The wrong loader: the expected build id is another object's (the program itself, then the host libc).
"$P" "$tmp/prog" "$tmp/prog" > /dev/null 2> "$tmp/err"; check "another object expected: refused (rc)" 1 "$?"
check "refusal names what was mapped and both build ids" 1 "$(grep -c "FAIL: $tmp/prog is started by .* (build id [0-9a-f]*), not libniji's loader $tmp/prog (build id [0-9a-f]*)" "$tmp/err")"
libc=$(ldd "$tmp/prog" 2> /dev/null | sed -n 's/.*libc.so.6 => \([^ ]*\) .*/\1/p')
if [ -n "$libc" ]; then
    "$P" "$libc" "$tmp/prog" > /dev/null 2>&1; check "host libc expected: refused (rc)" 1 "$?"
fi

# 3. Refusals that need no loader: no interpreter, no program, no build id, usage.
if cc -static -o "$tmp/sprog" "$tmp/main.c" 2> /dev/null; then
    "$P" "$host_ld" "$tmp/sprog" > /dev/null 2> "$tmp/err"; check "static program: refused (rc)" 1 "$?"
    check "static refusal says why" 1 "$(grep -c 'has no program interpreter (AT_BASE 0' "$tmp/err")"
else
    echo "skip static program: the host has no static C library (cc -static failed)"
fi
"$P" "$host_ld" "$tmp/missing" > /dev/null 2> "$tmp/err"; check "missing program: refused (rc)" 1 "$?"
check "missing program says it did not start" 1 "$(grep -c 'did not start (exit status 127)' "$tmp/err")"
cc -o "$tmp/noid" "$tmp/main.c" -Wl,--build-id=none
"$P" "$tmp/noid" "$tmp/prog" > /dev/null 2> "$tmp/err"; check "expected object without build id (rc)" 2 "$?"
"$P" /dev/null "$tmp/prog" > /dev/null 2>&1; check "expected file not ELF (rc)" 2 "$?"
"$P" "$host_ld" > /dev/null 2>&1; check "usage (rc)" 2 "$?"

# 4. libniji's loader against the host's: the interpreter pointed at libniji's ld.so is proved, pointed at the host's
# loader is refused (the program is never run, so libniji's loader need not find a libc for it).
N=$root/target/niji/ld-linux-x86-64.so.2
if [ -f "$N" ]; then
    cc -o "$tmp/nprog" "$tmp/main.c" "-Wl,--dynamic-linker=$N"
    "$P" "$N" "$tmp/nprog" > "$tmp/out" 2>&1; check "interpreter libniji's: proved (rc)" 0 "$?"
    "$P" "$N" "$tmp/prog" > /dev/null 2> "$tmp/err"; check "interpreter the host's: refused (rc)" 1 "$?"
    check "refusal names the host loader" 1 "$(grep -c "is started by .*ld-linux-x86-64.so.2 (build id" "$tmp/err")"
    ln -s "$N" "$tmp/ld.so"
    cc -o "$tmp/sprog2" "$tmp/main.c" "-Wl,--dynamic-linker=$tmp/ld.so"
    "$P" "$N" "$tmp/sprog2" > /dev/null 2>&1; check "interpreter a symlink to libniji's: proved (rc)" 0 "$?"
else
    echo "skip section 4: $N is not built (cargo xtask so); sections 1-3 prove the check itself"
fi

# 5. The call site in validation/wl_kits.sh (SNAPSHOT-KIT-LOADER-PROOF): the real script, run beside stand-ins for
# what it sources and calls (one workload "t" running @/prog, a kit per column, products keyed "SHA-LINK", perf and
# strace that record that they ran). The dynamic kit's prog is the host program. Products whose ld.so is another
# object: rc 1 and nothing measured; products whose ld.so is the host's loader: proved, and the run goes on to its end.
V=$tmp/v
WLD=$tmp/wl
mkdir -p "$V" "$tmp/bin" "$WLD/src/s1" "$WLD/work"
cp "$here/wl_kits.sh" "$here/loader_proof.c" "$V/"
: > "$WLD/src/s1/Cargo.toml"
printf 'WL_DEFS=("t|@/prog")\n' > "$V/wl_workloads.sh"
printf 'wl_key() { echo "$1-$WL_LINK"; }\n' > "$V/wl_lock.sh"
printf 'exit 0\n' > "$V/wl_prep.sh"
printf 'print("match")\n' > "$V/wl_kits.py"
printf '#!/bin/sh\necho "$0" >> %s/measured\nexit 0\n' "$tmp" > "$tmp/bin/perf"
cp "$tmp/bin/perf" "$tmp/bin/strace"
chmod +x "$tmp/bin/perf" "$tmp/bin/strace"
for k in glibc/bin s1-static/bin s1-dynamic/bin; do mkdir -p "$WLD/kit/$k" && cp "$tmp/prog" "$WLD/kit/$k/prog"; done
mkdir -p "$WLD/products/s1-dynamic"
cp "$tmp/prog" "$WLD/products/s1-dynamic/ld-linux-x86-64.so.2"
kits() { WL=$WLD WLK_RUNS=1 PATH="$tmp/bin:$PATH" bash "$V/wl_kits.sh" s1 > "$tmp/kout" 2> "$tmp/kerr"; }
kits; check "wl_kits: dynamic kit not started by the products' loader: rc 1" 1 "$?"
check "wl_kits: refusal names the program" 1 "$(grep -c "the dynamic column would not be libniji's (prog, above): nothing measured" "$tmp/kerr")"
check "wl_kits: nothing measured after a refusal" 0 "$(cat "$tmp/measured" 2> /dev/null | wc -l)"
ln -sf "$host_ld" "$WLD/products/s1-dynamic/ld-linux-x86-64.so.2"
kits; check "wl_kits: dynamic kit started by the products' loader: rc 0" 0 "$?"
check "wl_kits: proved, then measured to the end" 1 "$(grep -c '^wl_kits: exit 0' "$tmp/kout")"

[ $fails = 0 ] || { echo "loader_proof_test: $fails FAILED"; exit 1; }
echo "loader_proof_test: all passed"
