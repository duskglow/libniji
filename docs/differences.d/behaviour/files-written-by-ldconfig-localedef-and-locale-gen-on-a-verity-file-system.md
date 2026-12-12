---
order: 3330
---
area: Files written by `ldconfig`, `localedef` and `locale-gen` on a file system with fs-verity enabled
libniji: Each file is written to a temporary name, synced, sealed under fs-verity (SHA-256, 4096-byte blocks) and renamed into place, so it cannot be opened for writing afterwards (an in-place rewrite fails with `EPERM`) and a block that was corrupted on disk reads as `EIO`, or `SIGBUS` through a mapping, instead of as altered bytes. Sealing is best effort: when the file system, the file or the kernel does not allow it, or the request fails for any reason, the file is renamed into place unsealed and the write succeeds. No compatibility option: every writer libniji ships replaces files by rename, so none needs an in-place rewrite, and the protection is the point; no tool is known to rewrite these files in place (open question Q2 of the design), and one that does would need to write a new file and rename it over the old one, as the writers here do.
glibc: The files are ordinary files; they can be rewritten in place and a corrupted block is read as whatever bytes are on disk.
decision: D-X.255
clauses: `s31_2_g_2`
