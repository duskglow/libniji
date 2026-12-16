# HEAP-PARK-RELEASE handoff (leg 2, final)

Branch `task/heap-park-release`. Role keke:~/w/n2. Code head proven by the jobs: 2ac138644 (later commits: handoff only).

## Decisions in force
- Ruling #13082: the large-block drop at park already existed (D-3.13). P2 = retire each class's current slab at
  park: empty → `release_slab` (D-3.33 discards past 4), partial → listed with the parked cache.
  Code: `Heap::retire_all` (cold), called from `park_cache` after `drop_large` and `collect`. D-3.11, D-3.13 and
  D-3.33 amended.
- Visible effect: a block an exited thread allocated, freed later by another thread, empties a slab the shard
  holds, so `malloc_trim(0)` returns it and gives 1 (glibc 0). This is the spec's answer (§3.2, malloc_trim(3)). It is
  recorded in `mallocdbg_products.rs` (`PARKED`), in `docs/differences.d/behaviour/malloc-trim-after-an-exited-thread-s-block-is-freed.md`
  (no compat option, reason in the row) and in D-3.33. Release note `docs/release-notes.d/HEAP-PARK-RELEASE.md`.
  Those three files are outside the brief's Touches; they were needed to fix the direct gate.

## Numbers (keke, job heap-park-release-counts; scratch program keke ~/work/HEAP-PARK-RELEASE/gui.c, inherited
user-instruction counter; before = same tree without the `retire_all` call)
- Private_Dirty after 8 threads burst and exit: before 16500-16512 kB, after 1116-1128 kB, glibc 1252-1256 kB
  (before threads: 144-152 / 148-152 / 96-100 kB).
- User instructions per thread create+exit pair (thread touches 25 classes and does a 1 MiB malloc/free):
  before 15899, after 53559, glibc 58020. **+37.7k per pair**: the next thread takes and sets up fresh slabs
  instead of adopting the parked cache's warm ones (refill/alloc_slow and memset show up in an `instructions:u`
  profile; sampled, not exact). The plan's cost column ("thread exit only") left this out. Raised as RULING NEEDED.
- cbench_malloc instr/op: every row the same before and after (within 0.01%).

## Open
- RULING NEEDED: accept the +37.7k instructions per churned thread (still below glibc) for −15.4 MB after 8 exits,
  or fix it forward: keep the slabs of the most recently parked cache warm, up to the D-3.33 budget, so a pool
  that recreates a thread reuses them.
- Gate WARN (not from this change, start-up only): hot_text_products page-fault bounds at 0 headroom.

## Not to redo
Plants (3/3 CAUGHT on head 2ac138644, /dev/shm/claude/HEAP-PARK-RELEASE/plants-3), gate (heap-park-release-gate-2
green on 2ac138644), counts (heap-park-release-counts).

## Next step
Landing, or the fix-forward above if the ruling asks for it.
