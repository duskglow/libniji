#!/bin/bash
# usage: cache.sh <rounds> <combo>...: a start that reads ld.so.cache. No LD_LIBRARY_PATH, no rpath: in `unshare -r -m`
# (as the trust tests do) the combo libc.so.6 is copied to <prefix>/<libdir> (/lib, via an overlay on /usr/lib) and a
# cache built by the product ldconfig at <prefix>/etc/ld.so.cache; libtk.so.1 is found only through the cache.
# perf stat -r 50, rounds interleaved.
W=~/work/TKCB; rounds=$1; shift
K=$W/tk; mkdir -p $K/lib $K/out
printf 'int tk(void) { return 1; }\n' > $K/tk.c
cc -O1 -fPIC -shared -nostdlib -Wl,-soname,libtk.so.1 $K/tk.c -o $K/lib/libtk.so.1 || exit 1
ln -sf libtk.so.1 $K/lib/libtk.so
echo "$K/lib" > $K/ld.so.conf
~/work/LOADER-FILES-TRUST-4/head/target/niji/ldconfig -X -f $K/ld.so.conf -C $K/ld.so.cache || exit 1
chmod 0644 $K/ld.so.cache
for c in "$@"; do
  L=$W/c/$c; O=$W/p/$c-cache; mkdir -p $O
  printf '#include <stdio.h>\nint tk(void);\nint main(void) { puts(tk() ? "hi" : "no"); return 0; }\n' > $O/a.c
  cc -O1 -fno-builtin -fno-stack-protector -fcf-protection=none -nostdlib -fPIE -pie -Wl,--no-as-needed \
    -Wl,--dynamic-linker=$L/ld-linux-x86-64.so.2 $W/crt/niji-crt1.o $O/a.c -o $O/a $L/libc.so.6 -L$K/lib -ltk -Wl,--as-needed $L/ld-linux-x86-64.so.2 -lgcc || exit 1
done
PERF=/usr/lib/linux-tools/$(uname -r)/perf
rm -f $K/out/*
unshare -r -m sh -c '
  K=$1; W=$2; rounds=$3; PERF=$4; shift 4
  rm -rf $K/up $K/wk; mkdir -p $K/up $K/wk
  mount -t overlay overlay -o lowerdir=/usr/lib,upperdir=$K/up,workdir=$K/wk /usr/lib || exit 1
  mount --bind $K/ld.so.cache /etc/ld.so.cache || exit 1
  for round in $(seq 1 $rounds); do
    for c in "$@"; do
      cp $W/c/$c/libc.so.6 /usr/lib/libc.so.6 || exit 1
      if [ $round = 1 ]; then $W/p/$c-cache/a > $K/out/$c.run 2>&1; fi
      $PERF stat -x, -o $K/out/$c.r$round -e instructions:u,instructions:k,page-faults -r 50 $W/p/$c-cache/a > /dev/null
    done
  done' sh $K $W $rounds $PERF "$@"
for c in "$@"; do grep -q '^hi$' $K/out/$c.run || { echo "$c: does not run: $(head -c 300 $K/out/$c.run)"; exit 1; }; done
for round in $(seq 1 $rounds); do for c in "$@"; do
  printf '%s r%s ' $c $round; grep instructions\\\|page-faults $K/out/$c.r$round | cut -d, -f1,3 | tr '\n' ' '; echo
done; done
