---
section: contributors
---
- **Differences from glibc are one file per row (D-X.194):** a new difference is a fragment
  `docs/differences.d/<table>/<name>.md` (`docs/differences.d/README.md`); `docs/differences-from-glibc.md` is
  generated from the fragments by the merge train and is no longer edited by hand. Two changes that each add a
  difference now merge without a conflict. Six rows listed under "Candidates for cleanup" with five columns now appear
  in the Behaviour table, where their last column shows.
