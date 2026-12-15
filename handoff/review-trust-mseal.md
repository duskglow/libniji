# REVIEW-TRUST-MSEAL hand-off

Branch: task/review-trust-mseal (planning, no code). Deliverable: plan/reviews/REVIEW-TRUST-MSEAL.md.

Verdict: continue with a named change. Split the shared seccomp_mode speed-up out of TRUST-MSEAL-4 and land it as
a gain of its own. Sealing does not land until its sealed path runs on a 6.10+ kernel without a filter in our own gate.

Evidence gathered (do not redo):
- `runs` rows for TRUST-MSEAL*: $8.39/$3.01/$5.82; 248/87/167 calls; run 4 admitted at 13:43:59Z, tripwire at 13:44:30Z.
- runs.impact holds 8 rows (5 measured); none is a gain.
- Reds: run 1 umask fixture (#12795); run 3: gate2/3/4 rc 143 mid pass 2 on keke (job logs trust-mseal-3-gate{2,3,4}
  end after "pass2: N test binaries copied"; no failing test).
- Kernels: chisato 7.0.14-pve, LXC, Seccomp 2, 1 filter; keke 6.8.0-151-generic, KVM guest, Seccomp 0.
- next: system::seccomp_mode reads /proc/thread-self/status in 512-byte chunks through the per-byte StatusField::feed.
  Used by aio and trust_report.
- C.utf8 on chisato and keke: 12 category files.

Not read: the aqours inbox messages on mseal (05:15Z, 05:45Z). My brief does not name them, so they count as the
coordinator's material.

Open (owner/coordinator): RULING lines in the hand-back (6.10+ lab kernel; no landing of sealing before that; the
kit's bar and kernel counts). Next step: none for this story; the coordinator acts on the report.
