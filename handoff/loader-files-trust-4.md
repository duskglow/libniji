# LOADER-FILES-TRUST-4 (attribution leg), branch task/loader-files-trust-4

Head: unchanged code from LOADER-FILES-TRUST-3 (110a99456); this leg only measured. No code change.

Question: what causes the +20k kernel instructions per plain dynamic start (R2 accepted +720)?

Method (shiki, `perf stat -r 50`, `env LD_LIBRARY_PATH=<products> prog`, 3 rounds interleaved, four product builds by
`cargo xtask so` in separate trees):
- base: merge base 5d20d9f5.
- noop: base + a cold never-taken function (product ld.so/libc.so.6 came out byte-size identical to base, so this is the
  rebuild noise floor, not a layout shift).
- head: this branch.
- nostart: head with entry.rs and image.rs reverted to base (no fstat for lseek, no O_NONBLOCK preload open, no
  atomic stores, no keep_* calls): everything else of the branch stays.

Kernel instructions per start (mean of 3 rounds; user in brackets):
| variant | direct run | under jobrun (label LOADER-FILES-TRUST-4-counts) |
| base    | 1,919,185 (398,013) | 1,945,649 (410,419) |
| noop    | 1,918,513 (398,017) | 1,952,000 (410,430) |
| head    | 1,933,716 (398,254) | 1,962,575 (410,642) |
| nostart | 1,933,469 (398,181) | 1,962,725 (410,558) |
Floor: base vs noop differ by -0.7k (direct) and +6k (under jobrun, whose spread is ~7k); head is +14.5k / +17k over base.

Result: nostart equals head (-0.2k / +0.2k). Removing every start-path change leaves the whole +14.5k, so the start
path (O_NONBLOCK|O_NOCTTY on the preload open, the atomic stores) does not cause it. The measured start does not read
ld.so.cache (LD_LIBRARY_PATH finds libc.so.6, and the cache is read only when a search reaches it), so the cache's
fstat for lseek is not on this start and is not measured here; a start that reads the cache pays it on top. It is outside the
noise floor, so it is real but comes with the product, not with a call: libc.so.6 (time.rs, trust crate code) and
ld.so bytes differ; the syscall count (88 under strace) and page faults (131) are the same in all four. A copy of the
libc file (`cp`) changes nothing, so it is not page-cache state of the file. Not tied to one function; a further
bisect (revert time.rs / trust.rs, one at a time) would name the product part, but nothing in the start path is left
to blame.

Verdict: not caused by the start path; COMPLETE, approved per the coordinator's rule. The measured figure is +14.5k
(+0.75%), below the +20k the last run saw.

What not to redo: the four builds are at ~/work/LOADER-FILES-TRUST-4/{base,noop,head,nostart} on the build host (measure.sh,
probe.sh, swap.sh there).
