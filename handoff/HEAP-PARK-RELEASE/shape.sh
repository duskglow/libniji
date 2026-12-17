#!/bin/sh
# Memory shapes of an exited thread's heap cache, base against head, one host, one build profile.
#   shape.sh build <tag>   build the role tree (cargo xtask so, default profile) and keep ld.so + libc.so.6 in $W/<tag>
#   shape.sh head [n]      build head, then measure
#   shape.sh measure [n]   n rounds (default 5), each running base, head and glibc back to back:
#                          gui = handoff/MEM-FOOTPRINT-PLAN/gui.c "8 0", Private_Dirty after the 8 threads exit;
#                          burst = handoff/HEAP-PARK-RELEASE/threads.c "burst", Private_Dirty before the threads,
#                          after they exit, and the difference; then the medians.
# Run as a jobrun --script job on the role; $ROLE names the role tree (default sh4).
set -eu
. "$HOME/.cargo/env"
ROLE=${ROLE:-sh4}
T=$HOME/w/$ROLE
W=$HOME/work/HEAP-PARK-RELEASE-5/shape
mkdir -p "$W"
case "$1" in
build)
    cd "$T"
    grep -E '^(head|base_sha|merge_base|dirty)=' .synced
    cargo xtask so
    rm -rf "${W:?}/$2" && mkdir -p "$W/$2"
    cp target/niji/ld-linux-x86-64.so.2 target/niji/libc.so.6 "$W/$2/"
    grep -E '^(head|dirty)=' .synced >"$W/$2/synced"
    sha256sum "$W/$2/libc.so.6"
    ;;
measure)
    n=${2:-5}
    gcc -O2 -pthread "$T/handoff/MEM-FOOTPRINT-PLAN/gui.c" -o "$W/gui"
    gcc -O2 -pthread "$T/handoff/HEAP-PARK-RELEASE/threads.c" -o "$W/threads"
    # Write the copied libraries back first: page-cache pages not yet written back count as Private_Dirty
    # in the process that maps them (+1.2 MB before the threads, +2.3 MB after, seen on a fresh copy).
    sync "$W"/base/* "$W"/head/*
    cat /sys/kernel/mm/transparent_hugepage/enabled
    for v in base head; do echo "$v: $(tr '\n' ' ' <"$W/$v/synced")"; done
    : >"$W/raw.tsv"
    i=1
    while [ "$i" -le "$n" ]; do
        for v in base head glibc; do
            if [ "$v" = glibc ]; then run=""; else run="$W/$v/ld-linux-x86-64.so.2 --library-path $W/$v"; fi
            g=$($run "$W/gui" 8 0 | awk '/threads exited/ { print $4 }')
            b=$($run "$W/threads" burst)
            before=$(echo "$b" | cut -f3)
            after=$(echo "$b" | cut -f5)
            printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$v" "$i" "$g" "$before" "$after" "$((after - before))" >>"$W/raw.tsv"
        done
        i=$((i + 1))
    done
    printf 'tag\tround\tgui_exited_kB\tburst_before_kB\tburst_after_kB\tburst_delta_kB\n'
    cat "$W/raw.tsv"
    echo "medians of $n (kB private dirty)"
    printf 'tag\tgui_exited\tburst_before\tburst_after\tburst_delta\n'
    for v in base head glibc; do
        line=$v
        for c in 3 4 5 6; do
            m=$(awk -v v="$v" -v c="$c" '$1 == v { print $c }' "$W/raw.tsv" | sort -n | awk '{ a[NR] = $1 } END { print a[int((NR + 1) / 2)] }')
            line="$line	$m"
        done
        echo "$line"
    done
    ;;
head)
    sh "$0" build head
    sh "$0" measure "${2:-5}"
    ;;
*)
    echo "usage: shape.sh build <tag> | measure [n] | head [n] (build head, then measure)" >&2
    exit 2
    ;;
esac
