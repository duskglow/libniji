# spec/errno: the Linux UAPI error numbers

`asm-generic/errno-base.h` and `asm-generic/errno.h`, verbatim from the Linux UAPI headers of linux-libc-dev
6.8.0-151 (the build hosts' kernel headers; normative kernel ABI, OD-2). License: their own
SPDX line (GPL-2.0 WITH Linux-syscall-note).

`cargo xtask errno-gen` reads these copies by default and writes `crates/kernel/src/errno_list.rs`;
`errno-gen-check` (in `cargo xtask static`) fails when that file differs from what they give. A kernel that adds
an error number: copy the new headers here, run `cargo xtask errno-gen`, commit both.
