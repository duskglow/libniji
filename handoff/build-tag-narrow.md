# BUILD-TAG-NARROW: handoff (shift 1 -> 2)

Branch `task/build-tag-narrow`, base next 20ab6d4fb. Role shiki:~/w/sh1. Scratch (chisato): /home/claude/w/.scratch/BUILD-TAG-NARROW/
(measure.sh, trains.sh/trains.txt, edit_so.py, flag.txt, claim.txt).

## State

- WIP commit on the branch: code written, NOT YET COMPILED (no cargo on chisato; the role was busy measuring).
- Measurement job `build-tag-narrow-measure1` on shiki (before-change numbers, measure.sh, fast then release, files
  crates/abi/src/layout.rs, crates/locale/src/lib.rs, crates/libm-so/src/lib.rs). It APPENDS probe comment lines to
  those three files in ~/w/sh1: the next sync restores them. Results: shiki:~/work/build-tag-narrow/m1/summary.txt
  (`cut -d"|" -f1,2`; the `rebuilt:` column is unreliable, ignore it). Do not sync the role until it ends
  (`~/bin/jobwait build-tag-narrow-measure1`).
- Fast "before" table (so/total, s): abi constant-tag 383 / hashed 342 (same: abi is under boundary); locale 122 / 311;
  libm-so 79 / 308; tag-only change ~340-385; no change 3.9.
- Challenge flagged #9181 (premise: 35 of 36 product trains since 11-24 change crates under niji-boundary, so the tag
  adds ~0 there; real lever = boundary compiled 6x per train, and boundary/build.rs watching all of csys/). Await the
  COORDINATOR NOTE; meanwhile finish this story as designed.
- Team claim #9 posted (files I change). PRODUCT-CACHE-KEY-INPUTS (#7) reuses tag_covers/product_crates: unchanged.

## The change (decisions in force: D-27.100, records/decisions/D-27/D-27.100.toml)

- rt start.rs: `tag(id: &str)` (no Option, no "unversioned"); test updated.
- ld start.rs: TAG const removed; `find(objs, syms, skip, ours: &[u8; TAG_LEN], read)`; re-exports `tag`.
- boundary data.rs: `__niji_build_tag` static removed (comment left). boundary ld/link.rs: `unsafe extern` safe static
  `LOADER_BUILD_TAG` (link_name __niji_build_tag) under cfg(not(test)); cfg(test) fallback static; passed to find.
- xtask so.rs: `ProductBuild::command` lost its `tag` param and NIJI_BUILD_TAG env; `tag_object(cc, dir, stem, section,
  tag)` writes `<stem>.s` + assembles; libc link: `tag_obj` right after the anchor, `have.extend(defined(&tag_obj))`
  BEFORE the version script (else the export vanishes); LdLink has a `tag` field linked after `names`; prepare() takes
  `tag`; run_freestanding links `<name>-tag.o`; `check_products_tag(release, tag)` after check_no_private; carries_tag
  uses `tag()`. Test product_builds_sharing_a_target_directory_build_alike now asserts NO NIJI_BUILD_TAG env.
- startup_ro.rs: LOADER_READ no longer added to ro_keys (the tag is not in the archive); doc updated.

## Exact next steps

1. After measure1 ends: sync role; `cargo xtask clippy` + `cargo test -p xtask so::` + `cargo xtask so` on the role; fix
   compile errors (likely: unused imports, `tag` var in EarlyBuilds, ldconfig/localedef link).
2. Run measure.sh again with label m2 (after) for fast,release: same files.
3. Tests: add a unit test for tag_object (assemble, nm/readelf: __niji_build_tag, 64 bytes, section, bytes == tag());
   existing proof of the start-up check: crates/ld/tests/reloc.rs reloc_libc_build_tag_mismatch_refused.
4. Plants file docs/plants/... (check docs/plants.md for the path convention): plant tag_object using a constant id;
   plant find comparing theirs with theirs; plant dropping check_products_tag's libc loop; plant omitting
   have.extend(defined(&tag_obj)).
5. Gate (`cargo xtask affected --run`), plus §9 start-up checks (`cargo xtask test`; `NIJI_FULL_PROFILE=1 cargo xtask so
   && NIJI_FULL_PROFILE=1 cargo test -p niji --test hot_text_products`) since libc.so.6's .startup_ro order changed.
6. "CI gate command's two release builds on a product train": time two release `xtask so` after a leaf change, before/after.
7. Report json + hand-back; release note not needed (no user-visible change).
