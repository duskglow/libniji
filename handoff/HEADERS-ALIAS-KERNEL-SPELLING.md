# HEADERS-ALIAS-KERNEL-SPELLING (ruling #11780; follows HEADERS-MAP-ANON, libniji#33)

Branch task/headers-alias-kernel-spelling (stacked on task/headers-map-anon). Fix: every name of a macro-aliases.tsv
pair that the reference defines outright gets a macro-spellings.tsv row, so the generator defines it outright under the
emit-once guard (kernel-spelled names otherwise stay under #ifndef and loop with their alias). F_GETLK/F_SETLK/F_SETLKW
are one headers/macro-groups.tsv group keyed on F_GETLK. aliases-order-known.tsv (252 rows) is removed and aliases.py
has no allowance.

Evidence (black box, keke; probe scripts in the story's work directory, not in the tree): a matrix over the 253
(header, alias, target) triples of the old known list plus sys/mman.h MAP_ANON: preludes none / X as Y / Y as X / both /
Y as its decimal / Y as the kernel's text / X as the kernel's text; the kernel header absent, before, after; a postlude
of Y as the kernel's text. Per cell: which of the pair miss their value (-w), other errors, and the pair's `"N" redefined`
warnings under -Wall -Wextra -Wsystem-headers. Before: 2567 cells differ on the pair; after: 0 of 5086. Spellings: a
redefinition probe (`#define N <candidate>` after the header, no warning = token-identical) over literal forms of the
value and alias forms of the target; only names and warning presence are read, never header text.

Decisions in force: kernel text where the reference's equals it; else the reference's text the probe found; for
O_CLOEXEC, RLIM_INFINITY, S_IRUSR/S_IWUSR/S_IXUSR and _NSIG no literal candidate matched, so they use a text that is
neither the kernel's nor the decimal (0x80000, 18446744073709551615UL, 0400/0200/0100, (64 + 1)). All probe cells match;
only a program that writes the reference's exact (unknown) text would see a warning the reference does not give.

mman (coordinator note #11781): sys/mman.h then linux/mman.h 14 = 14 redefinitions, linux/mman.h then sys/mman.h
13 = 13, name for name (16 names in kernel text, 13 in the reference's probed text). s07.d/50-map-anon-order.py
compares these two orders and the fcntl.h/asm-generic/fcntl.h pair (F_GETLK group) live against the reference.

Not covered: whole-unit warnings for other names when a kernel header meets a libc header (about 2000 matrix cells,
other names than the pair: INADDR_*, SIG_*, O_*, ...). Same method applies per header pair (pairwarn + oracle).
Do not redo: the matrix, the spelling oracle results (in macro-spellings.tsv comments and rows).
STATUS (run 1, budget reached): code head 4849574ab. Plants keke:headers-alias-kernel-spelling-plants: 4 of 4 CAUGHT
(handoff/HEADERS-ALIAS-KERNEL-SPELLING-plants.txt). Gate keke:headers-alias-kernel-spelling-gate rc 1: `cargo xtask
static` FAIL, and 3 xtask tests: modules::headers::slices::s12::tests::network_headers_pass_header_check,
modules::release_notes::tests::the_tree_fragments_and_document_pass_the_check,
modules::plants::tests::a_timed_out_step_leaves_no_process_of_its_group (likely load, not this change: check alone).
EXACT NEXT STEP: on keke read ~/logs/headers-alias-kernel-spelling-gate.log around those names and the static
section; likely (1) the release-notes fragment's form (docs/release-notes.d/README or the check's message), (2) s12
network headers: a changed net/route.h, netinet/ip.h or sys/socket.h spelling (RTF_MTU, IPOPT_*, PF_*/AF_*) meeting
a header_check s12 unit; fix in macro-spellings.tsv or the template, regenerate (`cargo xtask headers-gen` on the role,
copy libc-include back with lab_copy --role n1), rerun the matrix (ROWS=known-rows.tsv probe.py; analyze.py must
report 0), commit, rerun gate and plants. Mesa: job headers-alias-kernel-spelling-mesa fetched mesa-25.0.7 into
~/work/HEADERS-ALIAS-KERNEL-SPELLING/mesa2 (keke); compile src/gallium/auxiliary/rtasm/rtasm_execmem.c -fsyntax-only
against w/n1/libc-include (coordinator #11782).
Then: land after HEADERS-MAP-ANON; a follow-up story can extend the kernel-pair comparison to other headers.
