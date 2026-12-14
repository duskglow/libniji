# TRUSTED-FILES-THREAT-MODEL (planning; no code)

Branch task/trusted-files-threat-model, from next d16b678de. One document: docs/plans/TRUSTED-FILES-THREAT-MODEL.md.
The probe script is in handoff/TRUSTED-FILES-THREAT-MODEL/ns-owner-probe.sh.

## What it is
The threat model that TF-3 LOADER-FILES-TRUST, TF-4 LOADER-CACHE-SONAME, TF-5 LOCALE-FILES-TRUST and TRUST-MSEAL are
reviewed against: assets and parties (section 1), attacker capabilities A1-A17 in/out (section 2), per-story closes /
mechanism / must-never / residuals X1-X7 (section 3), shared mechanisms M1-M7 (section 4), review checklist C1-C17
(section 5), and rulings G1-G4 and questions Q1-Q3 (section 6).

## Decisions in force
Owner R1-R6 (12-12); D-X.254 (verdict, open_trusted); D-X.271 (report markers in the private per-user directory).
Nothing here changes an owner ruling; G1 and G4 extend D-X.254 and need a ruling. G3 is the coordinator's call.

## Evidence gathered (do not redo)
- `unshare -r` probe on a lab host (kernel 7.0, nested user namespace): the host's root-owned /etc/ld.so.cache,
  C.utf8/LC_CTYPE, /etc/localtime and /dev/shm show uid 65534 inside. shiki is kernel 6.8, in the initial namespace,
  with protected_hardlinks=1 and protected_symlinks=1.
- Code facts: link.rs `finish` unmaps the start's cache and preload views. dlopen.rs `Env` maps and unmaps the cache
  per call. locale.rs `Glue::map` opens without O_NONBLOCK. No caller supplies `loader_owner` yet. The loader
  already fstats every candidate object (`open_candidate`).

## Open questions (section 6)
G1 static program owner in a user namespace (before TF-5); G2 TRUST-MSEAL scope (challenge to its brief); G3 real
user = AT_UID only when it equals AT_EUID; G4 secure-process owner check on cache-hit objects; Q1 distribution
ldconfig cache format on Yohane; Q2 in-place writers; Q3 R5 count bound.

## Next step
A fresh code reviewer reviews the document (the brief's bar). Then the coordinator takes G1/G4 (and G2's re-scope) to
the owner, amends the four briefs to cite section 5's checklist, and unholds them.
