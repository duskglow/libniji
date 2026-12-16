#!/bin/sh
# Who maps each anonymous region at libniji start (stack of each mmap; libniji code only).
set -u
P=$HOME/w/s3/target/niji
cd "$HOME/work/MEM-FOOTPRINT-PLAN" || exit 1
strace -e trace=mmap,munmap,mremap,madvise,brk -k -o owners_sleep.txt $P/ld-linux-x86-64.so.2 --library-path $P /usr/bin/true
grep -v -E '^ > .*(unexpected_backtracing_error|0x[0-9a-f]+\]$)' owners_sleep.txt | grep -E '^[0-9]|^ > ' | awk '/^[0-9]/{print; n=0; next} {n++; if (n<=7) print}' | cut -c1-170
echo "=== glibc sleep mappings (black-box: syscalls only, no stacks)"
strace -e trace=mmap,munmap,brk,madvise /usr/bin/true 2>&1 | grep -v -E 'PROT_READ\|PROT_EXEC|MAP_DENYWRITE' | cut -c1-150
