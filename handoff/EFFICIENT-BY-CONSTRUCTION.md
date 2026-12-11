# EFFICIENT-BY-CONSTRUCTION (handoff)

Branch `task/efficient-by-construction` (from origin/next `9b818d928`). Kind: planning. Role shiki:~/w/sh4 (Haswell
E5-2697 v3). Deliverable: `docs/plans/EFFICIENT-BY-CONSTRUCTION-DESIGN-ANALYSIS.md`; briefs for pillars 2-6 in
`handoff/efficient-by-construction/EBC-*.md` (5, headers checked with ops.brief strict; pillar 1 is TEXT-CURSOR's,
per the coordinator's note, and section 3 reviews its interface); prototypes and the job in
`handoff/efficient-by-construction/proto/`.

## Decisions in force (the owner's 12-10 notes, as applied)
- Adoption is ongoing, as stories meet the code; nothing is frozen. The adopter briefs (PERF-NUM-PARSE-CURSOR,
  PERF-WIDE-CURSOR, PERF-SPAN-CURSOR, PRINTF-LITERAL-SPAN, STRPTIME-SETUP-ONCE, HEAP-LARGE-MODE) fit inside the
  pillar briefs. Section 10 gives the order.
- One lint family and one allow-list: every pillar's precheck rule extends PRECHECK-WASTE-CHECKS's strz allow-list
  lint (coordinator: "extend it, do not add a second"). Rows carry a reason from a closed vocabulary; `Legacy` only for
  the baseline; the row count is a ratchet. A documented local fix is a `LOCAL(<reason>)` comment, a row, and the why
  in the handoff.
- A speed fix goes inside the engine or the source's bulk hook, never beside it. The prototype tests that
  rule. The generic path loses to the 20-byte head on plain decimal strtol (211 against 144 in counts-2) even with
  the source's own digit loop, so the adopter has to find the fixed overhead inside the engine.

## Measured (jobs on shiki; prototype = head + patches in a RAM copy; tests and check run first)
- `efficient-by-construction-counts-1` (fast profile, p1 only, superseded): tests 6/6 ok, check identical (2035
  lines); strtol plain decimal 147 -> 212 (the regression), everything else faster (section 9.2).
- `efficient-by-construction-counts-2` (shipped profile, p1 with the `digits` hook + p4; patch sha256 38d593af...,
  b5de5e08...): tests 6/6, check identical. Section 9.1 has the table: 13 of 15 C-text rows faster (-15 to -420),
  plain decimal strtol +67/+66, sysconf -42, getloadavg 0.
- New gaps, outside the inventory: getloadavg 772 against the reference's 72, and `sysconf(_SC_NPROCESSORS_CONF)` 4946
  against 476 user instructions per call. Worth a PERF-FIXED-GAPS item.

## Rule for rules/developer-flow.md ("Rules for every run"; text for the coordinator to apply in liella-ops)

- **Extend the pillar, never bypass it (EFFICIENT-BY-CONSTRUCTION, owner 12-10).** Before you add a fast path, a
  head, a memo, a list entry, a mode check or a run-time check of a constant, find its pillar in
  docs/plans/EFFICIENT-BY-CONSTRUCTION-DESIGN-ANALYSIS.md and extend that pillar's primitive:
  - a `Source` hook (pillar 1);
  - the one engine (2);
  - a record field (3);
  - a `const` (4);
  - a phase attribute (5);
  - a `Mode` method or the `Alloc` token (6).

  A local fix is allowed only when the cause is truly local: mark it `LOCAL(<reason>)`, add its allow-list row and say
  why in the handoff. Fix a waste-lint red by using the primitive, never by adding a row whose reason a reviewer
  cannot check. A brief that touches a pillar's code names the pillar, and its enforcement is an acceptance criterion.

## Open questions (RULING NEEDED, recommendations in section 12 of the analysis)
1. One waste lint with one reasoned, ratcheted allow-list for all pillars (recommend yes).
2. `strz` -> `strz::whole(p, Whole::<reason>)`; engines take `impl Source` (internal; recommend yes).
3. Thread mode moves boundary -> rt (crate boundary; recommend yes, HEAP-LARGE-MODE first).
4. Pillar 5 after 1, 6 and 3 (recommend yes).
5. If no source design beats the 20-byte head on plain decimal strtol, keep it as one documented `LOCAL` row
   (recommend, numbers in section 9.1).

## Not to redo
- The census (`census.sh`, section 1) and the inventory (PERF-PATTERN-AUDIT) agree within regular-expression counting.
- The inventory lists atoi/atol as clean. They are not: head `atoi` measures the whole text (233 with no tail, 490
  with a 4 KiB tail; reference 135-203). The prototype fixes that.
- The two other `*_HEAD` constants the census found (regex.rs `HEAD`, netaddr.rs `DD_HEAD`) are record layouts, not
  text shortcuts.

## Exact next step
Pass section 3's TEXT-CURSOR review points to TEXT-CURSOR as a note. Point PERF-NUM-PARSE-CURSOR at
`proto/p1-cursor-engine.patch` and section 9.1 (its starting point and baseline). Then submit the five EBC briefs in
section 10's order: EBC-MODE-TYPES (with HEAP-LARGE-MODE), EBC-ONE-ENGINE-LINT (after TEXT-CURSOR), EBC-DERIVE-ONCE
(with STRPTIME-SETUP-ONCE), EBC-CONST-LITERALS, EBC-PHASE-ATTRIBUTE.
