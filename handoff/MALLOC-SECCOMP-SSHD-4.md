# MALLOC-SECCOMP-SSHD-4: the start-up node read cut, the limit row moved, the image login proved

Branch `task/malloc-seccomp-sshd-4` (on `task/malloc-seccomp-sshd-3`; the chain is from `next` at 4695df006). Report:
`handoff/reports/MALLOC-SECCOMP-SSHD-4.json`. Design, measurements and plants of the earlier legs:
`handoff/MALLOC-SECCOMP-SSHD.md`, `-2.md`, `-3.md`.

## What this leg did

- Step 0 on the inherited head a4e8a1cfc (mei, s1): clippy and `cargo xtask static` clean.
- The red (`startup_instr_c` 2314 > 2155 on keke, the train's a4e8a1cfc). The row's program is the static
  `cbench_startup` (its child is `/proc/self/exe`), whatever the row's old "dynamic" text says. I built both trees
  on mei, linked them with `cargo xtask startup-pair`, and ran the identical programs on keke (AMD EPYC 7551,
  the row's CPU), 3 rounds each, exact: merge base 2153, inherited head 2342 (+189).
  Attribution from the head's disassembly: prlimit64 read about 19 user instructions; get_mempolicy (zeroing the
  128-byte mask, the setup, the generic entry, the error test) about 30; **counting the 1024-bit mask (an SSE2 bit
  count over 16 words) about 147**; the stores about 7.
- The cut (c6cbcf503): `raw::allowed_node_count` answers only 1 or 2 ("more than one node?", all
  `Heap::decide_topology` uses). It ORs words 1 to 15; when they are zero (every node below 64), word 0 alone answers.
  A node at 64 or above takes a cold walk (`one_or_more_high_nodes`) that stops at the second set bit. Both calls
  stay in the start code. keke, the same pair procedure: 2153 -> 2235 (+82). The rest is the two system calls
  and a 1024-bit mask. A 64-bit first mask with an EINVAL retry would save about 25 more, but no host here could
  run the retry path, so no test could prove it. Not done.
- `bench/instr_limits.tsv` `startup_instr_c` (EPYC 7551): 2155 -> 2237 (+82, the measured residual, the
  reason text as the brief gave it).
- Coordinator note (1), where to measure: I took neither of the note's two ways. I measured on keke itself
  without a keke role: the programs were built and linked on my role (mei) and run on keke. The CI's own check, rerun
  on keke from a staged bench (`cargo xtask bench --stage --only cbench_startup` on mei, then
  `./xtask-bin bench --no-build --staged --counters --only cbench_startup` on keke): `startup_instr_c` 2206
  (limit 2237), all 12 budgets met. That agrees with the train's figure minus the cut (2314 - 107 = 2207).
- Coordinator note (2), the image proof on kanon (this code, Debian-layout products of c6cbcf503: libc.so.6 sha256
  58fe4ebd..., ld.so 44961bb6..., written into a copy of yohane.img with debugfs; Yohane's harness files read
  only, port 10522, our own directory, removed after). control (the image as built): "Connection closed",
  sshd: "assemble_algorithms: macs: memory allocation failed [preauth]". fixed: `LOGIN-OK`,
  `uid=0(root)`, "Accepted publickey for root", user child, session, clean disconnect; no fatal or allocation
  failure in the DEBUG3 log. (testdisk.py's "ssh login" PASS is no evidence: the step pipes through `tail`, so it
  passes on the control too.) Log: kanon `~/logs/malloc-seccomp-sshd-4-vm.log`.

## Every number this change moves, and the row that holds it

- `startup_instr_c`, EPYC 7551: +82 against the merge base. Row moved 2155 -> 2237 (rulings #8968/#8983).
- `startup_instr_printf` / `setloc` / `wctype`, EPYC 7551: about -145 against the merge base (keke pair: 64883 ->
  64743, 60927 -> 60779, 61401 -> 61256; the first heap slow path no longer makes the two calls). Rows 73600 /
  69800 / 70900 not touched (never loosened; lowering them is the train's).
- `startup_kinstr_c`: no limit row (`startup-pair` judges it within 1%: mei pair -2636, base max not exceeded).
- Start-up system calls: +2 per start (prlimit64, get_mempolicy). DYN-START-RING bounds +1 each since ff3cf17af
  (D-3.27); this leg adds no call.
- Layout (mei, fast profile, `layout-bins.tsv`): `runtime::start` 5850 -> 5967 bytes against the merge base (the
  last leg's inlined count had it at 6840); `raw::allowed_node_count` 287 bytes, new, in bin 0; bin 0 total 60828
  -> 60730, bin 1 62407 -> 62453, bin 2 63227 -> 63243.

## Jobs (final code; the last commit only changes handoff/)

- mei `malloc-seccomp-sshd-4-gate` (direct gate, c6cbcf503): rc 0, conformance 60 passed. FULL is the train's.
- mei `malloc-seccomp-sshd-4-plants2` (`handoff/MALLOC-SECCOMP-SSHD-4/plants.txt`, 5 plants): 5 of 5 CAUGHT; results in `handoff/MALLOC-SECCOMP-SSHD-4-plants.txt`.
  plants (the first run) had 4 CAUGHT plus first-word-one-product WARN-NO-MSG. The products build refused that
  mutant: trace-at-build answers two nodes, and a heap that then reads no node fails the trace check. Its msg now
  names that refusal.
- mei `malloc-seccomp-sshd-4-startup` (section 9: `cargo xtask test`, full-profile `so` + `hot_text_products`).
- keke `malloc-seccomp-sshd-4-instr` (the staged instr check above): rc 0.
- kanon `malloc-seccomp-sshd-4-vm` (the image proof above): rc 0.

## Not to redo

- The attribution and the cut. The image proof on this code. The merge base's products are in mei RAM
  (`/mnt/zram/claude/MALLOC-SECCOMP-SSHD-4/base`) until the RAM sweep.

## Exact next step

None for this story when the jobs above are green: land the chain (MALLOC-SECCOMP-SSHD, -2, -3, -4) together.
