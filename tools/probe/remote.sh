#!/bin/bash
# LAB-ONLY: this script drives the project's own test hosts and is not needed to build or test libniji.
# remote.sh <file.c> [probe options...]   - run ~/bin/probe on keke for one probe source.
#   tools/probe/remote.sh my_probe.c --niji '~/w/<role>' --args a b     (--niji is required: no default tree)
# The source (and the file named by --stdin, if any) is copied to ~/probe-in/ on keke, then
# `~/bin/probe` runs there; its output and exit status (0 SAME, 1 DIFFERENT, 2 error) come back.
# `remote.sh --install` copies tools/probe/probe to keke as ~/bin/probe and records its git blob id in ~/bin/probe.stamp.
# Every other mode first checks, in the ssh call it already makes, that the stamp equals the blob id of this
# checkout's tools/probe/probe; a stale or missing stamp is refused (exit 2) naming the --install command.
# Other probe modes need no file: `remote.sh --find word...`, `--show HASH`, `--record HASH`, `--selftest --niji TREE`.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
. "$here/../../validation/lab_host.sh"
HOST=keke
KEKE=claude@$(lab_addr $HOST)
SSH="ssh -o BatchMode=yes $KEKE"
# The blob id of the exact bytes --install copies (--no-filters: the installed file is the raw file).
blob=$(git hash-object --no-filters "$here/probe")
case "$blob" in ''|*[!0-9a-f]*) echo "remote.sh: cannot hash $here/probe" >&2; exit 2 ;; esac
if [ "${1:-}" = "--install" ]; then
    scp -o BatchMode=yes "$here/probe" "$KEKE:bin/probe.new" >/dev/null
    $SSH "chmod 755 ~/bin/probe.new && mv ~/bin/probe.new ~/bin/probe && echo $blob > ~/bin/probe.stamp && mkdir -p ~/probe-in && echo installed ~/bin/probe $blob"
    exit 0
fi
[ $# -ge 1 ] || { echo "usage: remote.sh <file.c> --niji '~/w/<role>' [probe options]  |  --install | --find W.. | --show H | --record H | --selftest --niji '~/w/<role>'" >&2; exit 2; }
# Refuse an installed probe whose stamp is not this checkout's blob (a stale copy, or one installed before stamps),
# in the ssh call made anyway, before anything is uploaded.
$SSH "[ \"\$(cat ~/bin/probe.stamp 2>/dev/null)\" = $blob ] || { echo 'probe on $HOST is stale: run tools/probe/remote.sh --install' >&2; exit 2; }; mkdir -p ~/probe-in" || exit 2
cmd='~/bin/probe'
file=
case "$1" in
    --*) ;;
    *) file=$1; shift
       [ -f "$file" ] || { echo "remote.sh: no such file: $file" >&2; exit 2; }
       h=$(sha256sum "$file" | cut -c1-12)
       rname="probe-in/$h-$(basename "$file")"
       scp -o BatchMode=yes "$file" "$KEKE:$rname" >/dev/null
       cmd="$cmd $(printf '%q' "$rname")" ;;
esac
while [ $# -gt 0 ]; do
    a=$1; shift
    if [ "$a" = "--stdin" ] && [ $# -gt 0 ]; then
        sf=$1; shift
        [ -f "$sf" ] || { echo "remote.sh: no such --stdin file: $sf" >&2; exit 2; }
        rs="probe-in/$(sha256sum "$sf" | cut -c1-12)-stdin"
        scp -o BatchMode=yes "$sf" "$KEKE:$rs" >/dev/null
        cmd="$cmd --stdin $(printf '%q' "$rs")"
    else
        case "$a" in
            '~/'*) cmd="$cmd ~/$(printf '%q' "${a#\~/}")" ;;   # a tree path such as ~/w/b is expanded on keke
            *) cmd="$cmd $(printf '%q' "$a")" ;;
        esac
    fi
done
exec $SSH "$cmd"
