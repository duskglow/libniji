# ld.so text segment extended to the rodata start (0x81000 = 0x1000 + 0x80000): no free gap inside the interpreter
W=~/work/TKCB
mkdir -p $W/c/LbPCb $W/c/LhPChP
cp $W/c/LbCb/* $W/c/LbPCb/; cp $W/c/LhChP/* $W/c/LhPChP/
python3 -I $W/phpatch.py $W/c/LbPCb/ld-linux-x86-64.so.2 0x80000
python3 -I $W/phpatch.py $W/c/LhPChP/ld-linux-x86-64.so.2 0x80000
for c in LbPCb LhPChP; do
  L=$W/c/$c; O=$W/p/$c-smaps; mkdir -p $O; cp $W/p/LbCb-smaps/a.c $O/
  cc -O1 -fno-builtin -fno-stack-protector -fcf-protection=none -nostdlib -fPIE -pie -Wl,--no-as-needed -Wl,-rpath,$L \
    -Wl,--dynamic-linker=$L/ld-linux-x86-64.so.2 $W/crt/niji-crt1.o $O/a.c -o $O/a $L/libc.so.6 $L/ld-linux-x86-64.so.2 -lgcc || exit 1
  setarch x86_64 -R env LD_LIBRARY_PATH=$L $O/a > $O/smapsR.txt
  awk '/^[0-9a-f]+-[0-9a-f]+ /{split($1,a,"-"); name=$6; sub(".*/","",name); perm=$2; lo=a[1]; hi=a[2]}
       /^Rss:/{rss=$2} /^VmFlags/{printf "%s-%s %s %-22s rss=%dK\n", substr(lo,7), substr(hi,7), perm, name, rss; N++; T+=rss}
       END{printf "total vmas=%d rss=%dK\n", N, T}' $O/smapsR.txt > $O/vmas.txt
  echo "$c: $(tail -1 $O/vmas.txt)"
done
diff $W/p/LbPCb-smaps/vmas.txt $W/p/LhPChP-smaps/vmas.txt
diff $W/p/LbCb-smaps/vmas.txt $W/p/LbPCb-smaps/vmas.txt
