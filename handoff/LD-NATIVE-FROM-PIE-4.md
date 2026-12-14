# LD-NATIVE-FROM-PIE-4: handoff (closes the chain; continues handoff/LD-NATIVE-FROM-PIE-3.md, -2.md, LD-NATIVE-FROM-PIE.md)

Branch `task/ld-native-from-pie-4` (on `task/ld-native-from-pie-3`, origin/next 4debe9e83 merged in by -3). Role
keke:~/w/n1. Job scripts in keke:~/work/LD-NATIVE-FROM-PIE-4/ (startcount.sh, measure.sh, eq.sh, relsyms.py,
relstr.py, stepcount.c, fold.py); release RAM copies in keke:/dev/shm/claude/LD-NATIVE-FROM-PIE-4/startcount/{base,branch}.

## Outcome: closed as evidence (ruling #12421); no code lands

The interpreter's prefix as link-time data (D-27.121 on this branch) costs **+33 user-mode instructions per process
start** (/bin/true), and no record design can reach the bar (<= 0 against next): base reads the preload and cache
paths as compile-time constant slices, and any run-time record costs a few instructions per accessor. The gain is
82-97 CPU-s per native interpreter build (D-27.121), the project's only, while the cost falls on every process start
of every user. Revive only with a design that keeps those paths compile-time constants in the shipped interpreter.

## Measured (release products, `perf stat -e instructions:u -r 50`, keke, head 7c3f41df9 against base 4debe9e83)

| job | product paths | base | branch | delta |
|---|---|---|---|---|
| ld-native-from-pie-4-count2 | `.../base/target/niji` vs `.../branch/target/niji` | 168965-168966 | 169125-169126 | +160 |
| ld-native-from-pie-4-count3 | equal-length copies `.../eq/A`, `.../eq/B` (3 rounds) | 168132-168133 | 168165-168167 | **+33** |

- The earlier legs' +300/+214 (and count2's +160) included a measurement artifact: the branch's product directory
  name is 2 bytes longer than base's, and the loader copies those paths (`--library-path`, argv[0], each candidate
  path). In count2's single-step profile it shows as memmove +64, c_string +13, expand +12, search +14. Compare
  start-up of two trees only from product paths of equal length.
- Single-step profile at equal paths (+34 in the image): `link::finish` +17, `entry::run` +13 (the run-time
  `preload_path()`/`cache_path()` slicing of the record), `expand` +2, `move_sse2` +2, `link` +2, `search` -2;
  `X86_64::apply` moved address only (+990/-990).
- Relocations: 249 relocated slots and `.got` 0x1e8 in both trees (the relocated-slot symbol diff is empty).

## Done in this run

- Step 0: clippy and static green on the inherited head 36b3ff38d (job ld-native-from-pie-4-static0).
- The -3 grouping red: known-red #136 (products view trace), fixed on next by PRODUCTS-VIEW-TRACE-NAMESPACE (cf9de70b6,
  after this branch's base); coordinator note: not this story's. It is still the one red of this head's direct gate.
- 7c3f41df9 (-2 handoff step 2): `Arch::SYSTEM_DIRS` is an `arch::DirList` (one byte string of length-prefixed
  directories, built by the const fn `dir_list`): no pointer table, so the 4 relocated words are gone. The
  `__niji_ld_prefix` GOT slot went with -3's removal of the entry check (`.got` equals base). Test: search_cache's
  `system_dirs()` decodes the list and pins it to the reference's `ld.so --help` path.
- Plants: handoff/LD-NATIVE-FROM-PIE-4-plants.txt (15: -2's ten, -3's two with the break plant's pattern updated,
  three for DirList; over 8 because it is the chain's whole set on its final head).

## Not to redo

- The DirList change is a stand-alone way to keep a constant string list free of relocations; if the chain is
  revived, keep it. It does not help next on its own (per -2's relocation diff, next's `PREFIX == "/"` branch reaches each string by `lea`).
- -2's `#[inline(never)]` on `in_dir` (vtables again, measured worse).

## Next

None: the chain is closed (#12421). A revival needs a prefix design with zero run-time reads in the shipped
interpreter (e.g. only the native-pass and ldso-trace interpreters read a record, the shipped one keeps constants),
measured from equal-length product paths.
