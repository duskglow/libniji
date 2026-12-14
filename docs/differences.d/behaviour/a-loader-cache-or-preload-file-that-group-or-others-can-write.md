---
order: 3341
---
area: The dynamic loader's `/etc/ld.so.cache` or `/etc/ld.so.preload` that group or others can write, that is not a regular file, that is too large (a preload file over 1 MiB, a cache over 64 MiB), or that none of root, the owner of the loader file, and (outside a secure process) the real user or an unmapped owner (shown as the overflow ID) owns
libniji: The file is ignored as if it were absent (the library search starts from the default directories, nothing is preloaded) and one report goes to the system log (`LOG_AUTHPRIV\|LOG_CRIT`, ident `niji-trust`; one per ignored file). The same goes for a preload file over 1 MiB or a cache over 64 MiB (reported as too large). A cache that is a regular file passing that test and fails its parse is reported too; an empty or a missing file is not. The test is the one the loader applies to its other trusted files, made on the `fstat` of the file already open (the `fstat` takes the place of the `lseek` that sized it); a FIFO is refused by its type without waiting for it. Gain: security (a file any local user can rewrite does not choose which libraries other users' programs load). No compat flag: the rule is a trust boundary shared with the loader's other trusted files (D-X.253), and a flag would reopen it
glibc: The file is read whatever its owner and mode (black-box probe)
decision: D-X.283
clauses: `no clause ID`
