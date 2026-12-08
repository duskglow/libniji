#!/bin/sh
# tools/deb/loader-prefix.sh LOADER: exit 0 when the dynamic loader LOADER was built with prefix / , else print why and
# exit 1. No spec clause: release packaging (check-system.sh section 2; plan/system-libc.md section 3.1).
#
# A sysroot build (the coexist flavour, prefix /usr/lib/niji) names its own library directories and cache under
# /usr/lib/niji. The compiler does not always keep that prefix as one string: it may build it from overlapping 8-byte
# immediates ("/usr/lib" and "lib/niji"), so the needle is "lib/niji", which every such form holds. One exception: the
# vendor directory of COMPAT-19's executable-stack allowlist, /usr/lib/niji/execstack.d, is the same fixed path in
# every flavour (D-27.102, crates/ld/src/exec_list.rs VENDOR_DIR) and the refusal message names it. Every occurrence of
# lib/niji must lie inside exactly that string; one that does not fails.
set -u
L=${1:?usage: loader-prefix.sh LOADER}
[ -f "$L" ] || { echo "loader-prefix: $L: no such file"; exit 2; }
all=$(LC_ALL=C grep -a -o 'lib/niji' "$L" | wc -l)
vendor=$(LC_ALL=C grep -a -o '/usr/lib/niji/execstack\.d' "$L" | wc -l)
if [ "$all" -gt "$vendor" ]; then
    echo "the loader was built with the sysroot prefix /usr/lib/niji, not / ($((all - vendor)) of $all occurrences of lib/niji are not in /usr/lib/niji/execstack.d)"
    exit 1
fi
exit 0
