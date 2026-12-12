# LOADER-FILES-TRUST: TF-3 of TRUSTED-FILES-DESIGN

Id: LOADER-FILES-TRUST
Kind: code
Size: S
Stacks-on: TRUST-REPORT
Premise: docs/plans/TRUSTED-FILES-DESIGN.md (D-X.253 proposed; owner rulings R1-R6 in its section 8 decide whether this story runs as written). Design section: 2 F1/F2, 4, 5.
Clean room: kernel interfaces from their documentation only; no other C library as reference.

## The change

The loader's preload file (boundary/src/ld/entry.rs) and cache (image.rs read_cache) through open_trusted, fstat in place of lseek; Ignored = today's absent/inconsistent path, plus the report. A cache that fails its parse is reported too (an empty or missing file is not).

## Proof

Extend the rule-5 cache corpus: mode 0666, a FIFO, a directory at the path, a user-owned cache under a secure program -> start from the default directories, one record. Preload file mode 0666 -> nothing preloaded, one record.
Plants through `cargo xtask plants` on each new clause.

## Cost

Start-up rows before/after: expected +720 kernel instructions (fstat for lseek, kernel 6.8) and +-0 user per dynamic start; dlopen rows. Ruling R2 accepts the kernel cost.
