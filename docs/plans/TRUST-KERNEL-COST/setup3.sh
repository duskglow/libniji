W=~/work/TKCB; R=~/work/LOADER-FILES-TRUST-4
mkdir -p $W/c/LnCn $W/c/LnCnP
cp $R/nostart/target/niji/ld-linux-x86-64.so.2 $R/nostart/target/niji/libc.so.6 $W/c/LnCn/
cp $W/c/LnCn/* $W/c/LnCnP/
python3 -I $W/phpatch.py $W/c/LnCnP/libc.so.6 0x3cf080
# deterministic layout: ASLR off, VMA list of each start
for c in LbCb LhCh LhChP LnCn LnCnP; do
  L=$W/c/$c; O=$W/p/$c-smaps; mkdir -p $O
  printf '#include <stdio.h>\n#include <fcntl.h>\n#include <unistd.h>\nint main(void) { char b[65536]; puts("hi"); fflush(stdout); int fd = open("/proc/self/smaps", O_RDONLY); long n; while ((n = read(fd, b, sizeof b)) > 0) if (write(1, b, n) < 0) return 1; return 0; }\n' > $O/a.c
  cc -O1 -fno-builtin -fno-stack-protector -fcf-protection=none -nostdlib -fPIE -pie -Wl,--no-as-needed -Wl,-rpath,$L \
    -Wl,--dynamic-linker=$L/ld-linux-x86-64.so.2 $W/crt/niji-crt1.o $O/a.c -o $O/a $L/libc.so.6 $L/ld-linux-x86-64.so.2 -lgcc || exit 1
  setarch x86_64 -R env LD_LIBRARY_PATH=$L $O/a > $O/smapsR.txt
  awk '/^[0-9a-f]+-[0-9a-f]+ /{split($1,a,"-"); name=$6; sub(".*/","",name); perm=$2; lo=a[1]; hi=a[2]}
       /^Rss:/{rss=$2} /^VmFlags/{printf "%s-%s %s %-22s rss=%dK\n", substr(lo,7), substr(hi,7), perm, name, rss; N++; T+=rss}
       END{printf "total vmas=%d rss=%dK\n", N, T}' $O/smapsR.txt > $O/vmas.txt
  echo "$c: $(tail -1 $O/vmas.txt)"
done
