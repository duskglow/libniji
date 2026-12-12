# WRITERS-VERITY (TF-7): handoff
Branch task/writers-verity. Done: Sys::fsverity_enable, seal() in replace_file, test k_replace_file_seals_under_fs_verity_where_supported (probes support, skips the verity half with a reason), D-X.253 record, 3 plants (all CAUGHT; handoff/WRITERS-VERITY-plants.txt). Precheck GREEN; direct gate green (writers-verity-gate3).
Not done: instruction counts of the writers before/after (adds 3 syscalls per replaced file; readers unchanged).
Next: none; hand-back.
