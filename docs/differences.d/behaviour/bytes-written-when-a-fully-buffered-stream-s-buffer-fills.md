---
order: 310
---
area: Bytes written when a fully buffered stream's buffer fills
libniji: Buffers from the first write; a full buffer writes 56 of 64 bytes and keeps an 8-byte tail (64-byte `setvbuf` buffer).
glibc: Writes the first `fputs`/`fwrite`/`fprintf` on a fresh stream straight to the descriptor, then writes a full buffer whole (black-box probe STDIO-FLUSH-56).
decision: Within §12.1 s12_1_g_1 (output reaches the file when the buffer fills); owner-accepted 2026-10-11, flag registered as COMPAT-6
clauses: none
