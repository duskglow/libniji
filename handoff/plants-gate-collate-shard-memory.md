# Plants for GATE-COLLATE-SHARD-MEMORY: cargo xtask plants handoff/plants-gate-collate-shard-memory.md --dir <new dir>

key-whole-buffer | crates/locale/tests/reference/collate_root.rs | lit:keys.extend_from_slice(&k[..n]); ==> keys.extend_from_slice(&k); | cargo test -p niji-locale --test reference -- --exact collate_root::generated_root_collation_is_the_references_en_us_shard_1 | msg:the sort keys pass
