# GENERATOR-RULINGS-ROWS handoff

Branch task/generator-rulings-rows; rows commit f0e33fcd8 (on origin/next 0f20730ba).

- Added three rows to plan/headers-generator-rulings.tsv: chain SL-HEADERS-UNSHIPPED-REST; files xtask/src/headers.rs,
  xtask/src/headers/functions.rs, xtask/src/headers/typedefs.rs; ruling "review #8492 (2026-11-25), #8536". This follows ruling #10107.
  All three paths exist on origin/next 0f20730ba.
- static: clean on keke r1 (synced with sync_role.sh --base origin/next; .changed lists only the tsv).
- Gate: keke jobrun label generator-rulings-rows-gate (direct tier).
- precheck: two attempts waited in the keke core queue and were killed before finishing (the second by my own pkill). No result yet.
- Next step: check ~/logs/generator-rulings-rows-gate.log on keke. Then run
  `cargo xtask precheck --jobs generator-rulings-rows-gate --head <sha>` in keke:~/w/r1 and confirm the slice-contract check parses the rows.
