# EBC-DERIVE-ONCE-3: memo-sites reads Rust tokens; review notes (continues EBC-DERIVE-ONCE-2)

Branch `task/ebc-derive-once-3` (stacks on `task/ebc-derive-once-2`; head: see the report). Read
`handoff/EBC-DERIVE-ONCE-2.md` and `handoff/EBC-DERIVE-ONCE.md` for the earlier legs; this page says what changed.

## Review CR-EBC-DERIVE-ONCE-2-R1
- Blocking 1 (memo-sites split lines at `{ ; }` and lost context): fixed at the cause. The check lexes the source
  with the lexer the plants reach walk already had, moved to `xtask/src/rustlex.rs` (shared; reach.rs imports it,
  its test moved with it). `memos::scan` reads the parts of each body (items, statements, fields), ended by `;`,
  `,` or a closed body; `()` and `[]` groups stay in their part, so `OnceLock<[u64; 5]>` is one part. A `use` item
  (grouped too) and a `#[cfg(test)]` module (any attributes after it) hold no instance; a once is named by the
  field, `let`, `static` or `type` of its part. A file that does not lex or balance is a problem (it used to be
  skipped silently when unreadable). memos.rs keeps its own directory walk: `policy` is an
  audit module and must stay a leaf (`affected::tests::audit_modules_are_leaves`).
- Baseline (`cargo xtask memo-sites --list`), 42 -> 39 rows: gone, the grouped import (ld symbols.rs:14) and the
  array-type fragment (math oracle32/bessel.rs); renamed, printf `errno_at_entry` -> `full`, fnmatch `-` ->
  `compiled`, ld symbols.rs's two struct literals `-` -> `sysv`; gone, time/format.rs `item_parsed` (it is in
  `#[cfg(test)] #[allow(..)] mod tests`, which the line check missed because of the second attribute).
- `finds_each_kind` gains the review's cases (grouped import, nested grouped import, `OnceLock<[u64; 5]>`, a
  struct literal with its once in the second field) plus a block comment, a string and an item after the test
  module; `an_unread_file_is_a_problem` is new (same module).
- Notes done: 2 (`Facts`, `Cell`, `At` are `pub(crate)`), 3 (`Tables { cats, facts }`), 4 (placeholder comment at
  interning), 5 (module doc rewrapped), 6 (`TimeFacts` doc without history).
- Note 1 (wide numeric paths pay the `tables` Option, the `At` match, an acquire load and an unpack): UNMEASURED.
  No bench row covers wcstod, wcstol or wide scanf (bench/c, bench/instr_limits.tsv); adding one is its own story.
- Note 7 (eras-fact plant's `rm -rf target/test-locales` workaround): routed to the coordinator as a debt (ops
  flag #10821); not chased here.

## Decisions in force
- Static checks that read Rust source use `crate::rustlex` (one lexer), not line splitting.
- Plus those of the earlier legs.

## State at hand-back
Jobs on a08757b63 (code head 87ca01984; later commits handoff only), keke role r5, PENDING at hand-back:
ebc-derive-once-3-plants3 (handoff/EBC-DERIVE-ONCE-3-plants.txt, 10 plants) and ebc-derive-once-3-test2
(`cargo xtask so && cargo test --no-fail-fast -p xtask -p niji`; affected escalates to FULL for any xtask change, so
this replaces the direct gate). Superseded: plants (patterns refused), plants2 (10/10 CAUGHT on 4f0d9ff82), test
(4f0d9ff82, red only on audit_modules_are_leaves, fixed in 87ca01984). Precheck GREEN on 4f0d9ff82.
- Exact next step if test2 is red: `grep -E "^test .*FAILED" ~/logs/ebc-derive-once-3-test2.log` on keke; the xtask
  bin tests take ~20 min alone (`cargo test -p xtask --bins -- <name>` for one).

## Open / next
- Next adopters seen, not moved (from leg 2): `Conventions::of`, `rpmatch`, `Time::eras()` per `%E`, `alt_digit`
  per `%O`.
- Other line-based Rust scanners in xtask (`affected::tokens`, `policy::strip`, `compat` comment blanking,
  `benchrows::strip_comments`) could move to `rustlex` too; not done (each has its own tests and callers).

## Do not redo
- Splitting lines at punctuation for memo-sites (the false rows above).
- Those of the earlier legs.
