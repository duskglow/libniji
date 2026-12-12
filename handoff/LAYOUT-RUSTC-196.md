# LAYOUT-RUSTC-196: libc.so.6's layout plan under Debian's rustc-web 1.96

Branch `task/layout-rustc-196` (head: see the report json). Role keke:~/w/n3.

## Leg 2 (LAYOUT-RUSTC-196-2, branch `task/layout-rustc-196-2`, role keke:~/w/n1): review CR-LAYOUT-RUSTC-196-R1

Both blocking items fixed; nothing else changed (scope: the two blocking items).

1. D-X.251 (new record, amends D-X.186) states the rule: a toolchain C object without start-up code leaves only when
   every name it defines also has a non-C definition; a partial duplicate stays; a dropped duplicate's references do
   not count toward needing a start-up object; plus the pre-link plan-definition check (libc.so.6 only).
   D-X.186 no longer says "only such members go" and points at D-X.251.
2. `builtins_c_constructor_no_member_needs_leaves_the_archive` gains `partial.c.o` (duplicates `part_dup`, alone
   defines `part_own`): it stays and `part_own` stays defined. `dup.c.o` now is the only member referring to
   x86.c.o's `__cpu_model`, which covers `symbols.retain`. Plants (handoff/LAYOUT-RUSTC-196-2-plants.txt):
   `all` -> `any` and the retain removed, 2 of 2 caught (layout-rustc-196-2-plants).
3. Jobs on 24e683c0f: layout-rustc-196-2-gate (direct tier), layout-rustc-196-2-plants, layout-rustc-196-2-web196
   (the .dsc built in the rustc-web 1.96 root; script ~/work/LAYOUT-RUSTC-196-2/web196.sh, root reused from
   /dev/shm/claude/LAYOUT-RUSTC-196/web/root). Results: see the report json.

Review notes not done (non-blocking, left for a later story): the "each of its N functions" log wording; nm -P
text in drop_unneeded_builtins_c beside the new in-process reader (nm now runs over each archive whenever the
toolchain has C objects); elf_symbols allocates every symbol name and archive_definitions parses section headers
twice; the pre-link check accepts any `.text.sorted.*` section; Def/plan_definition_errors/archive_definitions
could be pub(super); Sym's kind/vis docs list only the tested values.

## Cause (reproduced)

The rustc-web 1.96 root was made the snapshot's way (mmdebstrap --mode=unshare, trixie, rustc-web/cargo-web
1.96.0+dfsg1-1~deb13u1+b1, LAN mirror), kept as a tarball in keke RAM (`/dev/shm/claude/LAYOUT-RUSTC-196/web`).
Its `libcompiler_builtins-*.rlib` holds compiler-rt's C objects beside the Rust codegen units:

- `umodti3.c.o`: `__umodti3` GLOBAL HIDDEN in plain `.text` (65 bytes);
- `compiler_builtins...cgu.162.rcgu.o`: `__umodti3` WEAK HIDDEN in `.text.__umodti3` (197 bytes).

libc.so.6 links its archive whole, so the strong C copy wins. The plan renamed the Rust copy's
`.text.__umodti3` into the hot group; the C copy stayed in the cold `.text` (0xcb230). LAYOUT-DYN-TRACE's
post-link check (new on next since snapshot 12-11.1, merge d92d3050b) then refused the library. 12-11.1 passed
because that check did not exist yet; the misplacement itself is older (libc's own layout was equally affected,
silently). Count in that rlib: 100 C objects define only names a Rust member also defines; 3 more
(`compare{df,sf,tf}2.c.o`) do so in part (they also define `__cmp{df,sf,tf}2`); 66 define names only they define.
The pinned rustup toolchain (1.99.1) has 35 C objects, none a duplicate (`dups.py` in the scratch dir).

## Fix (decisions in force)

1. `drop_unneeded_builtins_c` (the existing pillar for which toolchain C objects stay in the library's archives,
   libc, libm, libresolv) also leaves out a C object every one of whose definitions another, non-C member also
   defines. Under every toolchain, each such builtin then has one definition, in `.text.<name>`, the section the
   layout places, and Debian-built products run the same builtins code as the pinned toolchain's measured ones.
   A partial duplicate stays (its own names are needed); its duplicated names would still win over the Rust ones.
2. Before libc.so.6's relink, `check_plan_definitions` reads the link input archive and checks, for each planned
   function, that the definition a whole-archive link takes (first strong, else first weak) is in a grouped section
   (`.text.sorted.*`; an entry label may sit in another function's); otherwise the build stops naming the member
   and section. The LAYOUT-DYN-TRACE post-link check is
   unchanged.
3. One ELF symbol reader (`hottext::elf_symbols`), shared with `lowerable_sections`.

## Results (keke; final head eee99f98f only wraps lines of dfe866736 and reruns every job: gate4, plants2, counts2, web196d)

- layout-rustc-196-web196c: the .dsc of dfe866736 built with dpkg-buildpackage -b in the rustc-web 1.96 root, rc 0,
  nine packages; libc/libm/libresolv each left 100 duplicate C objects out; libc.so.6's hot group holds its plan
  (516 members, 171 traced functions inside).
- layout-rustc-196-plants: 3 of 3 caught. layout-rustc-196-counts: hot_text_products green (45 passed); nothing
  left out under the pinned toolchain, so its products are next's. rustup 1.95.0's rlib has no duplicates either
  (the 1.95 root itself was not rerun).
- layout-rustc-196-gate3: the direct-tier gate (gate2 was spoiled by my counts job relinking target/niji in the
  same role; gate's first run found the too-strict check, fixed in dfe866736).

## Open questions / not done

- The log line "libc.so.6's plan: each of its N functions is the definition the link takes" counts only plan
  functions with a global or weak definition (local ones cannot be outranked); reword when next touched.

- Partial duplicates (`compare*2.c.o`) are not localized: no traced or planned function uses them today; the
  pre-link check names it if one ever does. Making their duplicated names local would close it by construction.
- The pre-link check runs on libc.so.6's own plan only; libc.a's layout (libc's list) gets the fix (1) but no
  pre-link check.
- `symbols.retain` (a dropped duplicate's references do not count toward needing x86.c.o) has no test of its own.

## Not to redo

The root tarball and extraction: `/dev/shm/claude/LAYOUT-RUSTC-196/web/` on keke (ram-sweep may remove it); the
job script is `~/work/LAYOUT-RUSTC-196/web196.sh <full commit id>` (builds the .dsc from ~/w/n3 with
tools/deb/source.sh, then dpkg-buildpackage -b in the root under `unshare -r -m`, chroot, `unshare -n`).

## Next step

If a job named in the hand-back is red: read its log on keke (~/logs/<label>.log), fix, sync, rerun that job.
