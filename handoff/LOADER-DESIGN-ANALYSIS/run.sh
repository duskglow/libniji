#!/bin/sh
# LOADER-DESIGN-ANALYSIS measurements (research job; no product change).
# Counts: perf stat instructions:u and page-faults, 7 runs each (mean and spread as perf prints them).
# Profiles: libniji's loader by function (its own code); the reference only by file (black box).
set -u
W=$HOME/work/LOADER-DESIGN-ANALYSIS
N=$HOME/w/s1/target/niji
cd "$W" || exit 1
STOCK=/lib64/ld-linux-x86-64.so.2
NLD=$N/ld-linux-x86-64.so.2
[ -x "$NLD" ] || { echo "no libniji loader in $N"; ls "$N"; exit 1; }
echo "== head"; git -C "$HOME/w/s1" log --oneline -1
gcc -O2 -o dlprobe dlprobe.c || exit 1
VIM=$(readlink -f /usr/bin/vim)

# The dlopen list: candidates that load under both loaders, in this order.
LIBS=""
for c in libz.so.1 libbz2.so.1.0 liblzma.so.5 libzstd.so.1 libexpat.so.1 libffi.so.8 libgmp.so.10 \
         libpcre2-8.so.0 libcap.so.2 libattr.so.1 libacl.so.1 libuuid.so.1 libblkid.so.1 libmd.so.0 \
         libbsd.so.0 libjson-c.so.5 libyaml-0.so.2 liblz4.so.1 libtinfo.so.6 libncursesw.so.6 \
         libreadline.so.8 libsqlite3.so.0 libmpfr.so.6 libmpc.so.3 libgdbm.so.6 libedit.so.2 \
         libxxhash.so.0 libpopt.so.0 libcrypt.so.1 libkeyutils.so.1 libcom_err.so.2 libe2p.so.2 \
         libext2fs.so.2 libsmartcols.so.1 libmount.so.1 libselinux.so.1 libsepol.so.2 libaudit.so.1 \
         libcap-ng.so.0 libgpg-error.so.0 libgcrypt.so.20 libnettle.so.8 libhogweed.so.6 libtasn1.so.6 \
         libunistring.so.5 libidn2.so.0 libp11-kit.so.0 libgnutls.so.30 libssl.so.3 libcrypto.so.3 \
         libstdc++.so.6 libm.so.6; do
  if env -i "$STOCK" ./dlprobe open $c >/dev/null 2>&1 && env -i "$NLD" --library-path "$N" ./dlprobe open $c >/dev/null 2>&1; then
    LIBS="$LIBS $c"
  fi
done
NL=$(echo $LIBS | wc -w)
echo "== dlopen list ($NL): $LIBS"
first() { echo $LIBS | tr ' ' '\n' | head -n "$1" | tr '\n' ' '; }

stat1() {
  label=$1; shift
  perf stat -x, -r 7 -o "$W/stat.csv" -e instructions:u,page-faults -- "$@" >/dev/null 2>"$W/stat.err"
  rc=$?
  printf '%-34s rc=%s ' "$label" "$rc"
  grep -v '^#' "$W/stat.csv" | grep -v '^$' | awk -F, '{printf "%s=%s(+-%s) ", $3, $1, $4}'
  echo
}

three() {
  label=$1; shift
  stat1 "$label stock-lazy" env -i LC_ALL=C HOME=/tmp "$STOCK" "$@"
  stat1 "$label stock-now" env -i LC_ALL=C HOME=/tmp LD_BIND_NOW=1 "$STOCK" "$@"
  stat1 "$label libniji" env -i LC_ALL=C HOME=/tmp "$NLD" --library-path "$N" "$@"
}

echo "== counts"
three "probe-none" ./dlprobe none
three "probe-sym" ./dlprobe sym
three "probe-sym2" ./dlprobe sym2
three "probe-locale" ./dlprobe locale
three "ls-version" /usr/bin/ls --version
three "vim-version" "$VIM" --version
three "python3-pass" /usr/bin/python3 -I -S -c pass
three "python3-imports" /usr/bin/python3 -I -c "import _ctypes, _decimal, _sqlite3, _ssl, _hashlib, _bz2, _lzma, _json, _csv, _struct, array, select, mmap"
for k in 1 8 16 32 $NL; do
  [ "$k" -le "$NL" ] || continue
  three "dlopen-$k" ./dlprobe open $(first $k)
done

echo "== kernel-started probe (PT_INTERP is libniji's ld.so) against explicit ld.so invocation"
gcc -O2 -o dlprobe-n dlprobe.c -Wl,--dynamic-linker="$NLD" -Wl,-rpath,"$N" || exit 1
stat1 "probe-none native-interp" env -i LC_ALL=C HOME=/tmp ./dlprobe-n none
stat1 "probe-none explicit" env -i LC_ALL=C HOME=/tmp "$NLD" --library-path "$N" ./dlprobe none
stat1 "probe-sym native-interp" env -i LC_ALL=C HOME=/tmp ./dlprobe-n sym
stat1 "probe-locale native-interp" env -i LC_ALL=C HOME=/tmp ./dlprobe-n locale

echo "== symbolic references over each closure: total, distinct per object (summed), distinct name@version over all objects"
for p in /usr/bin/ls "$VIM" /usr/bin/python3; do
  objs="$p $(ldd "$p" | awk '/=>/ && $3 ~ /^\// {print $3} $1 ~ /^\// {print $1}')"
  for f in $objs; do
    readelf -W -r "$f" 2>/dev/null | awk -v f="$f" '$3 ~ /^R_X86_64/ && $3 != "R_X86_64_RELATIVE" && $3 != "R_X86_64_IRELATIVE" && NF >= 5 {print f, $5}'
  done | awk -v p="$p" '{t++; if (!(($1 SUBSEP $2) in po)) {po[$1 SUBSEP $2]=1; d++} if (!($2 in g)) {g[$2]=1; gd++}} END {print p, "objects-closure", "total", t, "per-object-distinct", d, "global-distinct", gd}'
  echo "   objects: $(echo $objs | wc -w)"
done

echo "== reference LD_DEBUG=statistics (documented in ld.so(8))"
for p in "./dlprobe none" "/usr/bin/ls --version" "$VIM --version" "/usr/bin/python3 -I -S -c pass"; do
  echo "-- $p"
  env -i LC_ALL=C HOME=/tmp LD_DEBUG=statistics "$STOCK" $p 2>&1 >/dev/null | grep -iE 'relocation|cache|objects' | sed 's/^ *[0-9]*: *//'
done

prof() {
  label=$1; reps=$2; shift 2
  perf record -q -e instructions:u -c 2003 -o "$W/$label.data" -- sh -c "i=0; while [ \$i -lt $reps ]; do \"\$@\" >/dev/null 2>&1; i=\$((i+1)); done" sh env -i LC_ALL=C HOME=/tmp "$NLD" --library-path "$N" "$@" 2>/dev/null
  echo "-- $label by object (libniji)"
  perf report -q -i "$W/$label.data" --comm ld-linux-x86-64 --sort dso --stdio 2>/dev/null | grep -v '^$' | head -8
  echo "-- $label by function (libniji ld.so and libc.so.6 only)"
  perf report -q -i "$W/$label.data" --comm ld-linux-x86-64 --sort dso,sym --stdio 2>/dev/null | grep -E 'ld-linux|libc\.so' | head -45
  perf record -q -e instructions:u -c 2003 -o "$W/$label-ref.data" -- sh -c "i=0; while [ \$i -lt $reps ]; do \"\$@\" >/dev/null 2>&1; i=\$((i+1)); done" sh env -i LC_ALL=C HOME=/tmp "$STOCK" "$@" 2>/dev/null
  echo "-- $label by object (reference, file only)"
  perf report -q -i "$W/$label-ref.data" --sort comm,dso --stdio 2>/dev/null | grep -v '^$' | grep -vE '^ *[0-9.]+% +(sh|env) ' | head -8
}

faults() {
  label=$1; shift
  perf record -q -e page-faults -c 1 -o "$W/$label-pf.data" -- sh -c 'i=0; while [ $i -lt 10 ]; do "$@" >/dev/null 2>&1; i=$((i+1)); done' sh env -i LC_ALL=C HOME=/tmp "$NLD" --library-path "$N" "$@" 2>/dev/null
  echo "-- $label faults by toucher (libniji, 10 runs)"
  perf report -q -i "$W/$label-pf.data" --comm ld-linux-x86-64 --sort dso,sym --stdio 2>/dev/null | grep -v '^$' | head -30
}

echo "== profiles"
prof probe-none 400 ./dlprobe none
prof probe-locale 200 ./dlprobe locale
prof ls-version 200 /usr/bin/ls --version
prof vim-version 40 "$VIM" --version
prof dlopen-all 20 ./dlprobe open $LIBS
echo "== fault profiles"
faults probe-none ./dlprobe none
faults ls-version /usr/bin/ls --version
faults vim-version "$VIM" --version

echo "== static tables (counts only)"
for f in "$N/libc.so.6" "$NLD" /lib/x86_64-linux-gnu/libc.so.6; do
  echo "-- $f"
  echo "dynsyms $(readelf -W --dyn-syms "$f" | grep -cE '^ +[0-9]+:')"
  echo "defined-exports $(readelf -W --dyn-syms "$f" | awk '$7!="UND" && ($5=="GLOBAL"||$5=="WEAK"||$5=="UNIQUE")' | grep -cE '^ +[0-9]+:')"
  readelf -W -d "$f" | grep -E 'RELACOUNT|RELASZ|PLTRELSZ|RELRSZ|VERDEFNUM|VERNEEDNUM|FLAGS|GNU_HASH|BIND_NOW'
  echo "reloc types:"; readelf -W -r "$f" | awk 'NF>=3 && $3 ~ /^R_X86_64/ {print $3}' | sort | uniq -c
  echo "gnu hash:"; readelf -W -I "$f" 2>/dev/null | grep -E 'Histogram|buckets' | head -3
done
for p in /usr/bin/ls "$VIM" ./dlprobe; do
  echo "-- $p: symbolic RELA, JUMP_SLOT, distinct symbols named"
  readelf -W -r "$p" | awk '$3 ~ /^R_X86_64/ && $3 != "R_X86_64_RELATIVE" && $3 != "R_X86_64_IRELATIVE" {n++; if ($3=="R_X86_64_JUMP_SLOT") j++; s[$5]=1} END {print n+0, j+0, length(s)}'
done
echo "== done"
