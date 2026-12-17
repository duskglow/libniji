# RELEASE-SNAPSHOT-1217A: snapshot 2026-12-17.1 of f21d64706 (WIP, shift 2 ended ~07:45Z)

Branch `task/release-snapshot-1217a`. Snapshot head `f21d64706d34e366e7a7eaf15191be263ef4df4d` (origin/next at start, commit date
12-17 04:20Z). Serial **2026-12-17.1**, prev 2026-12-16.2 (`~/w/.scratch/RELEASE-SNAPSHOT-1216B/st162`). State
`~/w/.scratch/RELEASE-SNAPSHOT-1217A/st171`; scripts in that scratch dir (status.sh vmid.sh aside_step.py newfails.py stagecmp.py
waitrole.sh waitjob.sh ...). Build role **keke ~/w/n1**. Role memory ~/w/.team/release-engineer/STATE.md has the same checklist.
Next free A-id: **A-114** (A-113 = 5b368968d, pushed).

## Done (shifts 1 and 2)
- Kits, notes 8af369335, smoke/source/debs (identical=9, SRC 18/18, NMU 7+2, REPREPRO 9+9, DBG 25/25, WEB 9/9), 1k(a) PASS (206/206):
  see shift 1 in STATE.md. Sources: orig 3d48c65403643b6f60024f98270ea1ce9aa8c90405a3065df654da1d476fca3c, debian.tar
  a2eb3f98e5ee07cbca6ac57139fd5192342e29810cdd9195d02806adab5c6e9f, dsc ba37dbedd0fb5992b2843142c82376e8e75e432a25898b988ceb44555ce654ef.
- smoke-zen1 attempt 1 = shared-tree race with gaimass (KNOWLEDGE 1215B); tree restored, aside, attempt 2 rc 0 41 s.
- Step 00 PASS: layout6 (scratch debs-logs/layout6.txt) 6 builds + web pair 56/56 identical; libsha libc.so.6 1e4a4bd1cca1b1e8,
  libc.a 555b534505fe2419 in dsc + nmu, system + coexist (keke ~/work/RELEASE-SNAPSHOT-1217A/libsha.txt).
- Staging keke snapshot-20261217.1: sha256sum -c 12/12 OK = role kit (niji6 by sha); sources as built.
- Step 1 (keke h/, tag new; scratch s1/new vs s1/prev): every output = 12-16.2's but times/paths, statx copy comment, gotls cgoc-static
  TLS off 0x340000 -> 0x350000 (bigger libc.a, info). gattr 5/5 kcopy 20/20 usem 7/7 tid 3/3 nameser 7/7 statx 10/10 SAME; lazy 0/8;
  nsx 33/0 (6 better), C 243 pass 0 bad (3 both-fail); aomcmp 22/0; auxinfo 11 blocking 0; hyper truth niji 0.42 (dyn+static) stock
  1.58; p1-p6 dyn=static=stock; iconv 2/2; text/scipy/float/mtable = trixie; gotls cgoc 5/5 sum 56; mesa rc 0 0 err 0 warn; m33 146
  cells 0 blocking; h2ph 2234 .ph 0 fail, DEB 9/9. hc step (iquote, header checks from the tree) pass.
  1m PASS (h/trace-new.txt): prctl-in-calls 0 in modes 0/1/2, kill mode rc 0 = stock (12-16.2: rc 159).
  1n PASS: N1/N2 0 opens; N4 overflowuid 1 (refused 1); N5 uid_map 1 (refused 1); stderr 0. N3 (no refusal, userns) overflowuid 1,
  uid_map 2 = per query by design (D-X.1007: not kept, a process may change namespace). INFO: zones read as UTC when either open
  is refused (D-X.1008 Unknown admits nothing; stock uses the zone).
  1p: after_joins niji 3312-3324 kB, 12-16.2 5176-5244, stock 2676-2796 (Zen 1) -> below 12-16.2: PASS.
- A-113 (zen1 start-up ~-670 instr every row; faults pie0 -1, pie3 -3, res0 -1, time 0; p234 = 12-16.2, glibc mins exact, syscalls same).
- Driver: ALL 114 steps ended (100 pass, 14 done-fail). 13 done-fail = standing set (hp4 yb9 yb10 gn g14b g14bstock ystage2cmp fp dlcd
  drp drp-ref yhc y14); plants rc 0 3998 s, gate rc 0 191 s, hc rc 0 1905 s, ybuild rc 0 2092 s. cdiff ended: NOT yet checked.

## OPEN: heapnode rc 101 (NEW `heapnode rc: rc 0 -> 101`, FAIL advisory) - NOT explained, NOT recorded
- heap_meta_products::a_bare_program_starts_without_huge_heap_pages: `Private_Dirty at the end of start: 440 kB (bound 432)`
  (bound file crates/core/tests/data/start_private_dirty.kb: 416 measured on Skylake-SP + 16). 12-16.2's heapnode ran on shiki: 52 kB.
- Same host (keke, Zen 1, kernel 6.8, THP madvise), 5 runs each:
  - deb libc.a + system crt1.o, gcc -O2 -static (h/rows/fp.sh, fp-out.txt): 12-16.2 584-588 kB, 12-17.1 576-584: no move.
  - THE TEST'S OWN LINK (h/rows/fp2.sh, fp2-out.txt: cc -std=gnu17 -O1 -static -nostdlib -fno-builtin niji-crt1.o probe libc.a -lgcc,
    products.tgz of each kit): 12-16.2 (libc.a 24a7c859) 564-568 kB, 12-17.1 (22b8ec4a) 624-632 kB = **+60 kB**.
- So with the products' start file the head's static start dirties ~60 kB more than 12-16.2 on the same host. Unexplained: do NOT
  record it. Next: find what differs (smaps per mapping of both fp binaries: which mapping grew; niji-crt1.o vs crt1.o path;
  candidates HEAP-PARK-RELEASE-7 crates/rt/heap.rs, LOCALE-LAZY-CTYPE-3 boundary/data.rs). If it is a libniji regression: post
  `finding` + `request` a fix story (charter: do not fix libc code); the hand-back is BLOCKED unless explained. Read team channel first.

## Exact next steps
1. heapnode triage above (keke h/rows/fp2.sh; keep result lines for the report).
2. A-114 skl start-up (same as A-113: startup pie0 108844->108174, pie3 169109->168437, time 116771->116102 faults 41;
   kstart pie0 108806->108136 (39->38), pie3 169034->168362 (54->51), time 116733->116064 (41); rstart pie0 108806->108136,
   res0 164346->163676 (42->41); p234 = 12-16.2's p235 exactly, glibc min exact, syscalls 30/60/30/43/46/72/58 same).
   A-115 kstart-skl glibc pie0 median 106888 -> 106887 (min 106887 same: spread, like A-112). A-116 y13 644904 -> 647080 (ld.so
   changed: crates/rt heap.rs; take both staged ld.so sha from 12-16.2/12-17.1 libc6 debs). One commit each; check regexes on
   verdict-mid.txt NEW lines (python tomllib + re as done for A-113).
3. 1o: on keke n1 (role steps ended): `cd ~/w/n1; setsid nohup ~/bin/jobrun release-snapshot-1217a-ou test -- cargo test -p niji
   --test overflow_uid > /dev/null 2>&1 < /dev/null &`; read ~/logs/release-snapshot-1217a-ou.log (`ok:loader`). No black-box
   AT_SECURE without sudo/setuid: say so.
4. 1k(b): keke y4/ybuild.out (job release-snapshot-1217a-ybuild); sbuild log is y4/sbuild-full.build (hard link): Status, rc,
   toolchain lines, guard lines (seen so far: RELRO 4 pages bound 4; string tables 218 words bound 206 -> WARNING report line).
   Evidence to scratch evidence-1k/, then delete y4/build output (ruling #13352).
5. cdiff: grep the two TOTAL lines + RESULT rerun in st171/evidence/cdiff/log vs st162; newfails.py plan.txt st171 <st162>.
6. Gate b1 after the A-commits: bash ~/src/liella-ops/tools/sync_role.sh --story RELEASE-SNAPSHOT-1217A --base origin/next <wt> keke n1;
   then `cd ~/w/n1; setsid nohup ~/bin/jobrun release-snapshot-1217a-gate-b1 gate -- ~/bin/gate 16G cargo xtask affected --run ...`.
7. Final verdict, records commit (handoff + handoff/reports/RELEASE-SNAPSHOT-1217A.json), handback-check, hand-back.
