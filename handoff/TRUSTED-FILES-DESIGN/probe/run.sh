#!/bin/sh
# TRUSTED-FILES-DESIGN probe: facts about the installed trusted files, then per-call costs.
# Run from anywhere: sh run.sh <out dir>. Read-only on the system.
set -u
here=$(cd "$(dirname "$0")" && pwd)
out=$1
mkdir -p "$out"
uname -r
cat /proc/sys/kernel/perf_event_paranoid
ls /sys/fs/ext4/features/ 2>/dev/null | tr '\n' ' '; echo
for f in /etc/ld.so.cache /etc/ld.so.preload /usr/lib/locale/locale-archive /usr/lib/locale/C.utf8/LC_CTYPE \
         /usr/share/locale/locale.alias /etc/localtime /etc/nsswitch.conf /etc/niji/execstack.d /usr/lib/niji/execstack.d; do
    stat -L -c '%n %s bytes uid=%u mode=%a type=%F fs=%m' "$f" 2>&1
    df -T "$f" 2>/dev/null | tail -1
done
cc -O2 -o "$out/cost" "$here/cost.c" || exit 1
n=100000
for v in base lseek fstat statx verity mmap; do
    for f in /etc/ld.so.cache /usr/lib/locale/locale-archive; do
        perf stat -x, -e instructions:u,instructions:k -o "$out/$v.$(basename $f).perf" "$out/cost" $v $f $n
        echo "$v $f: $(tr '\n' ' ' < "$out/$v.$(basename $f).perf" | tr -s ' ')"
    done
done
n=1000
for v in base mseal mmap; do
    perf stat -x, -e instructions:u,instructions:k -o "$out/$v.small.perf" "$out/cost" $v /etc/ld.so.cache $n
    echo "$v n=$n: $(tr '\n' ' ' < "$out/$v.small.perf" | tr -s ' ')"
done
