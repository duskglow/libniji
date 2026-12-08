# COMPAT19-ALLOWLIST handoff (leg 1 of the run; continue with the next step below)

Branch `task/compat19-allowlist` (from origin/next 913761575), code head e47fce252 (WIP commit). Role shiki:~/w/sh1.
Brief: ~/state/briefs/COMPAT19-ALLOWLIST.md (build the registered COMPAT-19 allowlist exactly as the row words it).

## Done (e47fce252; clippy -D warnings clean, `cargo test -p niji-ld --lib exec_list` 6/6: job compat19-allowlist-check2)
* `crates/ld/src/exec_list.rs` (pure, unit-tested): dirs (`VENDOR_DIR`, `ADMIN_DIR`, NUL-terminated),
  `trusted(uid, mode)` (uid 0, no 0o022), `is_fragment_name` (`*.conf`, no leading dot), `dir_of`, `LineMatch`
  (streamed exact line match; no trim, no comments, `\r` not stripped), `EnvValue` (first `LD_DEBUG=` in an environ
  block), `debug_asks` (`execstack` or `all`, separators `,` `:` space).
* `crates/boundary/src/ld/exec_stack.rs`: `Mapped::{Fd(fd), Program(path)}`, `listed(obj, secure)` (cold): secure ->
  no; object = the open file (fstat; `/proc/self/exe` for a kernel-mapped program; `Program(p != 0)` = `ld.so PROGRAM`,
  answered by `PROGRAM_ACCEPTED`, set in `program_accepted` from `program_by_view`), regular + trusted; resolved path =
  readlink of `/proc/self/fd/N` or `/proc/self/exe` (< PATH_MAX), lstat of it must be the same dev/ino; its directory
  stat'ed (dir + trusted); then admin dir fragments (if the dir is trusted), then vendor fragments (if trusted) whose
  name has NO entry of any kind in the admin dir (`newfstatat NOFOLLOW != -ENOENT`; a mask needs no trust). Fragment:
  `openat(O_RDONLY|O_NOFOLLOW|O_NONBLOCK)`, regular + trusted. Scratch buffers in one 8 KiB anonymous mapping (dlopen
  may run on a small thread stack). Last accepted (dev, ino) cached: a start dependency is checked twice (candidate,
  map), logged once. Log line (LD_DEBUG read from `/proc/self/environ`, only after an acceptance):
  `ld.so: execstack: <path>: accepted, listed in <dir>/<name>\n` on stderr.
* Hooks: `exec_stack_accepted(ld, secure, obj)` = tunable (sets `EXEC_STACK`, as before) else `listed` (sets bit
  `EXEC_STACK_LISTED` = 0x80 in `entry::SHSTK_WANTED`); sites entry.rs `run` (`Mapped::Program(path)`), image.rs
  `program_by_view` (`program_accepted(.., fd32)`) and `view_candidate` (`exec_stack_candidate(fd32, ..)`), link.rs
  `exec_stack_dependency` (`Mapped::Fd(fd)`), dlopen.rs `exec_stack_accepted(fd32)` (tunable || listed).
* Start with libniji's libc, zero cost (ruling #6941): link.rs's existing `if shstk == 0 { None } else {..}` now calls
  cold `start_rare(objs, syms, sp, page, code)`: bit set -> `exec_stack::listed_at_start` (main stack via auxv from
  `sp` + lookup and call of a start object's `__niji_stack_exec`; safe before libc init: futex lock, flag, empty list),
  then `shstk_decide(code & !0x80)`. dlopen.rs masks the bit before `mode_of`. EXEC_STACK stays tunable-only.
* Refusal text (`niji_ld::dlopen::exec_stack_ways!`) and the test's `WAYS` now name both directories.

## Decisions in force (record as D-27.x rows: `ops reserve --story COMPAT19-ALLOWLIST D-27` first)
1. "their directories" = the directory holding the object (resolved) and the fragment directory itself; ancestors are
   not checked (RULING NEEDED, recommend as is: the row's words; ancestors of a root-owned dir need root anyway).
2. Debug variable = `LD_DEBUG=execstack` (also `all`), read only after an acceptance; other categories ignored
   (RULING NEEDED: new public interface; recommend `LD_DEBUG=execstack`).
3. Fail-closed details (local, one-line D-rows): symlinked fragments are not read (O_NOFOLLOW); any admin entry masks
   the same-named vendor fragment, trusted or not; untrusted dir -> its fragments ignored; no /proc -> no acceptance.

## Exact next step
1. Tests in `crates/ld/tests/exec_stack.rs` (extend; reuse `corpus`, `PROG`, `run`, `result`, `EXEC`, `PLAIN`,
   `WAYS`). Helper `in_ns(c, setup, argv, env) -> Option<Output>`: `unshare -rm --map-auto sh -c SCRIPT` with SCRIPT =
   `set -e; umask 022; mount -t tmpfs -o mode=0755 t $D/ns; mkdir $D/ns/{ue,we,ul,wl,obj}; mount -t overlay o -o
   lowerdir=/etc,upperdir=$D/ns/ue,workdir=$D/ns/we /etc; same for /usr/lib; mkdir -p /etc/niji/execstack.d
   /usr/lib/niji/execstack.d; chmod 0755 those; cp libx.so $D/ns/obj/` + setup, setup failures `|| exit 99` -> SKIP
   with the reason (no unshare/--map-auto/overlay), then `exec env -i VARS prog args`. ($D = corpus dir, created
   775 by umask: the object must live in `$D/ns/obj`, mode 0755.) Probed on shiki: userns ok, --map-auto ok (subuid),
   `chown 1:7` works inside, real-root files show 65534. Cases: vendor accepted (+ `LD_DEBUG=execstack` line on
   stderr); admin accepted (stderr empty); masked by empty admin file of the same name; untrusted: fragment chown 1,
   fragment g+w, object chown 1, object o+w, object dir g+w, fragment dir o+w (each refused); symlink: dlopen via a
   symlink with the resolved path listed -> accepted, symlink path listed -> refused, symlinked fragment -> refused;
   pattern lines `$D/ns/obj/*.so`, `.../libx.s?` -> refused, a file literally named `*.so` listed -> accepted;
   AT_SECURE: setgid copy (`chown 0:7; chmod 2755`) listed -> refused (skip unless the tunable is also ignored);
   start: program needing libx.so (copied to obj) -> runs, `EXEC` stacks (exercises `listed_at_start` with libc), and
   a `-z execstack` program run directly and via `ld.so PROGRAM`; normal start: `strace -f -e trace=%file` of PROG
   with no args has no `execstack.d` (positive control: the refused dlopen's trace has it).
2. Docs: COMPAT-19 row status (amendment implemented; cost unchanged), differences fragment
   `docs/differences.d/user-facing/objects-that-ask-for-an-executable-stack-pt-gnu-stack-with.md`, user docs (grep
   docs for `execstack`), `docs/release-notes.d/COMPAT19-ALLOWLIST.md`, D-27.66 amendment row(s).
3. Plants (`docs/plants.md` lines; `cargo xtask plants`): trust check off; mask ignored; secure ignored; symlink
   identity check off; trim of lines; start_rare not called; dir trust off.
4. Jobs: precheck; direct gate (`cargo xtask affected --run --base origin/next`); §9 start-up checks
   (`cargo xtask test`; `NIJI_FULL_PROFILE=1 cargo xtask so && NIJI_FULL_PROFILE=1 cargo test -p niji --test
   hot_text_products`); a start-up count vs base (pie0/pie3 instructions, as COMPAT19-STARTUP-ZERO's count4) to show
   no change; plants.

## Do not redo
Design probes above; the `early`-trampoline idea (rejected: changes data flow on the normal path); reading envp for
LD_DEBUG at start (List/LdEnv have no envp; adding a field costs a store per start).
