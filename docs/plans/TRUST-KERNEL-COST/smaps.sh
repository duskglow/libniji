#!/bin/bash
# usage: smaps.sh <combo>... : per-mapping Rss / Private_Dirty at exit of the plain start (diagnostic, not a count)
W=~/work/TKCB
for c in "$@"; do
  L=$W/c/$c; O=$W/p/$c-smaps; mkdir -p $O
  printf '#include <stdio.h>\n#include <fcntl.h>\n#include <unistd.h>\nint main(void) { char b[65536]; puts("hi"); fflush(stdout); int fd = open("/proc/self/smaps", O_RDONLY); long n; while ((n = read(fd, b, sizeof b)) > 0) write(1, b, n); return 0; }\n' > $O/a.c
  cc -O1 -fno-builtin -fno-stack-protector -fcf-protection=none -nostdlib -fPIE -pie -Wl,--no-as-needed -Wl,-rpath,$L \
    -Wl,--dynamic-linker=$L/ld-linux-x86-64.so.2 $W/crt/niji-crt1.o $O/a.c -o $O/a $L/libc.so.6 $L/ld-linux-x86-64.so.2 -lgcc || exit 1
  env LD_LIBRARY_PATH=$L $O/a > $O/smaps.txt
  echo "== $c"
  awk '/^[0-9a-f]+-[0-9a-f]+ /{split($1,a,"-"); name=$6; perm=$2; sz=(strtonum("0x" a[2])-strtonum("0x" a[1]))/1024}
       /^Rss:/{rss=$2} /^Private_Dirty:/{pd=$2}
       /^VmFlags/{sub(".*/","",name); printf "%-26s %s %7dK rss=%5dK dirty=%4dK\n", name, perm, sz, rss, pd; T+=rss; D+=pd; N++}
       END{printf "total vmas=%d rss=%dK dirty=%dK\n", N, T, D}' $O/smaps.txt
done
