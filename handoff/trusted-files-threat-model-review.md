# TRUSTED-FILES-THREAT-MODEL-REVIEW handoff

Branch: task/trusted-files-threat-model-review (from next 21ea6535b). Planning only; no code, no jobs.

Output: docs/plans/TRUSTED-FILES-THREAT-MODEL-REVIEW.md (findings RV1 to RV19, conflicts K1 to K5) and 14
text-only fixes to docs/plans/TRUSTED-FILES-THREAT-MODEL.md (listed in the review's section 4).

Unhold: TF-4 now. TF-3 and TF-5 wait for one coordinator decision: a single namespace rule in niji-trust
(RV1 to RV3; recommendation: #12447's `unmapped_owner`, admitted only when the overflow uid is outside every
`uid_map` range, secure processes excluded, M2's loader owner `None` when it is the overflow uid, G1 dropped).
TRUST-MSEAL waits for its brief to take G2's scope (RV19).

Decisions in force: none made here (review only). The RV2 range test also applies to
task/execstack-and-zone-report-4 (time.rs `unmapped_owner`) before it lands.

Open: K1 to K5 for the coordinator or owner (namespace rule, F8's own `Who`, R5 count bound, G4 now, R2 and the
per-`dlopen` cost).

Do not redo: the code facts in the model's section 0 were re-checked (reader lifetimes, trust-open rows, marker
`O_NOFOLLOW`, `dlopen` maps the cache per call).

Next step: the coordinator rules on RV1 to RV3 and amends the TRUST-MSEAL brief; then amend the model's M2, A5
and G1 with the one-line fixes RV1 to RV3 give.
