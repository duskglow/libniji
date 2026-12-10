# LIBC-DATA-STARTUP-PAGES: the relocated writable objects of libc.so.6 on fewer pages at start-up

Id: LIBC-DATA-STARTUP-PAGES
Kind: code
Priority: 70
Size: S
Host: -
Stacks-on: next
Model: opus
Effort: high
BUDGET: 120 tool calls / 200k

Premise: goal P2, start-up first, paid by every dynamic program start. The dynamic per-start fault excess against
glibc is +26..+42 faults (nightly 12-10 02:30Z, next 611a2680a, keke; not re-measured on current next: handoff/perf-gaps-1210/README.md). DYN-START-FAULTS-REST's next step 3 estimated about -3 faults per start from
putting libc's relocated writable objects together (next to RELRO or in one section) instead of spread over
`.data`; it was not done. It is layout work (xtask so.rs `move_startup_state`, D-X.64), separate from the loader
cuts (DYN-START-FAULTS-LOADER), so the two can run in parallel without touching the same files.

## The change
1. Map which libc.so.6 writable pages a dynamic `ls --version` and `bash --version` touch at start (perf record of
   page faults, offsets mapped to sections and symbols), and which of those pages are touched only by relocation.
2. Group the relocated writable objects so they share pages (the existing startup-state move is the model); keep
   the `hot_text_products` / STARTUP-DATA-WINDOWS bounds and tighten each to its measured value.

Decision rule: keep the layout change if ls, bash and printf each lose >= 2 faults per start (median of 11, ASLR
off) and no start-up instruction row rises by more than 0.1%; otherwise record the page map as the finding and stop.
Bar: 0 regression on every start-up row (empty main, clock_gettime, 3 libs, the 18 `--version` programs) in
instructions and faults; the per-gate dynamic workload count green; static libc.a unaffected (show its rows).

**JOBS:** gate, plants, counts.
