# EBC-PHASE-ATTRIBUTE: placement and laziness declared on the code, not in hand-kept lists

Id: EBC-PHASE-ATTRIBUTE
Kind: code
Priority: 50
Size: M
Host: -
Model: opus
Effort: high
BUDGET: 150 tool calls / 300k
Premise: EFFICIENT-BY-CONSTRUCTION pillar 5 (design analysis section 7). Placement lives in lists far from the code: `crates/libc-so/startup-state.list` (166 entries, "declared by hand, never generated") and the hot-text keys. An unrelated change can break them: in SETLOCALE-C-ROWS, `getopt::next` stopped being its own function, `xtask so` refused, and the keys were repaired by hand; DL-LIBC-START-10 had merge conflicts in the key lists. The trace-at-build precedent (LAYOUT-TRACE-AT-BUILD) took hot text out of hand-kept form; start-up data is still hand-kept.

## The change
1. A `phase!(startup; static ..)` macro (and `phase!(first_use; ..)`) that gives the item a section name carrying its phase. `xtask so`'s `move_startup_state` (coldbss.rs) collects by that name. `#[cold]` marks rare functions.
2. Move every `startup-state.list` entry onto its static as the attribute, then delete the list. The `symbol` and `section` entries (C objects) get the C-side equivalent (`__attribute__((section(".data.niji_startup.<name>")))`) or stay in a residual list with a reason each.
3. The existing tests stay as the backstop: `init_startup_data_accesses_are_in_the_data1_cluster` and `init_written_startup_objects_are_in_the_data1_cluster`.

## Enforcement (acceptance criterion: show that the wrong way fails to compile or fails precheck)
- Precheck refuses a raw `#[link_section]` outside the phase macro (1 today, `.note.niji.rustabi`, as a reasoned row) and a new placement list under `crates/libc-so`. Plant both.

## Acceptance
- Start-up pair rows and faults unchanged in both profiles (§9 first: start-up and layout). `.data1` holds the same objects (list the diff of `move_startup_state`'s report).
- No instruction gain is expected; the gain is the removed list. Say so with the numbers.

**JOBS:** gate, plants, counts.
