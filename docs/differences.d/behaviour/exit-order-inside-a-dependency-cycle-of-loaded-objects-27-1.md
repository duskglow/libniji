---
order: 3010
---
area: Exit order inside a dependency cycle of loaded objects (§27.1; the order outside cycles is the reference's)
libniji: The cycle runs as one group at its place in the exit sequence, the member initialised last first, whatever other objects are loaded. Gain: a deterministic order that reverses construction.
glibc: The members run in an order that depends on the other objects loaded (black-box probe `== exit-order` E19-E30).
decision: D-27.54 (ruling #5790); compatibility option COMPAT-31, registered, not implemented
clauses: `s27_1_c_1`
