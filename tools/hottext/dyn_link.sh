#!/bin/sh
# The one link of a dynamic probe program of the products (D-X.1005):
# usage: dyn_link.sh <products dir> <interpreter> <libc.so.6> <out> <source> [<input or link argument>...]
#   <products dir> holds niji-crt1.o and libc_nonshared.a; <interpreter> is both the program's PT_INTERP and a
#   link input. The compiler's own start and end files of a position-independent program are linked
#   (crtbeginS.o, crtendS.o: `__dso_handle`, which atexit in libc_nonshared.a names, and the destructor that calls
#   __cxa_finalize at exit). crates/products/tests/image/hot_text_products.rs links every dynamic program it
#   counts with it, and tools/hottext/ldso_trace.sh links the program it traces for libc.so.6 with it, so the
#   trace runs exactly the program the start-up rows measure, through its exit.
#   The extra arguments follow <source> (shared objects the program needs, a run path).
set -eu
[ $# -ge 5 ] || { echo "dyn_link.sh: usage: dyn_link.sh <products dir> <interpreter> <libc.so.6> <out> <source> [<arg>...]" >&2; exit 2; }
P=$1 interp=$2 libc=$3 out=$4 src=$5
shift 5
cc=${CC:-cc}
begin=$("$cc" -print-file-name=crtbeginS.o)
end=$("$cc" -print-file-name=crtendS.o)
for f in "$P/niji-crt1.o" "$P/libc_nonshared.a" "$interp" "$libc" "$src" "$begin" "$end"; do
    [ -f "$f" ] || { echo "dyn_link.sh: $f missing" >&2; exit 1; }
done
exec "$cc" -std=gnu17 -O1 -nostdlib -fno-builtin -fPIE -pie -Wl,--dynamic-linker="$interp" \
    "$P/niji-crt1.o" "$begin" "$src" "$@" "$P/libc_nonshared.a" "$libc" "$interp" -lgcc "$end" -o "$out"
