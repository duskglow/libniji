#!/bin/sh
# The agent class's job runner, for a machine without ~/bin/jobrun: `jobrun-local.sh LOGS LABEL KIND -- CMD...`
# runs CMD with its output in LOGS/LABEL.log and, when it ends, appends the row the driver polls to LOGS/jobs.tsv
# (label, kind, start, end, rc, wall seconds; times ISO 8601 UTC, as jobrun writes them).
set -u
logs=$1 label=$2 kind=$3
shift 3
[ "${1:-}" = "--" ] && shift
mkdir -p "$logs" || exit 2
t0=$(date +%s)
s=$(date -u -d "@$t0" +%Y-%m-%dT%H:%M:%SZ)
"$@" > "$logs/$label.log" 2>&1
rc=$?
t1=$(date +%s)
printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$label" "$kind" "$s" "$(date -u -d "@$t1" +%Y-%m-%dT%H:%M:%SZ)" "$rc" \
    "$((t1 - t0))" >> "$logs/jobs.tsv"
exit $rc
