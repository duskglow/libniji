---
order: 1740
---
area: `fflush` on a seekable input stream after `ungetc` of a different byte (gnulib's configure check "fflush works on input streams")
libniji: Drops the pushback and sets the descriptor's offset to the stream's position, as POSIX `fflush` says: the next `fgetc` returns the byte at that position (probe `validation/probes/fflush_ungetc.c`: offset 6, next `g`). The check passes, so coreutils and findutils keep libniji's `fflush`, `fclose`, `fopen`, `fseek` and `fseeko`. Gain: correctness.
glibc: Drops the pushback but leaves the descriptor at the end of its read-ahead and goes on one byte further (offset 25, next `h`). The check fails, and gnulib replaces those five functions in every package that uses its `fflush` module.
decision: POSIX `fflush`; recorded by LG-0e (`validation/results/lg0e/`)
clauses: `s12_4_c_3`
