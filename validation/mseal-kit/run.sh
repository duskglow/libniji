#!/bin/sh
# The sealing measurement kit (README.md): what sealing the trusted locale files costs a process, on and off, on the
# kernel this runs on. It copies a libniji source tree, adds the kit's switch to the copy (NIJI_SEAL_KIT=no turns
# sealing off for the process; the product has no such switch), builds the products there, and counts mseal_kit.c
# loading 1, 2 and 3 locale categories and LC_ALL with sealing on and off:
#   BAR      first, before anything is measured: what sealing may add per setlocale call (MSEAL_BAR, default 300
#            user instructions);
#   COUNT    user and kernel instructions per process (perf stat -e instructions:u,instructions:k, mean of RUNS),
#            else wall ns per process; VERDICT: (on - no) user instructions per setlocale call against the bar;
#   SYSCALLS the system calls of one process (strace -f -c), the ones sealing adds and the total;
# Counted at a fixed layout (setarch -R, when present). Not under valgrind: it hides the vDSO from its guest, so the
# version gate reads no kernel and nothing is sealed.
#
#   run.sh [--force-gate] [--check prctl] [--runs N] SRC WORK
#
# SRC: a libniji source tree (read only); WORK: a new directory for the copy, products and results.
# --force-gate: seal from Linux 3.0 instead of 6.10, so that a kernel without mseal runs the check and one failing
# mseal call (ENOSYS); for measuring the check where mseal does not exist. --check prctl: the seccomp check asks
# PR_GET_SECCOMP alone, without reading procfs status first (the cheaper check, to compare). LOCALE (default
# C.UTF-8): the locale set.
set -u
force=0
check=procfs
runs=1000
while [ $# -gt 0 ]; do
  case $1 in
    --force-gate) force=1; shift ;;
    --runs) runs=$2; shift 2 ;;
    --check) check=$2; shift 2 ;;
    *) break ;;
  esac
done
[ $# -eq 2 ] || { echo "usage: run.sh [--force-gate] [--check prctl] [--runs N] SRC WORK" >&2; exit 1; }
case $check in procfs|prctl) ;; *) echo "run.sh: --check procfs|prctl" >&2; exit 1 ;; esac
src=$1
work=$2
kit=$(cd "$(dirname "$0")" && pwd)
locale=${LOCALE:-C.UTF-8}
bar=${MSEAL_BAR:-300}
mkdir -p "$work/tree" || exit 2
work=$(cd "$work" && pwd)
t=$work/tree
(cd "$src" && tar cf - --exclude=./target .) | (cd "$t" && tar xf -) || exit 2

# The kit's switch, asked once per process where the version gate is first read.
f=$t/crates/boundary/src/trusted.rs
anchor='    if SEAL.load(Relaxed) == SEAL_UNASKED {'
grep -qxF "$anchor" "$f" || { echo "mseal-kit: no line '$anchor' in $f: the kit no longer fits this tree" >&2; exit 3; }
awk -v a="$anchor" '{ print } $0 == a {
  print "        if crate::process::secure_getenv(b\"NIJI_SEAL_KIT\").map(crate::strz::env_value) == Some(&b\"no\"[..]) {"
  print "            SEAL.store(SEAL_OFF, Relaxed);"
  print "            return;"
  print "        }"
}' "$f" > "$f.kit" && mv "$f.kit" "$f" || exit 3
if [ "$force" = 1 ]; then
  sed -i 's/^const MSEAL_KERNEL: u32 = 0x060a00;$/const MSEAL_KERNEL: u32 = 0x030000;/' "$f"
  grep -q '^const MSEAL_KERNEL: u32 = 0x030000;$' "$f" || { echo "mseal-kit: --force-gate does not fit this tree" >&2; exit 3; }
fi
if [ "$check" = prctl ]; then
  g=$t/crates/core/src/system.rs
  grep -qxF '    match seccomp_mode(sys) {' "$g" || { echo "mseal-kit: --check prctl does not fit this tree" >&2; exit 3; }
  sed -i 's/^    match seccomp_mode(sys) {$/    match None::<u32> {/' "$g" || exit 3
fi

echo "BAR: sealing may add at most $bar user instructions per setlocale call (on - no, each row divided by its calls)"
echo "mseal-kit: kernel $(uname -r), force-gate $force, check $check, locale $locale, runs $runs"
(cd "$t" && cargo xtask so) > "$work/so.log" 2>&1 || { tail -20 "$work/so.log"; echo "mseal-kit: build failed" >&2; exit 4; }
libc=$(find "$t/target/niji" -name libc.so.6 | head -1)
ldso=$(find "$t/target/niji" -name ld-linux-x86-64.so.2 | head -1)
[ -n "$ldso" ] || ldso=$(find "$t/target/niji" -name ld.so | head -1)
[ -n "$libc" ] && [ -n "$ldso" ] || { echo "mseal-kit: no libc.so.6 or loader under $t/target/niji" >&2; exit 4; }
lib=$(dirname "$libc")
${CC:-cc} -O2 -o "$work/mseal_kit" "$kit/mseal_kit.c" || exit 5

# One process: the loader started by hand, the same arguments and an environment of one variable on both sides
# (on and no are of equal length, so the environment moves nothing).
prog() { env -i NIJI_SEAL_KIT="$1" LC_ALL="$locale" "$ldso" --library-path "$lib" "$work/mseal_kit" "$2" "$locale" ${3:-}; }
perf=$(command -v perf || true)
if [ -n "$perf" ] && "$perf" stat -e instructions:u true > /dev/null 2>&1; then how=perf; else how=wall; fi
fixed=$(command -v setarch > /dev/null && setarch -R true 2> /dev/null && echo "setarch -R")
calls() { case $1 in all|env) echo 1 ;; *) echo "$1" ;; esac; }
echo "mseal-kit: counting with $how"
for n in 1 2 3 all env; do
  u_on=
  for s in on no; do
    m=$(prog "$s" "$n" maps) || { echo "mseal-kit: setlocale $n $locale failed (rc $?): pick an installed LOCALE" >&2; exit 6; }
    case $m in *": 0") echo "mseal-kit: row $n mapped no locale file ($locale is built in or not installed): set LOCALE to a locale libniji loads from files" >&2; exit 7 ;; esac
    if [ "$how" = perf ]; then
      out=$(env -i NIJI_SEAL_KIT="$s" LC_ALL="$locale" $fixed "$perf" stat -x, -e instructions:u,instructions:k -r "$runs" \
        "$ldso" --library-path "$lib" "$work/mseal_kit" "$n" "$locale" 2>&1 > /dev/null)
      u=$(printf '%s\n' "$out" | awk -F, '$3 ~ /instructions:u/ { print $1; exit }')
      k=$(printf '%s\n' "$out" | awk -F, '$3 ~ /instructions:k/ { print $1; exit }')
      echo "COUNT n=$n seal=$s instr_u_mean=$u instr_k_mean=$k ($m)"
      if [ "$s" = on ]; then u_on=$u; else
        awk -v n="$n" -v a="$u_on" -v b="$u" -v c="$(calls "$n")" -v bar="$bar" 'BEGIN { d = (a - b) / c;
          printf "VERDICT n=%s per_call_u=%.0f bar=%d %s\n", n, d, bar, (d <= bar ? "within" : "OVER") }'
      fi
    else
      a=$(date +%s%N); i=0
      while [ $i -lt "$runs" ]; do prog "$s" "$n" > /dev/null; i=$((i + 1)); done
      b=$(date +%s%N)
      echo "COUNT n=$n seal=$s wall_ns_per_process=$(( (b - a) / runs )) ($m)"
    fi
    if command -v strace > /dev/null; then
      env -i NIJI_SEAL_KIT="$s" LC_ALL="$locale" strace -f -c -o "$work/strace-$n-$s.txt" "$ldso" --library-path "$lib" \
        "$work/mseal_kit" "$n" "$locale" > /dev/null 2>&1
      echo "SYSCALLS n=$n seal=$s $(awk '$NF ~ /^(openat|read|fstatfs|prctl|mseal|close|total)$/ { printf "%s=%s ", $NF, $4 }' "$work/strace-$n-$s.txt")"
    fi
  done
done
echo "mseal-kit: done; the strace tables and logs are in $work"
