# SELECT-PACKAGING-FILES: premise gone

Branch: task/select-packaging-files. Head: origin/next ff1a0bf92 plus this note and the report only. No code changes.

## Premise check (backlog #91, 11-20)

The premise was that `cargo xtask affected` classes `tools/deb/*/libm-so.ld` as a libc.a link input, so a
packaging-only change pulls in the start-up layout product tests. That no longer holds on origin/next ff1a0bf92.
AFFECTED-PACKAGING-LD (2c0d148ba, 2026-12-08, D-X.196) limited the link-input extensions (`.map`, `.ld`, `.lds`,
`.version`) to files under `crates/` and added TOOL_REACH rows for the packaging scripts.

`cargo xtask affected --list --files <f>` replay on the role (job select-packaging-files-list-replay):

| file | selected (of 326 test targets) | tests |
|---|---|---|
| tools/deb/system/libm-so.ld | 2 | deb_manifest, deb_symbols_products |
| tools/deb/system/libc-so.ld | 2 | deb_manifest, deb_symbols_products |
| tools/deb/coexist/libm-so.ld | 1 | deb_manifest |
| tools/deb/coexist/libc-so.ld | 1 | deb_manifest |
| tools/deb/manifest.tsv | 2 (+ xtask unit tests) | deb_manifest, deb_symbols_products |
| tools/deb/build.sh, control.tsv | 2 | packaging checks |
| tools/deb/check.sh, system.sh | 1 | packaging checks |

In every case: 0 of 164 conformance programs, no start-up layout tests, no products build.

No file under tools/deb is a product link input. The `.ld` files are installed as the packages' `libc.so` and
`libm.so` (manifest.tsv `text` rows). Only manifest.py, the deb tests and the affected tests read them.

## Plants on current head

`handoff/AFFECTED-PACKAGING-LD-plants.txt` was rerun on ff1a0bf92 (job select-packaging-files-plants1). It covers
both directions: a packaging row dropped, and a crate link map no longer selecting the layout tests. Result: 9 of 9
CAUGHT, 0 survived.

## Not to redo

Nothing to change here. The coordinator accepted premise gone (#9986). BACKLOG-G1-TRIAGE checks the other stale
backlog items.

The open story-gate trend (19.6 vs 12.7 min) is not explained by this rule. Its cause lies elsewhere.
