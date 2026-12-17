# LOADER-RECORDS-ARENA handoff

Branch `task/loader-records-arena`, role keke:~/w/n1. Decision D-27.124 (amends D-27.113).

## Step 1: what the per-object records are (measured on the merge base)
- The page-per-object cost is the start-time objects' **image views**. A view is a copied program header table
  plus its span list (`image_view`, about 0.9 KiB) and a copy of the object's dynamic array (`image_spans`, about
  0.5 KiB). A `PT_LOAD` copy (rare) adds more.
- When: the start builds one view per object. It takes the 32 KiB static scratch arena while that has room, then
  falls back to a private anonymous mapping per part. Past 64 objects the start keeps no records (D-27.113), so the
  first `dlopen` or `dlsym` reads every start-time object again (`dlopen::start_object`). Those views were always
  their own mappings.
- GTK-like start (`gtk-query-settings`, strace -k of the earlier p3 run): `start_object` made 68 `image_view` maps
  (60320 B requested) and 68 `image_spans` maps (36192 B), 136 pages = 544 kB for 96.5 kB of bytes. `own_object`
  added 4 more pages.
- Lifetime: for the process. Start-time objects are `nodelete`. Without kept records, `link` releases its own views
  at the end of the start. `dlopen`ed objects never use these views: they keep a whole-file view, which `dlclose`
  unmaps (`reclaim`).
- Protection: read-write anonymous memory, never `mprotect`ed, nothing RELRO-like. Packing weakens nothing.

## The change
- `image.rs`: a records arena (`Chunks`) of at least 64 KiB private anonymous chunks, handed out 16-byte aligned
  under an uncontended spin lock (callers are already serialised: `link`, or the `STATE` holder). Each chunk has a
  header (previous chunk, length). `scratch` takes the static arena first (link's views only), then the records
  arena, and never makes a mapping per view. `arena_give_back` routes to the arena that owns the bytes.
  `records_release` unmaps the chain; `link::finish` calls it when the start keeps no records.
- Removed: the per-view `(address, length)` lists (`maps` in `image_view`, `image_spans`, `image_object`,
  `own_object`, `Mapped`, `link`'s `views` and `vmaps`, `release_mapped`). No view can be unmapped alone now.
- A refused start candidate's view bytes stay unused in the arena, as they already did in the static arena.

## Results (keke)
- GTK-like start, private dirty kB (2 runs each, back to back, job lra-snap-2): base 2140/2140, head 1680/1676,
  glibc 1320/1320. Gap 820 -> about 358. Base = HEAP-LARGE-KEEP-BOUND's products (`git diff` of crates/boundary/src/ld
  and crates/ld between that head and the merge base is empty). The first snapshot (lra-snap) showed head
  private_dirty 4972 vs anonymous 1680: the just-copied libraries' dirty page cache, which smaps counts. lra-snap-2
  syncs them first.
- 300-object start, growth across the first dlopen (start_objects test): head 1216 to 1592 kB (it varies between
  runs and environments); page-per-view (the plant) 3620 kB. The bound is two pages per object (2400 kB).
- dlopen/dlclose churn of libz.so.1 under head's ld.so (job lra-churn): 200 kB after 1 cycle, 224 after 100, 1000
  and 3000 (flat). glibc: 108, then 116 flat.
- Counts (lra-counts, cbench_startup, every budget held): dynamic instr/start c 137798, setloc 191570, printf 196312,
  wctype 192058. These rows load two objects, so they never reach the records arena. Start-up exact rows and windows:
  lra-startup (cargo xtask test, full-profile hot_text_products) green.

## Open / next
- The rest of the 300-object growth (about 4 KiB per start-time object across the first dlopen) is the loader's
  other state (records `Obj`/`Object`, nodes, tables). Not measured by owner here; a follow-up could attribute it.
- With 65 or more start objects the first dlopen still reads every image again (instructions), because D-27.113
  keeps records only up to 64. Lifting that limit would save the re-read. Not done here.

## Not to redo
- Plants: the message regex must match the assertion text (`two pages or more per start-time object`).
- Do not run a plants job alongside the gate on one role: gate-2's xtask plants unit test failed ("copy 2 is free")
  while lra-plants ran. gate-3 was green with nothing else running.
