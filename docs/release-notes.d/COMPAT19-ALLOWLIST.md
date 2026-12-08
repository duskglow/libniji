---
section: changes
---
- **Executable-stack allowlist (COMPAT-19):** an object that asks for an executable stack (`-z execstack`, or a GCC
  nested function taken by address) is still refused by default, and can now be accepted per object: list its
  resolved path (after symbolic links), one per line, in a fragment `/usr/lib/niji/execstack.d/*.conf` (vendor) or
  `/etc/niji/execstack.d/*.conf` (administrator; a file of the same name replaces the vendor's, an empty one masks
  it). The fragment, the object and their directories must be owned by root and not writable by group or others;
  lines are exact paths (no patterns); a secure (set-user-ID or set-group-ID) process ignores the list.
  `LD_DEBUG=execstack` logs each acceptance on standard error. A normal start reads none of these files. The
  refusal message now names both directories.
