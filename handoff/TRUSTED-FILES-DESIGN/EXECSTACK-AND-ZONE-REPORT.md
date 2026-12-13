# EXECSTACK-AND-ZONE-REPORT: TF-6 of TRUSTED-FILES-DESIGN

Id: EXECSTACK-AND-ZONE-REPORT
Kind: code
Size: XS
Stacks-on: TRUST-REPORT
Premise: docs/plans/TRUSTED-FILES-DESIGN.md (D-X.253 proposed; owner rulings R1-R6 in its section 8 decide whether this story runs as written). Design section: 2 F3/F8, 5.
Clean room: kernel interfaces from their documentation only; no other C library as reference.

## The change

The execstack allowlist keeps its rule (now the shared verdict) and reports an ignored fragment or directory. The default zone file (/etc/localtime, the default zone directory) takes the verdict in read_open (fstat already there); TZ=:file owned by the real user stays accepted.

## Proof

Fragment mode 0666 -> the object is still refused, one record. A world-writable zone file at the default path (under a prefix) -> the unreadable-zone result, one record.
Plants through `cargo xtask plants` on each new clause.

## Cost

None measurable (no added system call); show the tzset row unchanged.
