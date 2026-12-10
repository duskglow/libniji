# HOT-TRACER-INT3: trace_gdb.py arms its one-shot set as its own int3 bytes, not 8,000 gdb breakpoints

Id: HOT-TRACER-INT3
Kind: code
Priority: 70
Size: M
Host: -
Model: opus
Effort: high
BUDGET: 100 tool calls / 200k
Premise: HOT-TRACER-COST-2 (handoff/hot-tracer-cost.md, shiki jobs hot-tracer-cost-2-counts-2 and
hot-tracer-cost-2-int3-2). One `page_faults true` trace as hot_text_products.rs runs it costs 25.9 G user
instructions and 17.0 CPU-s of gdb. 15.2 s of that (89%) is creating the 8,042 one-shot `gdb.Breakpoint`s, a cost
that grows as about k^2.3 (1,000: 0.13 s; 3,000: 1.4 s; 6,000: 7.8 s). The 97 stops add 1.7 s, also growing with
the breakpoint count. trace-at-build is 236 of 481 s of an uncached `cargo xtask so` (step: so/trace-at-build),
967 G user instructions over 25 traces, paid on every CI train build (the train reads no trace cache). A scratch
prototype (mkint3.py in HOT-TRACER-COST-2's scratch: after `starti`, read each one-shot address's byte, write
`0xcc`; at a non-breakpoint stop with pc-1 armed, write the byte back, pc = pc-1, count; `handle SIGTRAP nopass`; the
per-call entries stay gdb breakpoints) gave byte-identical names and addrs on true/strings/float/mktime/rebind, in
both the test's 1-class form and the build's 4-class form, at 1.13-2.34 G (19-23× fewer). It refuses
HOT_TEXT_REDIRECT, HOT_TEXT_FOLLOW_FORK and HOT_TEXT_LDSO: those are this story's work.

## The change
1. In tools/hottext/trace_gdb.py, replace the TRACE-BP-POOL one-shot breakpoints with tracer-written `int3` bytes
   for every program form:
   * static programs (as the prototype); the interpreter (HOT_TEXT_LDSO: arm after `rebase`, at the `starti` stop it
     already makes);
   * syscall redirection (HOT_TEXT_REDIRECT, catchpoint stops): a system call stop whose pc is an armed address
     needs no special case now (the next resume runs the int3 and counts it). Prove the first-touch order is
     unchanged on the redirected modes (`locale`, `tool` and every build trace, which all run with canon_host.sh's
     redirection);
   * fork-follow (HOT_TEXT_FOLLOW_FORK=child): the child keeps the armed bytes (wanted). The parent, detached at
     the fork, must not run into one: restore its bytes before gdb detaches it (for example at a `catch fork` stop),
     or show why it cannot reach one;
   * threads: in all-stop mode two threads can trap on one address before the first stop is handled. Keep the set
     of addresses ever armed in this run, and rewind every thread that stops with pc-1 in it. A trap at an address
     never armed fails the trace by name (it is the program's own `int3`, or a missed rewind). This replaces the
     one-shot hit-count check.
   * Detect the tracer's own trap by the stop not being a gdb `BreakpointEvent` (gdb reports it as a plain
     `StopEvent`, not a `SignalEvent`: found by probe), and check the byte at pc-1 is `0xcc` before rewinding.
   Keep the header comment true (TRACE-BP-POOL becomes the new mechanism's paragraph, with its numbers).
2. Prove the same traced function set (the rule): byte-identical names and addrs, old tracer against new, on the
   4 modes of hot_text_products.rs (true, locale, tool, fork; HOT_TEXT_CLASSES=host; locale/tool with
   canon_host.sh's redirection, as `startup_text_outside_the_hot_group` runs them) and on every trace of
   trace-at-build: the GENERATED lists and the ldso lists of a NIJI_SO_CACHE=0 build with the new tracer equal
   those of a build of the same tree with the old one (HOTTEXT_GDB can wrap gdb; the lists dir of each build).
   A difference is a defect of the new tracer, never a list to accept.
3. Counts (deterministic): instructions:u of one trace per test mode before/after, and `step: so/trace-at-build`
   with instructions of an uncached build before/after, on one host. Target ≥ 5× on the traces (prototype 19-23×).
4. Plants through `cargo xtask plants` on the tracer: for example arming nothing, no rewind, no restore in the
   fork parent, counting a function twice. The catching command is the products test's trace check and
   regen.sh's own checks (`cargo xtask affected` names them for tools/hottext/).

Not in scope: what is traced (no section or function is dropped; anything that changes the set is a RULING under
GATE-HONEST-METRICS #8133), the test's structure (HOT-TEXT-TRACE-SPLIT is separate).

**Deliverable:** the tracer change with the identity proof (old vs new outputs, every mode above) and the counts.
**JOBS:** gate, plants, counts.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
