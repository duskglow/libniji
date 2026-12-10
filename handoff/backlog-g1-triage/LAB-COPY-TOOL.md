# LAB-COPY-TOOL: one reviewed way to copy an agent's own build products between lab hosts

Id: LAB-COPY-TOOL
Kind: ops
Priority: 50
Size: S
Host: -
Model: opus
Effort: medium
BUDGET: 60 tool calls / 100k
Premise: backlog #146 (LD-RELR-LOOP #7680): agents copy products between lab hosts ad hoc (rsync keke -> chisato -> mei through tools/vm_ssh.sh). The agent harness refused one such copy as unauthorized access, while other copies went through the same day. No copy script exists in libniji or in liella-ops tools (BACKLOG-G1-TRIAGE, 12-10), and rules/developer-flow*.md says nothing about it.

## The change

Write tools/lab_copy.sh in liella-ops. It takes a source host, a destination host and a path, which must be under the caller's own role or ~/work/<story>/ (others are refused). It checks the sha256 on arrival and logs one line per copy. Document it in developer-flow as the only way to copy. If the harness still refuses it, stop and raise RULING NEEDED for the owner, naming the exact refused command; do not work around it.

**Deliverable:** a liella-ops commit with a test of the path refusals.

**JOBS:** none (Kind: ops: name the ops test command and its result).
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
