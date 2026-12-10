# DYN-START-FAULTS-LOADER: fewer page faults in every dynamic program start (loader tables, search path, stacks)

Id: DYN-START-FAULTS-LOADER
Kind: code
Priority: 75
Size: M
Host: -
Stacks-on: next
Model: opus
Effort: high
BUDGET: 150 tool calls / 260k

Premise: goal P2, start-up first. Every dynamically linked program pays it on every start. Nightly static-vs-dynamic
sweep, 12-10 02:30Z, next 611a2680a, keke (Zen 1), `<prog> --version` median of 3: libniji dynamic takes 99-153 page
faults per start against glibc's 72-111, +26..+42 per start (bash 131/100, ls 104/77, gzip 92/75, gawk 153/111,
printf 99/72). That is why 21 of 30 dynamic workload rows are over 1.10x in page faults (release rule: none over
1.10x). A re-measure on current next e0ec02283 was attempted (PERF-GAPS-1210, shiki) and is INVALID for dynamic rows (the libniji loader did not run; handoff/perf-gaps-1210/README.md): re-measure first on keke or mei with `validation/wl_kits.sh`, since LD-ELF-VIEW-ONCE-2 (landed 15:56Z) is not in the nightly.

## The change
1. Start from DYN-START-FAULTS-REST's "Next steps" (handoff/DYN-START-FAULTS-REST.md) on the current tree: the
   `finish`/`link` per-start tables (16-entry inline symbol views and `Obj` tables, about 2-4 pages) into the
   LOADER-OBJECT-RECORD arena so only used entries are touched; the bare-name search chain (`search::search` with two
   live `PathBuf`s, `dirs`, `read_cache`); `process::secure`'s read-then-write double fault; the 68 KiB MAP_STACK
   and the 16 KiB scratch mapping joining existing pages.
2. Measure with a bare-name program (`ls`, `bash`, `gawk` repointed at the products: same-length path rewrite as
   DYN-START-FAULTS-REST's meas.sh did on keke), and check first that the libniji loader really runs (PERF-GAPS-1210's
   shiki attempt silently measured the host loader); not the kit's absolute-DT_NEEDED binaries alone.
3. Libc `.data` layout is a separate story (LIBC-DATA-STARTUP-PAGES); do not mix them.

Decision rule: keep each cut that removes >= 1 fault per start on the median of 11 (ASLR off) for ls, bash and
printf, with no instructions:u row up by more than 0.2%; drop any cut that does not.
Bar: 0 regression on every start-up row (empty main, clock_gettime, 3 libs; the 18 `--version` programs) in
instructions and faults; the per-gate dynamic workload count green. Done: the median dynamic fault excess per start
at most +12 against glibc on ls/bash/printf, or a measured account of what remains and why.

**JOBS:** gate, plants, counts.
