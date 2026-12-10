# GO-TLS-EMPTY-IMAGE: PT_TLS with an empty image outside every segment (libniji#30)

Branch `task/go-tls-empty-image` (from origin/next 47b00a3c1). Role mei:~/w/s3.

## What changed

- `crates/ld/src/tls.rs`: new `image_within(m, loads)`, the one rule: the image check covers only the
  `p_filesz` bytes the loader copies; `p_filesz` 0 passes wherever `p_vaddr` points. `image_in_load` (the
  linked start in `link.rs`, dlopen's `place_tls`) calls it.
- `crates/boundary/src/ld/tls.rs`: `program_tls` (the start for a program without dependencies) calls the same
  predicate instead of its own copy of the rule.
- Unchanged: `p_memsz >= p_filesz`, power-of-two alignment and size overflow (`ltls::layout`, the surplus),
  and the refusal (same messages) for a non-empty image outside the segments. The static start (`rt::tls::InitialArea`)
  never had an image check (a gcc non-PIE static program already puts a `.tbss`-only PT_TLS past its segments).
- Every copy of the image reads `p_filesz` bytes and skips 0 (`fill_static`, `block_image`), so nothing reads at
  the unchecked `p_vaddr`. `dladdr.rs::tls_place` keys a lookup by bias + `p_vaddr`: for a non-PIE program at
  `p_vaddr` 0 the key is 0, the program's slot is recorded first, and a library's key is its own bias (never 0).

## Tests

- `crates/ld/tests/tls.rs`: `tls_image_check_covers_only_the_bytes_read` (pure), and
  `tls_empty_image_outside_segments_starts_and_image_refused` (PIE alone with `p_vaddr` 1<<40; non-PIE linked
  program with `p_vaddr` 0 plus a library at 1<<40, Go's shape; kernel-started and `ld.so PROGRAM`; the 8-byte image
  variants refused, status 127, same messages).
- `crates/ld/tests/dlopen.rs`: `s27_1_c_1_dlopen_tls_empty_image_outside_segments` (opened, reads 0, writes;
  8-byte image refused as `malformed ELF object`).
- Plants: `handoff/GO-TLS-EMPTY-IMAGE-plants.txt`, 6 of 6 CAUGHT (mei go-tls-empty-image-plants-2): each mutant
  (old rule; no check) caught by the dlopen test, the start test and the pure test separately. Gate (direct tier):
  8 suites, 425 tests, 0 skipped.

## Go reproducer

golang-go is installed on none of keke, mei, shiki, kanon (checked `command -v go`, `/usr/lib/go-*`, dpkg):
not run; the ELF tests above stand in (the linked case is the same header shape as the issue's).

## Open / next

Nothing open in this story. Not done (out of scope): a `dl_iterate_phdr`/`dlinfo` check for such a module.
