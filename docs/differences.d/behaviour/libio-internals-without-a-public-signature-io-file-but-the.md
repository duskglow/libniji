---
order: 270
---
area: libio internals without a public signature: `_IO_file_*` (but the jump table), `_IO_wfile_*`, `_IO_str_*`, `_IO_default_*`, `_IO_wdefault_*`, the markers and backup areas, `_IO_init`, `_IO_link_in`/`_IO_un_link`, `_IO_setb`/`_IO_wsetb`, `_IO_doallocbuf`/`_IO_wdoallocbuf`, `_IO_do_write`/`_IO_wdo_write`, `_IO_switch_to_*`, `_IO_adjust_column`/`_IO_adjust_wcolumn`, `_IO_proc_open`/`_IO_proc_close` (71 names)
libniji: Exported (so programs that name them link and load) as fixed-failure stubs: each returns `-1` (`EOF`/`WEOF`/`-1`: overflow, underflow, pushback, sync, write-out, close, seek, read, write, stat, allocation, mode switch) or `0` (`NULL`, a zero count, or nothing), reads and writes nothing through its arguments and leaves `errno` alone. Why: their parameter lists exist only in the reference's internal headers, which the clean room forbids, and no public document gives them; a stub that touches no argument cannot corrupt a caller whose signature it does not know. Gain (correctness, security): no guessed signature, no write through a misread argument.
glibc: Working stream internals that operate on its own `FILE`/`_IO_strfile` layout.
decision: D-12.15, R15-7, ruling #1064 (IO-VTABLES-2)
clauses: `s12_13_c_0`, `sym__IO_file_init`, `sym__IO_proc_open`
