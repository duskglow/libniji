# WEBSITE-ASSET-HASH-NOTES: content-hashed site assets, and the 17 missing release notes

Branch `task/website-asset-hash-notes` (from `origin/next` f734904d1). Code head: c791d8a60; the final head adds only
this note and the report.

## What changed

* `website/build.py`: every file the site writes that is not a page (`style.css`, `search.js`, `search-index.js`,
  `mascot.webp`, and any repository image a page shows; none today) is written only as `name.<first 8 hex of
  SHA-256 of its bytes>.ext`. The map is `Site.assets`; `Site.href()`, `layout()` and the `\x02` root-path
  placeholders use it. `pages/home.html` and `pages/search.html` keep plain names (`src="mascot.webp"`);
  `static_refs()` turns them into placeholders. The search index is computed before the pages are written (its
  hash is needed first); it depends only on titles, headings and rows, not on link resolution.
* The check (`check_site`): an internal reference to a non-`.html` target must have a hashed name ("is not a
  content-hashed name") and the hash must be its bytes' ("the hash in its name is not that of its contents").
* Output equals the previous build's apart from the names (normalised and compared with `diff -r`: identical).
  Two builds of the same tree are byte-identical.
* `website/test_build.py`: `test_assets_are_content_hashed`, `test_same_tree_builds_byte_identical`,
  `AssetNames.test_changed_bytes_change_the_name` (build with `build.HERE` pointing at a scratch copy of
  `static/` and `pages/`, append to `style.css`, rebuild), `test_unhashed_asset`, `test_hash_mismatch`;
  `test_clean` now uses a hashed image name. 27 tests.
* `website/README.md`: why the names are hashed; an upload replaces the whole folder (old hashed files may be
  deleted).
* `docs/RELEASE-NOTES.md`: the 29th to 45th pre-releases (snapshot-2026-11-24.2 to snapshot-2026-12-02.1) inserted
  newest first from chisato `~/work/release-notes-missing/`, headings lowered one level, nothing else changed
  (verified: the inserted text with headings raised back equals the 17 files, blank lines aside); the intro's
  "newest snapshot's list" now names snapshot-2026-12-02.1. 45 `## ` sections; the site shows 45 `<h2>`.

## Decisions in force

* Coordinator, #9109: the selection for this change is `cargo xtask affected --run` as listed (static, website,
  and `cargo test -p xtask` because `xtask/src/release_notes.rs` and `oldname.rs` read `docs/RELEASE-NOTES.md`).
  Not FULL.

## Not redone / notes

* Plants: `handoff/WEBSITE-ASSET-HASH-NOTES-plants.txt` (6). First run had check-unhashed WARN-NO-MSG (an
  AttributeError rather than the named failure); fixed in c791d8a60.
* `release-notes.d/` gets no fragment: the site is not part of the library, and the notes added are already the
  published ones.

## Next step

None beyond landing. After landing, upload the whole built folder (replace, not merge).
