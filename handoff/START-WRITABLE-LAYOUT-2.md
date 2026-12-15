# START-WRITABLE-LAYOUT-2

Branch: task/start-writable-layout-2. Continues task/start-writable-layout (see handoff/START-WRITABLE-LAYOUT.md).

Done: the review's one blocker (CR-START-WRITABLE-LAYOUT-R1). `check_relocated_data` no longer appends a fixed
fix site; each error from `relocated_data_errors` names its own (RELRO page error: the RELRO_DYNAMIC_LAST link
order; .data error: coldbss move_relocated_data; .data1 error: entry.S). Both doc comments list the RELRO
condition. The existing RELRO test asserts the error names RELRO_DYNAMIC_LAST.

Not changed (review notes, non-blocking): duplicated readelf parse, `least` ignoring alignment gaps,
lbss_head_errors passing on a missing section, lbss cases inside the relocated-data test, second objcopy pass.
Not redone: layout work, ld.so grouping (ruling #12644: relro -1 page is the floor; further pages need
relocation-free pointer tables, a separate story per #12701).

Next step: none beyond the gate result; a follow-up story could take the review notes.
