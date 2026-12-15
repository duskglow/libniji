# REVIEW-IDS-ISSUED-ONCE: independent review of the chain IDS-ISSUED-ONCE

Reviewed 2026-12-15 at about 10:30Z. Trigger: the rabbit-hole tripwire, on story count alone (5 stories ≥ 5). Cost was
$9.04 against a $20 threshold and legs were 4 against 8.

## Verdict

**Not a rabbit hole. Continue, with one named change before the libniji leg lands.** The chain fixes a real, systemic
defect: record ids clashed three times in two days, each clash was found only in CI and fixed by hand. The fix is
sized the way the owner asked on 12-15 ("issued once, retired for good; a service that hands these numbers out").
All code was written within 1 h 42 min (05:38Z to 07:20Z). Since then the chain has only waited on landing mechanics:
the 10:00Z ops window, then a schema-version merge conflict. It has not been digging.

One correctness gap must be closed before IDS-ISSUED-ONCE-3 lands (section "Defect found" below). Without the fix, the
writer refuses numbers that the holder rule allows, and the most common user of those numbers is a continuation leg.

## Members

| Story | Repo | Kind | Cost | Agent-min | End | Outcome |
|---|---|---|---|---|---|---|
| IDS-ISSUED-ONCE | liella-ops (+ an unbuilt libniji branch) | ops | $3.29 | 18.6 | red: refusal | Ops side built: issue-once, retire-on-release, one holder rule in CI and at hand-back, 3 replayed clashes red at hand-back. The libniji writer (11b848465) could not be built: the run had no build role. |
| -2 | liella-ops | ops | $1.20 | 5.2 | red: review CHANGES (3 blocking) | No code. Found that build hosts cannot reach the service (#12752); drafted the D-X.253 record for its holder. |
| -4 | liella-ops | ops | $2.23 | 15.7 | review CHANGES at the round cap; coordinator approved | Issued ids are written into the role (`.issued`); every agent-facing text names the working path; carried records are found across the holder's chain. |
| -3 | libniji | code | $2.32 | 46.3 | APPROVE; held in queued_ci | `records new <kind> <id>` checks the id against `.issued`; gate green; 11/11 plants caught. |
| -5 | liella-ops | ops | not run | 0 | waits for this review | Mechanical: renumber the DB migration that clashed with main in the 10:00Z window. |

Totals: 4 runs, $9.04, about 86 agent-minutes (matches the tripwire). Not counted there: three code-review runs and
this review.

## Premises that look false

1. **The tripwire's "1 measured gain" is right by its own rule but understates the gain.** Leg 1 reported
   `{"kind": "correctness", "what": "id clashes caught at hand-back instead of CI", "before": 0, "after": 3,
   "measured": true}` (runs.impact). `ops/tripwire.py is_gain` gives correctness no direction, so the entry is
   dropped unless it names `"direction": "higher"`. Nothing tells agents to add that field. The chain therefore
   measured two numeric gains: 3/3 clashes replayed red at hand-back, and 11/11 plants. Three more correctness entries
   are flagged measured but carry no numbers. None has landed, so "0 landed" is accurate.
2. **"Cost growing" does not describe this chain.** The trip came from story count alone. Two of the five stories are
   structural, not failures:
   - -3 is the planned libniji leg (a second repo);
   - -5 is a rebase forced by a merge conflict. A CI CONFLICT red is excused by `NOT_FAILURE_REDS`, but the rebase
     story the conflict creates still counts.

   Cost was at 45% of its threshold and legs at 50%.
3. **Leg 1's brief rested on two premises that were false when it was written:**
   - It was `Kind: ops`, which is admitted without a build role, yet its JOBS line asked for a libniji gate. The
     header validator passed it ("brief header valid").
   - It said "`records new` ... calls the service". Build hosts have no ops CLI and no ssh path to the ops host
     (#12752). The topology could have been checked before briefing.

   The coordinator's note to -2 repeated the first premise. It also asked -2 to write D-X.253, which breaks the holder
   rule leg 1 had just built. The coordinator later wrote "my note was wrong" (#12751). Together these produced the
   superseded libniji branch 11b848465, most of -2 ($1.20, no code) and review R1's blocking finding 1. Roughly $2 to
   $2.5 of the $9.04 was avoidable, measured from the run costs.
4. **"Agents never type a number" (leg 1, step 5) is not what ships.** The final flow is `ops reserve`, then
   `records new <kind> <id>` with the id checked against `.issued`, with CI's holder rule as the enforcement. This
   meets the owner's second option (the service tracks who holds each number), so no ruling is needed. The change
   should be stated in the handoff and the decision record, though, so nobody "restores" the typed-number-free design
   later.

## Defect found (blocks IDS-ISSUED-ONCE-3 as it stands)

Brief 1, step 3, said: "One holder rule, everywhere ... One function implements this, used by the xtask writer, ...".
What will ship is two different rules:

- `holder_problem` (liella-ops, CI and hand-back) accepts a number issued to any story in the continuation chain (X,
  X-2, X-3).
- The libniji writer (`xtask/src/records/mod.rs issued_to`, -3) accepts a line only when its story equals the current
  story exactly (`s == story`).
- `tools/sync_role.sh` (-4) deletes `.issued` whenever the role gets a new owner.
- `reserve.write_to_role` writes only to the role the story owns at the moment of reserving ("owns no role: not
  written to a role").

What follows from this:

- A continuation X-2 runs in a new role, so `.issued` is empty. Even if it were not, the line names X. So
  `records new` refuses X's number, though CI would accept it. Continuations are this project's normal shape: today's
  held list alone has LOCALE-FILES-TRUST at -8, TRUST-MSEAL at -3 and SEGMENT-GAPS-CLOSED at -3.
- A story that reserved while it owned no role, or any reservation made before the -4/-5 deploy, is refused the same
  way. No backfill exists.
- The agent's ways out are re-reserving, which leaves X's number cited but unwritten (the D-X.253 class this chain set
  out to remove), writing the record by hand, or the pending-record fallback.

Why it escaped: -3's review read only the libniji branch and -4's only the liella-ops branch. The divergence sits on
the seam between the two repos, so it is a true review escape for the freeze review's count.

Systemic fix (one rule, enforced by construction): make `.issued` a projection of the database, not an append log.
On every `sync_role.sh` (and from `ops reserve` mid-run), write the live, unretired ids issued to the owner's whole
chain (`chain_base`), each line naming the current owner. The writer then needs no chain logic, and its exact match
becomes correct. A reservation made before a story had a role, or before the deploy, appears at the next sync. The
append-over-ssh path in `write_to_role` reduces to "re-project". The cost is one small file write per sync over the
ssh session already open. `.issued` is not a trust boundary: CI's `holder_problem` remains the enforcement, so a
tampered `.issued` can make the writer accept a number, but cannot land it.

## Processes due for a rethink

1. **Tripwire story count (owner ruling #8157).** Five stories is a weak signal on its own when cost and legs are at
   about half their thresholds and a gain was measured. This review (opus, up to 60 calls) costs a third to half of
   the chain it reviews, and it holds -5, the chain's only path to landing. Two options:
   - do not count a story that only resolves a merge conflict, or a sibling leg in another repo, as a "story" for the
     trip;
   - when only the story count tripped, run a digest line or a short Sonnet pass instead of this review.

   The rule is the owner's, so this needs a ruling.
2. **Brief validation does not check that the admission can do what the brief asks.** A `Kind: ops` brief whose JOBS
   or steps name a libniji gate or cargo should fail the header check, or be split at submission into an ops leg and a
   code leg.
3. **Sequential "next free" numbers chosen in parallel branches still exist elsewhere.** The ops DB migration version
   clashed exactly as leg 1 predicted (#12747: "if another branch also adds v27, renumber at landing"). That cost -5, a
   whole story. Two fixes:
   - a `SCHEMA` series in `ops reserve` (reuses the primitive this chain built);
   - migrations keyed by name with an applied-set table.

   Either removes the class.
4. **Impact entries for correctness carry no direction.** Either document `"direction"` in thread_common's END OF RUN
   shape, or have handback-check warn when a numeric correctness entry lacks it. Otherwise correctness chains always
   look gainless to the tripwire.
5. **Reviews of a two-repo change are split by repo.** When one story's contract spans liella-ops and libniji (here:
   the holder rule), at least one review round should read both branches together.
6. Resolved already: review R2's CHANGES on -4 came from the stale-head record check (#12775). REVIEW-HEAD-AND-NOTES
   in the 10:00Z batch addresses it.

## Cost against gain

- Cost: $9.04, about 86 agent-minutes, 4 runs, 2 reds. One red was a refusal: the agent tried `pkill -f`, which the
  rules forbid, inside a compound command, and its REFUSED line named only the `pkill`. The other red was review R1.
  Review runs come on top.
- Measured, not landed: 3/3 replayed clashes red at hand-back; 11/11 plants on `records new`; ops tests 1343 → 1349.
- Landed, outside the chain: the D-X.253 record, the one cited-but-unwritten id this chain found, landed through its
  holder TRUSTED-FILES-DESIGN-2 (06:37Z) from -2's draft.
- Not measured: how much each clash cost. Three hand-fixed CI holds in two days is the known rate; the cost of each
  hold was not measured.
- Remaining to land: -5 (mechanical, Sonnet), the `.issued` projection fix, then unhold -3. That is about two more
  small legs.

## Recommendation

Continue with a named change:

1. Run -5 as briefed (merge only).
2. Add the `.issued` projection (above) as a small ops leg, or a step on -5 if the coordinator prefers one leg. Test
   it with X-2 writing X's number and with a reservation made before a role existed.
3. Unhold -3 only after that is deployed. -3 itself needs no change.
4. Close the chain once -3 lands. Any further work on this theme needs a new defect, not a continuation.
