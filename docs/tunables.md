# Tunables (`GLIBC_TUNABLES`)

Spec §1.8; decision D-1.8 (policy R15-6, LEGACY-TUNABLES-POLICY, 2026-10-23); code
`crates/core/src/config.rs`; tests `s1_8_c_0`, `s1_8_c_0_syntax`, `s3_2_c_1`.

`GLIBC_TUNABLES=name=value:name=value` is read once at startup, before any user code runs.
libniji parses the whole syntax as glibc 2.39 does (black-box probes on the host glibc,
2026-10-23), honours the entries that map to a libniji setting, and ignores every other entry
silently. Each tunable also has a `niji.*` name (a libniji extension; glibc ignores those names).

## Secure mode

In a secure-execution process (`AT_SECURE`) no tunable is honoured and the variable is removed
from the environment at start (`spec/security/threat-model.md`, the `GLIBC_TUNABLES` row and
loader rule 1; phase 14 applies the same rule in the dynamic loader).

## Honoured

| Name (alias) | Range | Effect |
|---|---|---|
| `glibc.cpu.hwcaps` (`niji.cpu.hwcaps`) | comma list | `-AVX2`, `-ERMS` forbid those machine paths; `AVX2`, `ERMS` ask for them (used only when the CPU has the feature, otherwise refused). The 2.26-era `_Usable` suffix is accepted. `SHSTK` (exactly) asks for the user shadow stack: enabled at start-up when the program and every start-up object are marked for it and the CPU and kernel have it (D-21.6); `-SHSTK` or no item, off (the default). Other items are ignored |
| `glibc.cpu.x86_shstk` (`niji.cpu.x86_shstk`) | `on`, `off`, `permissive` | With `hwcaps=SHSTK` (D-21.6): `off` vetoes it; `on` keeps it on when a `dlopen`ed object is not marked (by default that `dlopen` fails); `permissive` turns it off for such an object and does not lock it. Exact lower-case spellings; the last entry counts |
| `glibc.cpu.x86_rep_movsb_threshold` (`niji.cpu.rep_movsb_threshold`) | 0x100 and up | bytes from which copies use `rep movsb` |
| `glibc.cpu.x86_rep_stosb_threshold` (`niji.cpu.rep_stosb_threshold`) | 1 and up | bytes from which fills use `rep stosb` |
| `glibc.pthread.rseq` (`niji.pthread.rseq`) | 0 or 1 | 0: threads register no rseq area (§22.9) |
| `glibc.malloc.perturb` (`niji.malloc.perturb`) | 0 to 255 | `M_PERTURB` of the C `malloc` family (§3.2); wins over `MALLOC_PERTURB_` |
| `niji.malloc.keep_empty_slabs` (libniji only) | 0 to 256 | empty slabs (256 KiB each) a heap shard keeps resident after their blocks are freed, default 4; past that, each slab that empties gives the pages of the oldest resident one back to the kernel. 0 returns every emptied slab at once; a larger value trades resident memory for fewer page faults when memory is reused. Read at start-up (D-3.33) |
| `niji.malloc.keep_large_bytes` (libniji only) | 0 to 2^40 | bytes of freed large blocks (the ones with a mapping each) the process keeps for reuse, default 16 MiB; with more than four threads alive, a quarter of the value per thread. A kept block its thread leaves unused for 64 large allocations and frees goes back to the kernel. 0 returns every freed large block at once; a larger value trades resident memory for fewer page faults when large blocks are reused. Read at start-up (D-3.13) |
| `niji.malloc.handover_large_bytes` (libniji only) | 0 to 2^40 | bytes of an exiting thread's kept large blocks handed over to the next large allocation of any thread, default 2 MiB, within `niji.malloc.keep_large_bytes`; a handed-over block left unused for 64 large allocations and frees of the process goes back to the kernel. 0 returns every exiting thread's large blocks at once; a larger value trades resident memory after threads exit for fewer mappings when threads come and go. Read at start-up (D-3.13) |
| `glibc.rtld.optional_static_tls` | 0 and up | bytes of static TLS room every thread keeps for `dlopen`ed objects that need it (initial-exec, `DF_STATIC_TLS`): the room is this value plus 1200 bytes, 512 + 1200 = 1712 bytes by default, as on the reference (objects without `DF_STATIC_TLS` take none, their blocks are made per thread on first access). Read at start-up only when `GLIBC_TUNABLES` names it (D-27.94) |
| `niji.compat.no_classed_swap` (libniji only) | 0 or 1 | 1, or not set (the default, ruling #3434): the classed entries keep the file's SSE2 page; no page swap at start-up, so debuggers, profilers and core files see the code that runs. 0: on the AVX2 class the AVX2 page is swapped in at start-up (COMPAT-20, D-4.53) |
| `niji.compat.execstack` (libniji only) | 0 or 1 | 1: the dynamic loader accepts a program, start-up dependency or `dlopen`ed library whose `PT_GNU_STACK` asks for an executable stack, and makes the main stack and the library-made thread stacks executable, as glibc does; 0 or not set (the default): such objects are refused unless listed by their resolved path in a root-owned fragment, `/etc/niji/execstack.d/*.conf` or `/usr/lib/niji/execstack.d/*.conf` (COMPAT-19, D-27.66, D-27.102) |

The ranges are the ones the host loader lists (`ld.so --list-tunables`). libniji's own
`ld.so --list-tunables` lists the `niji.*` names above with their ranges and current values (D-27.88).

## Ignored

Every other name, silently: the rest of the 41 tunables glibc 2.39 lists (`glibc.malloc.*`
arena, tcache, threshold and `check` settings, `glibc.elision.*`, `glibc.rtld.*`,
`glibc.mem.*`, `glibc.gmon.*`, the other `glibc.cpu.*` and `glibc.pthread.*` entries) have no
neutral meaning in libniji's design (D-3.4 for the allocator), and unknown names are ignored by
glibc too. Phase 14 and later stories add a row here when a tunable gains a meaning.

## Syntax (probe-settled)

* Entries are separated by `:`; a value runs from the first `=` to the next `:`.
* An entry without `=` is skipped, except the last: when the text after the last `:` has no
  `=` (`a=1:`, `a=1:b`, `:`, `foo`), the whole string is malformed and nothing is honoured.
  An empty string sets nothing.
* A number: spaces or tabs, an optional `+`/`-`, then `0x`/`0X` and hexadecimal digits, `0` and
  octal digits, or decimal digits. The digit run may be empty (`=`, `=+`, `=0x` read 0).
  Anything after it (`5x`, `7 `, `09`, `0xg`; also a newline, vertical tab or carriage return
  in place of the leading blank) or a value above 2^64 - 1 makes the value malformed.
  `-0` reads 0; any other negative value is out of range (`perturb=-1` and
  `x86_rep_movsb_threshold=-1` were ignored without a warning).
* A malformed or out-of-range value is ignored; a later valid setting replaces an earlier one.
* Names are case-sensitive.

Not probed (the model above is assumed): a form feed as the leading blank, a sign before
`0x`, a value containing `=`.

## Differences

* glibc writes `WARNING: ld.so: invalid GLIBC_TUNABLES ...: ignored.` to standard error for a
  malformed string or a malformed value of a name it knows (static programs too); out-of-range
  values are silent. libniji writes the same lines (ruling #1096, TUNABLES-WARNING:
  `niji::config::warnings`, one line per malformed value of the 38 numeric names, or one
  line for a malformed string; none in secure mode, as glibc). A dynamic program started by
  another `ld.so` gets that loader's lines only.
* glibc applies a CPU-dependent minimum to `glibc.cpu.x86_rep_movsb_threshold` above the listed
  0x100 (0x100 itself was not taken on the probe host, 0x1000 was). libniji takes the listed
  range; the threshold chooses between two correct copy paths, so only timing can differ.
