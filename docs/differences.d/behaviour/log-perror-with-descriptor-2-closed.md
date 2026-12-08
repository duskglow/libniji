---
order: 2370
---
area: `LOG_PERROR` with descriptor 2 closed
libniji: The logger's socket is kept above descriptor 2: the standard-error copy is lost.
glibc: The socket takes descriptor 2, and the copy is sent to the logger as an extra datagram.
decision: D-26.1
clauses: `s26_1_c_1_4`
