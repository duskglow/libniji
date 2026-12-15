# TRUST-KERNEL-COST: where the +14.5k kernel instructions per dynamic start come from (owner #12646)

Findings only; no product change. Build host (Haswell-EP Xeon, Linux 6.8.0-151, x86-64, kernel symbols hidden: `kptr_restrict=1`), the
four builds of LOADER-FILES-TRUST-4 (`~/work/LOADER-FILES-TRUST-4/{base,noop,head,nostart}`; base = 5d20d9f5, head =
the merged branch, nostart = head with `entry.rs`/`image.rs` reverted). Scripts and raw outputs:
[`TRUST-KERNEL-COST/`](TRUST-KERNEL-COST/). No spec clause (layout of the products).

## Answer

**The +14.5k is two more VMAs. No instruction of the trust code causes it.** Both extra VMAs come from where page
boundaries fall:

1. **libc.so.6: a 4 KiB `PROT_NONE` hole between text and rodata.** The libc text and rodata `PT_LOAD`s are 64 KiB
   aligned. libniji's ld.so reserves the whole span, maps each segment `MAP_FIXED`, and leaves the rest of the
   reservation `PROT_NONE`. Base's text happens to end 0x80 bytes before the rodata start (memsz 0x3cf080, page end
   0x3f0000 = rodata start), so no reservation is left over. Head's libc text is **0x1c0 bytes smaller** (0x3ceec0;
   time.rs lost `refused_zone_stands` and its re-checks), so its last page ends one page short. The leftover page becomes its own
   VMA (`c8f000-c90000 ---p`). Base was the lucky layout: almost any text size leaves a hole of up to 60 KiB.
2. **ld.so: an anonymous mapping that no longer fits the free gap inside the interpreter.** The kernel maps ld.so one
   segment at a time, and the 16 KiB between ld.so's text end and its rodata start stays free address space. In base,
   the kernel's top-down search put the start's 6,928-byte anonymous `mmap` into that gap, next to another small
   anonymous map, and the two merged into one VMA (`f7c000-f80000`). Head's start-path code (entry.rs/image.rs, the
   part nostart reverts) adds 0x2580 bytes of ld.so text. That leaves an 8 KiB gap, so the 6,928-byte map lands beside
   the 68 KiB `MAP_STACK|MAP_NORESERVE` map instead. Their flags differ, so they do not merge, and there is one more
   VMA. The syscall sequence is unchanged (35 memory calls in both, same sizes); only the returned addresses move.

The same 131 faults and 88 syscalls cover the same pages, so neither count shows this. The per-VMA cost (VMA and
maple-tree work at map time and at exit) is the only kernel work that differs.

## Evidence

Method as LOADER-FILES-TRUST-4: `perf stat -r 50 -e instructions:u,instructions:k,page-faults env LD_LIBRARY_PATH=<dir>
<prog>`, the `puts("hi")` program linked per variant. **15** interleaved rounds instead of 3, because the build host's load
average was 15-30 throughout and a single round's kernel count spreads by ~50k. Numbers are the **median of the
per-round paired differences** against base, with the IQR. The noise floor is `LbCbx`, a byte-identical copy of base's
two files in another directory.

Object swaps are impossible: ld.so refuses a libc.so.6 from another build ("NIJI_PRIVATE build tag differs").
Reverting time.rs or trust.rs alone does not compile, because the `Who` API change couples time.rs, trust.rs and the
ld users. So I replaced the source-level bisect of step 1 with a stronger test. **Patch only the `PT_LOAD` header of a
copy** (`phpatch.py`: the text segment's `p_filesz`/`p_memsz` extended to the next segment's start, which maps file
padding). Not one instruction changes, only the mapping. nostart (from LOADER-FILES-TRUST-4) is the ld.so-revert build.

| variant (ld.so + libc.so.6) | VMAs (ASLR off) | kernel Δ vs base, median [IQR] | user Δ |
|---|---|---|---|
| floor: copy of base | 26 | +0.1k [−2.6k, +1.6k] (swap5: −1.8k [−3.5k, +1.2k]) | +65 * |
| head | 28 | **+14.5k** [+12.3k, +15.6k] (swap5: +14.6k) | +227 |
| head, libc hole closed | 27 | +5.7k [+0.7k, +6.4k] (swap5: +5.4k) | +299 * |
| nostart | 27 | +13.3k [+10.4k, +15.4k] | −2 |
| nostart, libc hole closed | 26, list identical to base | **−0.6k** [−4.1k, +2.7k] | +68 * |
| base, ld.so gap closed | 26 | +1.8k [−1.1k, +5.8k] | +74 * |
| head, both closed | 26, list identical to base-closed | +0.8k vs base; **+0.9k [−0.4k, +1.5k] vs base-closed** | +282 * |

\* User deltas marked * include ~+65 user instructions per extra character in the variant's directory name (the
floor copy shows it). Head's own user delta at equal path length is +227 to +239.

How strongly the evidence supports this: **strong for the libc hole**. A header-only change reproduces base exactly:
nostart with the hole closed has a VMA list identical to base and the same count within the floor.
**Strong for the total**: with both closed, head equals base within the floor. **Moderate for the ld.so part on its
own**: the extra VMA and its cause are deterministic (strace and smaps with ASLR off), and closing the ld.so gap
removes the remaining +5.7k. The costs do not add up per VMA, though. The hole alone costs +13.3k in nostart but only
~+8.8k on top of head's ld.so VMA, so the price of a VMA depends on where it falls in the mm's tree. Without kernel
symbols I could not split it by kernel function. Excluded: relocation counts (user count +0.2k; faults equal), ELF
notes (both builds have the same `PT_NOTE`/`GNU_PROPERTY`), fault-around range (Rss per mapping equal once the hole is
closed), page-cache state (LOADER-FILES-TRUST-4's `cp` test).

Denominator note: in this method the ~1.95M kernel / ~397k user per "start" include the `env` wrapper's own exec of a
glibc program. A libniji start alone is ~0.85M kernel / ~158k user (below). The deltas are unaffected.

## A start that reads ld.so.cache (step 3)

`cache.sh`: no `LD_LIBRARY_PATH`, no rpath. In `unshare -r -m` (as the trust tests contain theirs), the variant's
libc.so.6 is at `<prefix>/<libdir>` (`/lib`, through an overlay on `/usr/lib`), and a cache made by the product's
`ldconfig -X -f` is bind-mounted at `<prefix>/etc/ld.so.cache`. The program needs `libtk.so.1`, which only the cache
lists. strace confirms the open, `fstat` and map of the cache. 15 rounds, paired medians.

| variant | kernel (median) | kernel Δ vs base [IQR] | user Δ | faults |
|---|---|---|---|---|
| base | 842,798 | 0 | 0 | 65.5 |
| floor: copy of base | 843,211 | +0.2k [−2.2k, +1.9k] | +9 | 65.5 |
| head | 872,785 | **+30.0k** [+27.4k, +31.0k] (+3.6%) | +345 | 65.9 |
| base, both gaps closed | 846,324 | +3.8k [+1.6k, +4.6k] | +9 | 65.4 |
| head, both gaps closed | 849,111 | +6.6k vs base; **+2.6k [+1.4k, +6.1k] vs base-closed** | +349 | 65.9 |

On the cache start the layout effect is twice as large (+30k): the cache view, libtk and their reservations add
mappings for the moved addresses to fall between. With both gaps closed, head costs **+2.6k kernel and +349 user**.
That is the cache path's own work (the cache `fstat` and the trust verdict) plus ~0.4 faults. It is
small and does not depend on layout.

## Recommendation: fix the layout by construction, not this change

No action on the trust code: its own cost is +0.2k user per plain start and ~+2.6k kernel / +0.35k user per cache
start. The +14.5k / +30k is layout luck that any change can flip either way. Base was the lucky case, and the next
unrelated change may well bring the cost back or remove it.

**Fix (systemic): no holes inside a product image.** Both objects get the same treatment, so neither the kernel's nor
libniji's mapping can leave or expose a gap between segments:
- libc.so.6 (and every object libniji's ld.so maps): no leftover `PROT_NONE` page between consecutive segments. Either
  ld.so maps a segment through to the next segment's start when the file layout is congruent, or the link pads the
  segment, as `phpatch.py` emulated.
- ld.so (mapped by the kernel): a link-time fragment like `ld-span.ld` (D-X.125) so that no free gap sits between
  text and rodata.

Expected saving (measured with the header-patched copies, which are exactly this fix):
- plain start: head 14.5k → 0.9k over gap-closed base (floor ±2k);
- cache start: 30.0k → 2.6k over gap-closed base.

On base the fix measured +1.8k (plain, inside the floor) and +3.8k (cache start, outside it): base's lucky merge of an
anonymous map into the ld.so gap goes away. So the fix is worth ~−13.7k / −27k against head and the build-to-build
swing it removes, not a gain over every past layout.

**Ruling needed before anyone implements it (security-relevant mapping choice).** Extending the *text* mapping over
the gap, as the probe did, makes up to 60 KiB of linker padding executable (in ld.so the probe even mapped some
rodata bytes executable). The alternatives keep the gap non-executable:
- (a) start the read-only segment's mapping right after the text's last page, keeping its content 64 KiB aligned with
  leading padding;
- (b) map the gap as part of the following read-only segment.

The 64 KiB segment alignment is deliberate (fault-around phase, DYN-START-FAULTS), so dropping it with
`-z max-page-size=0x1000` is not the recommended route. My recommendation is (a) for both objects, verified the same
way (VMA list equal across builds with ASLR off, plus these two tables).

Open: the per-VMA kernel cost is non-additive. Kernel symbols on a host where `kptr_restrict` allows them would split
it into map-time and exit-time work. That is not needed for the decision.
