---
order: 3340
---
area: A zone file (the default `/etc/localtime`, `TZ=name`, `TZ=:file`) that group or others can write, or that neither root nor (outside a secure process) the real user owns
libniji: The file is not read: the process has no zone (UTC) and one report goes to the system log (`LOG_AUTHPRIV\|LOG_CRIT`, ident `niji-trust`; one per ignored file). The test is the one the dynamic loader applies to its trusted files, made on the `fstat` of the file already open for reading (no added system call). A file the real user owns is accepted for `TZ=:file` outside a secure process. In a user namespace (not secure), a file owned by the overflow user ID (the host's file, read from `/proc/sys/kernel/overflowuid`; the namespace is told apart by `/proc/self/uid_map`, read only for such an owner) is also accepted; in the initial namespace it is ignored. Gain: security (a file any local user can rewrite does not set the time zone of other users' processes). No compat flag: the rule is a trust boundary shared with the loader's other trusted files (D-X.253), and a flag would reopen it
glibc: The file is read whatever its owner and mode (black-box probe)
decision: D-X.281
clauses: `s23_6_c_2`, `s23_6_c_3`
