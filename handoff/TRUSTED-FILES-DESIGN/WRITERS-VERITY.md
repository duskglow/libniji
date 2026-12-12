# WRITERS-VERITY: TF-7 of TRUSTED-FILES-DESIGN

Id: WRITERS-VERITY
Kind: code
Size: XS
Stacks-on: -
Premise: docs/plans/TRUSTED-FILES-DESIGN.md (D-X.253 proposed; owner rulings R1-R6 in its section 8 decide whether this story runs as written). Design section: 4 (fs-verity).
Clean room: kernel interfaces from their documentation only; no other C library as reference.

## The change

ldconfig/sysfs.rs replace_file (shared by ldconfig, localedef, locale-gen): after fsync, reopen the temporary file read-only and FS_IOC_ENABLE_VERITY (SHA-256, 4096) before the rename; EOPNOTSUPP/ENOTTY/EINVAL -> go on without. Readers unchanged.

## Proof

Default file systems: the existing ldconfig and localedef tests unchanged. Verity file system (an ext4 image with -O verity, ruling R6; otherwise SKIPPED with the reason): the new file has STATX_ATTR_VERITY and refuses an open for writing.
Plants through `cargo xtask plants` on each new clause.

## Cost

None at read time; the writers' instruction counts before/after.
