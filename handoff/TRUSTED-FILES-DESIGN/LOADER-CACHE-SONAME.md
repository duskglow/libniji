# LOADER-CACHE-SONAME: TF-4 of TRUSTED-FILES-DESIGN

Id: LOADER-CACHE-SONAME
Kind: code
Size: S
Stacks-on: LOADER-FILES-TRUST
Premise: docs/plans/TRUSTED-FILES-DESIGN.md (D-X.253 proposed; owner rulings R1-R6 in its section 8 decide whether this story runs as written). Design section: 4 (binding guard).
Clean room: kernel interfaces from their documentation only; no other C library as reference.

## The change

On a cache hit, compare the found object's DT_SONAME with the name looked up: equal, or the name plus '.' and more (development links), or no DT_SONAME -> use; else skip the entry, continue the search, report. Differences row (ruling R3: no compat option, reason stated in the row).

## Proof

A cache from our ldconfig with two entries swapped -> each name binds the right object via the default directories, one record each; development-link and no-DT_SONAME entries still resolve via the cache.
Plants through `cargo xtask plants` on each new clause.

## Cost

Start-up rows: one compare per object found through the cache.
