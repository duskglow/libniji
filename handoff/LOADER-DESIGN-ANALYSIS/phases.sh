#!/bin/sh
# Per-start instructions of libniji's loader by phase, from the measurement job's profiles
# (perf record -e instructions:u -c 2003). Usage: phases.sh LABEL REPS
W=$HOME/work/LOADER-DESIGN-ANALYSIS
d=$W/$1.data
reps=$2
perf report -q -n -i "$d" --comm ld-linux-x86-64 --sort dso,sym --stdio -t '|' 2>/dev/null | awk -F'|' -v reps="$reps" '
function cat(dso, s) {
  if (dso !~ /ld-linux/) return "z:" dso;
  if (s ~ /symbol_count|versym_versions|Verdefs|Verneeds|Vernaux|Verdaux|has_hashed|def_name|check_versions|Object5build|check_verdefs|check_verneeds|bucket|quick_valid|7validate/) return "validate+versions";
  if (s ~ /pass1|quick_target|fill_wants|hashed_string|lookup|7symbols|quick_lookup|resolve|candidates|string_is|reloc3one|value_of|VersionMemo|reference_want|memo_|canonical|unique/) return "bind";
  if (s ~ /relative|relr|add_bias|reloc3put|Loads/) return "relative";
  if (s ~ /once|check_table|image_span|bytes_from|image_tables|image_spans|Elf7dynamic|bytes_at|Tags4scan|Elf4find|6hashes|Elf5parse|program_headers|check_string|needed|Elf8|3Elf|7Dynamic/) return "elf-parse+checks";
  if (s ~ /map|search|open_|read_headers|candidate|cache|view|5image/) return "map+search";
  if (s ~ /tls|Tls|TLS|rseq/) return "tls";
  if (s ~ /init|initfini|fini|hooks/) return "init";
  if (s ~ /fill_|move|memmove|memcpy|memset|copy/) return "mem-fill/copy";
  if (s ~ /bootstrap|relocate_self/) return "self-relocation";
  if (s ~ /link4link|rendezvous|debug|link/) return "link-orchestration";
  if (s ~ /env|tunable|auxv|ld_start|entry|start/) return "env+entry";
  if (s ~ /dlopen|dlsym|adopt|start_object|start_scope|Loader|loader|readers|index/) return "dl-state";
  return "other";
}
{ n=$2+0; dso=$3; s=$4; c=cat(dso, s); t[c]+=n; all+=n }
END { for (c in t) printf "%-20s %9.0f\n", c, t[c]*2003/reps; printf "%-20s %9.0f\n", "TOTAL(comm)", all*2003/reps }' | sort -k2 -nr
