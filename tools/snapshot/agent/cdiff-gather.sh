#!/bin/sh
# Snapshot step cdiff-gather (agent class: runs where the driver runs, which reaches every host class). Copies
# completed configure-diff shards from zen1's RAM dir into skylake-sp's RAM dir before cdiff merges all shards.
# Inputs: SNAP_SSH_ZEN1, SNAP_RAM_ZEN1, SNAP_SSH_SKYLAKE_SP, SNAP_RAM_SKYLAKE_SP (the driver's peer variables),
# and shard indices as positional arguments (for example: 4 5).
set -u
SRC_H=${SNAP_SSH_ZEN1:?SNAP_SSH_ZEN1 is required}
SRC_RAM=${SNAP_RAM_ZEN1:?SNAP_RAM_ZEN1 is required}
DST_H=${SNAP_SSH_SKYLAKE_SP:?SNAP_SSH_SKYLAKE_SP is required}
DST_RAM=${SNAP_RAM_SKYLAKE_SP:?SNAP_RAM_SKYLAKE_SP is required}

q() { printf "'%s'" "$(printf %s "$1" | sed "s/'/'\\\\''/g")"; }

if [ "$#" -eq 0 ]; then
    echo "cdiff-gather: at least one shard index is required" >&2
    echo "CDIFF-GATHER: RESULT shards=none bad=1"
    exit 1
fi

SRC_DIR=$SRC_RAM/cdiff
DST_DIR=$DST_RAM/cdiff
bad=0
shards=""

for k in "$@"; do
    shards="${shards:+$shards,}$k"
    case $k in
        ''|*[!0-9]*)
            echo "cdiff-gather: invalid shard index: $k" >&2
            bad=$((bad + 1))
            continue
            ;;
    esac
    SD="shard-$k"
    echo "=== cdiff-gather $SD"
    ssh -o BatchMode=yes "$SRC_H" \
        "[ -f $(q "$SRC_DIR/$SD/shard.meta") ] && grep -qx 'done=1' $(q "$SRC_DIR/$SD/shard.meta")" \
        < /dev/null > /dev/null || {
        echo "cdiff-gather: $SD on zen1 is missing or incomplete (no done=1 in shard.meta)" >&2
        bad=$((bad + 1))
        continue
    }
    ssh -o BatchMode=yes "$DST_H" \
        "mkdir -p $(q "$DST_DIR") && chmod 0755 $(q "$DST_DIR") && rm -rf $(q "$DST_DIR/$SD")" \
        < /dev/null || {
        echo "cdiff-gather: failed to prepare $DST_DIR/$SD on skylake-sp" >&2
        bad=$((bad + 1))
        continue
    }
    rc_file=$(mktemp "${TMPDIR:-/tmp}/cdiff-gather.XXXXXX") || {
        echo "cdiff-gather: mktemp failed" >&2
        bad=$((bad + 1))
        continue
    }
    (
        ssh -o BatchMode=yes "$SRC_H" "cd $(q "$SRC_DIR") && tar cf - $(q "$SD")" < /dev/null
        printf '%s\n' "$?" > "$rc_file"
    ) | ssh -o BatchMode=yes "$DST_H" "cd $(q "$DST_DIR") && tar xf -"
    dst_rc=$?
    src_rc=$(cat "$rc_file" 2>/dev/null)
    rm -f "$rc_file"
    if [ "${src_rc:-1}" -ne 0 ] || [ "$dst_rc" -ne 0 ]; then
        echo "cdiff-gather: stream of $SD failed (src_rc=${src_rc:-1} dst_rc=$dst_rc)" >&2
        ssh -o BatchMode=yes "$DST_H" "rm -rf $(q "$DST_DIR/$SD")" < /dev/null > /dev/null 2>&1 || true
        bad=$((bad + 1))
        continue
    fi
    ssh -o BatchMode=yes "$DST_H" \
        "[ -f $(q "$DST_DIR/$SD/shard.meta") ] && grep -qx 'done=1' $(q "$DST_DIR/$SD/shard.meta")" \
        < /dev/null > /dev/null || {
        echo "cdiff-gather: $SD verification failed on skylake-sp (no done=1 in shard.meta)" >&2
        ssh -o BatchMode=yes "$DST_H" "rm -rf $(q "$DST_DIR/$SD")" < /dev/null > /dev/null 2>&1 || true
        bad=$((bad + 1))
        continue
    }
done

echo "CDIFF-GATHER: RESULT shards=$shards bad=$bad"
[ "$bad" -eq 0 ] && exit 0
exit 1
