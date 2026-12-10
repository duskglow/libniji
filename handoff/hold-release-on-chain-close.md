# HOLD-RELEASE-ON-CHAIN-CLOSE (ops, liella-ops)

- Branch: liella-ops `task/hold-release-on-chain-close`, head a82a490 (on origin/main 1968749). This libniji
  branch carries only this page and the report json.
- Premise check (~/state/ops.db, read-only): LOCALE-SLOTS-GROWTH-6 was held on 11-18 04:44 until STARTUP-GOT-PAGE
  lands. The hold was re-pointed -2 ... -7 as the chain continued. The coordinator unheld it by hand on 11-20 07:16,
  and the chain was closed without landing at 07:21 (#6916). On origin/main, a hold whose X is closed without landing
  stays held for ever: the dispatcher only raises a normal "hold-until:<id>" alert. So the premise holds: release
  needs a human.
- Fix (ops/store.py apply_landing_holds, new _live_continuation and _release_unlandable_hold): X is closed without
  landing (not the "auto-close: ... landed" kind) or no longer exists. If no open later link of X's chain continues
  X (_later_link + _continues, the 11-22 rule), the hold ends with an unhold and a normal alert (source auto) naming
  both stories. It never closes, even for then=close, because no landing carried the work. A multi-story hold moves
  on to its next story with a normal alert. While a continuing link is open, the old behaviour stays: held, and the
  hold-until alert now names the live link.
- Tests: tests/test_hold_until.py covers four cases. The awaited story lands (existing tests, unchanged). Its chain
  closes: released, one alert, idempotent. then=close: released, not closed. Multi-story: moves on, then ends. The
  chain still open: held, asked once. Two existing tests were adjusted because they asserted the old "stay held"
  behaviour.
- Plants (scratch script; liella-ops has no xtask plants): 6/6 caught: revert-fix, chain-alive-ignored,
  never-release, multi-ends-at-once, continues-by-name-only, released-as-info.
- Full suite on chisato: `python3 -m unittest discover -s tests -t . -q`: Ran 950 tests, FAILED (failures=1). The one
  failure is test_flow_split.test_the_core_stays_short, already known.
- Open question for the coordinator: should an outside hold be re-pointed automatically to the live head while
  the chain goes on? It is not done here. `remove` re-points only holds from the same chain, and
  chain_continuation re-points all holds.
- Next step: the coordinator reviews and merges a82a490 into liella-ops main and records the infra change.
