# HOST-TOOL-VERSIONS: lab hosts run the repo's tools, and a stale copy is refused

Id: HOST-TOOL-VERSIONS
Kind: ops
Priority: 66
Size: S
Host: -
Model: opus
Effort: medium
BUDGET: 60 tool calls / 100k
Premise: backlog #36, #58 and #140 (BACKLOG-G1-TRIAGE, 12-10, read-only ssh). keke ~/bin/probe (11-21, sha256 prefix 39808391993a, no `--niji`, its header still uses the former project name) differs from next's tools/probe/probe (59a5618b5616, has --niji). tools/probe/remote.sh --install copies the tool, but nothing checks versions. vm/jobwait (5c4d961fac96) matches on keke, mei and shiki. kanon has 3157929646b7 (kanon is lent to Aqours). alma, hayase and nijika refused the host key from chisato, and natsumi does not resolve. keke ~/wl/bin/wl_prep.sh is from 10-10 and differs from the repo's validation/wl_prep.sh. The repo's wl tools now install to versioned ~/wl/bin/v-<hash> directories, so that copy is a leftover.

## The change

1. Reinstall ~/bin/probe on keke with tools/probe/remote.sh --install. Make --install write a version stamp (the repo blob hash), and make `probe` (or remote.sh) refuse to run when the stamp differs from the caller's tree, saying how to reinstall.
2. jobwait, kill-label and jobrun: a deploy check (tools/deploy_vm.sh or hostwatch) compares each available host's copies with vm/ and alerts on a stale one. Deploy to kanon when it is back, and to alma, hayase and nijika when they are reachable (change known_hosts only with keys the owner already trusts).
3. Remove keke's top-level ~/wl/bin/wl_*.sh leftovers, after checking that no cron job, unit or script still calls them (grep ~/bin, the crontab, the user units).

**Deliverable:** a liella-ops commit (and a libniji commit if remote.sh changes), and the per-host before/after hash table.

**JOBS:** none (Kind: ops: name the ops test command and its result).
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
