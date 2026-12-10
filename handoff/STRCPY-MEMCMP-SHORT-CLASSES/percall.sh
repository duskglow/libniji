#!/bin/bash
# Per-call counts of the story's rows on this host: strcpy family and memcmp head-differs.
# usage: percall.sh [extra wl_percall args...]
set -u
cd ~/w/s1 || exit 2
rc=0
for spec in strcpy memcmp_bands memcmp_eq32; do
  echo "=== spec $spec"
  bash validation/wl_percall.sh --spec validation/percall/$spec.c "$@" . || rc=$?
done
exit $rc
