# LOADER-STACK-DEPTH handoff

Branch `task/loader-stack-depth` (from next `6b761cb1e`). Story: DYN-START-FAULTS E3/F3, the loader's start
touched 5 stack pages. State after leg 3: stack bar met (3 pages), gate and plants green, instruction bar NOT
met (start rows +113..+133; the bash/gawk C +860/+920 was a path-length artifact, see LOADER-STACK-DEPTH-2 below),
no clear fault gain. Do not land; the chain closes.

## Decisions in force

- `link`'s 8 per-object tables live in one scratch-arena range (`Block`, table.rs), room for `FIRST_OBJS` = 8
  objects (edges 16); a table past its room grows on its own in the arena (`Table::grow`, cold).
- Leg 3: `finish`'s 5 tables are `Table<_, FINISH_ROOM>::at_start` (4 objects in its frame, growth into the
  arena); `run_init` is back to its base inline tables. Their arena ranges cost ~285 start instructions and
  bought no stack page (the deep pages were `link`'s). `finish` frame 4208 B (base 5152), `link` 3456 (base 9184).
- The const docs above `link` were moved so `link`'s doc comment is its own again (leg 2 had split it).

## Measured (mei; release products `NIJI_FULL_PROFILE=1 cargo xtask so`; scripts in mei:~/work/LOADER-STACK-DEPTH)

Head h8 = c5408a5a6 (job `loader-stack-depth-counts-8`; the final head, same content, `loader-stack-depth-counts-11`: same counts within 30):

| row (median of 5) | base | h8 |
|---|---|---|
| stack pages (ls/sed/bash/gawk) | 5 | 3 |
| instr ls en / C | 341541 / 251763 | 341659 / 251878 |
| instr sed en / C | 422495 / 330152 | 422620 / 330278 |
| instr bash en / C | 504109 / 418241 | 504243 / 419100 |
| instr gawk en / C | 718287 / 594152 | 718360 / 595073 |
| faults ls, sed, bash, gawk en | 100, 101, 124, 146 | 100, 100, 122, 147 |
| faults ls, sed, bash, gawk C | 79, 80, 104, 122 | 80, 80, 102, 123 |

Fault pages, ls en (perf record, ASLR off): base 95, h8 94. The 2 stack pages are gone, but a loader .data/.bss
page that the kernel writes (fault IP in the kernel) now sits on a page of its own: the layout shift that came
with the smaller code gives one back. So the premise's +3..+5 shows as about -1 here.

h9 experiment (FIRST_OBJS 4, not kept): same instructions as h8 within 5, faults within +-2: the bash/gawk C delta
does not depend on arena use. Not kept: programs with 5-8 objects would grow every link table.

## The unexplained bash/gawk C delta (+860 bash, +920 gawk), facts (do not redo)

- Not lazy binding (`LD_BIND_NOW=1`: same delta). Not a stack-offset effect (env padding 0..264 B: constant
  845..879). No system call differs (strace identical). Not arena size (h9).
- Depends on the locale env: X=1, LANG=C, LC_ALL=C, LANG=C.UTF-8, LC_CTYPE=C.UTF-8 all +840..862; LANG=en_US.UTF-8
  +92, LANG=en_US (not installed) +122. ls and sed show no such delta in C. So it is the path where LANG resolves
  to C/POSIX (gettext's untranslated path?) in bash and gawk.
- Tools that do NOT work on mei for this: gdb single-step of full bash (step.py) ran > 36 min unfinished;
  perf sampling of instructions:u yields about 7 samples per run (throttled) at any period.

## Next (exact step)

1. Attribute the C delta: gdb breakpoint at bash's entry, then single-step only from there with step.py in a
   job (or bisect with breakpoints counting calls into ld.so exports: dlsym, dlopen, dl_iterate_phdr, dladdr,
   __tls_get_addr). Compare base vs head per symbol (symbolize.py).
2. Owner/coordinator: the stack-page gain is real (5 -> 3) but nets about -1 fault; decide whether that is worth
   +100 start instructions per process before more legs (see the hand-back).

## LOADER-STACK-DEPTH-2 (branch task/loader-stack-depth-2, no code change): DO NOT LAND, the chain closes

Coordinator rule (#12712): attribute the bash/gawk C-locale +860/+920; land only if every instruction row is at or
under next. Clippy and `cargo xtask static` on the inherited head 95272bd68: clean (shiki, role sh4).

The +860/+920 is a measurement artifact, not the branch. LOADER-STACK-DEPTH's counts.sh ran base from
`.../bin-base/<prog>` (48 bytes) and the head from `.../bin-h11/<prog>` (47 bytes): argv[0] and AT_EXECFN differed by
one byte, and bash and gawk in the C locale have a ~750-instruction step at a path length, in the merge base too.
- mei, the predecessor's products and condition (ASLR on, X=1, median of 5), each set run from both lengths:
  bash C base 418900 at 47 / 418152 at 48, head 419011 / 418275; gawk C base 594827 / 594096, head 594990 / 594222.
  So base vs head at equal length: +111..+163; the rest is the path step, in the base.
- shiki (job `loader-stack-depth-2-counts-1`, scripts in shiki:~/work/LOADER-STACK-DEPTH-2): bash C with argv[0]
  49..68 bytes, base and head at equal length: head - base = +128 at every length; both step +749 at 63 -> 64.
  The step is in the program's part: the start-only copy (entry patched to exit) moves +16 there.

The branch's real cost (shiki, ASLR off, min of 5, the same products; whole run = start-only delta, so all of it is in
the start): ls en/C +118/+118, sed +133/+133, bash +115/+115, gawk +113/+113 instructions over the merge base.
With the stack gain netting about -1 fault per start (above), the rule says do not land: every row is above.

callgrind (coordinator note: valgrind now on mei; job `loader-stack-depth-2-callgrind-1` on mei, scripts cg.sh and
cgdiff.py in mei:~/work/LOADER-STACK-DEPTH-2; X=1, equal paths; valgrind's own CPU view, so totals differ from perf):
- branch vs base, all in ld-linux-x86-64.so.2: bash C +198, gawk C +208 = `link` +113/+132, `link::{closure#1}`
  -52/-104, `Table<Scope, 0>::grow` +69 (a room-0 table: every program takes the cold grow) with memmove +63 and
  move_sse2 +21/+79, memset -42, `run_init` +30/+39, `finish` -5/-30. No libc.so.6 or program function moves.
- the path step (base alone, argv[0] 47 vs 48 bytes): +734, libc.so.6 +766, all heap slow path: `Heap::refill` +337,
  `make_current` +124, `alloc_slow` +104, `place_bits` +88, `shard` +46 (one more refill at that length).

Not done, not to redo: the branch was not rebased on current next (40 commits on); the delta lives in the start
this branch changes and was measured against its merge base. The ~750-instruction path-length step (bash/gawk, C
locale, in the program's part) is one extra heap refill (callgrind above); why that length takes one more refill is
not traced: a candidate for a heap story if wanted (glibc not probed).
Start-up comparisons should use execcount --pair (it normalises argv[0] and AT_EXECFN), never per-tag paths.
