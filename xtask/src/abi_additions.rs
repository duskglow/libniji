//! `cargo xtask abi-additions` (part of `cargo xtask static`): `spec/abi/layouts.tsv` and `enumerators.tsv` are what
//! `spec/tools/abi_extract.py --layouts-only` writes: the probe's rows merged with `layouts-additions.tsv` and
//! `enumerators-additions.tsv` (the rows the probe cannot give; provenance fragment SPEC-ABI-TABLES-REPRO). The probe
//! needs the reference system, so this check works from the committed files alone: every key of an additions file
//! (a type, an `anon` group) has in the table exactly the rows the additions file gives, in the same order, so a
//! regeneration cannot drop or change a hand-kept row, and an edit of the table that changes one is caught.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// (additions file, table, label), under the repository root.
const PAIRS: [(&str, &str); 2] = [
    ("spec/abi/layouts-additions.tsv", "spec/abi/layouts.tsv"),
    ("spec/abi/enumerators-additions.tsv", "spec/abi/enumerators.tsv"),
];

/// The data lines of a table (comment lines dropped; the header line dropped), grouped by the first column.
fn by_key(text: &str) -> BTreeMap<&str, Vec<&str>> {
    let mut m: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for l in text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).skip(1) {
        m.entry(l.split('\t').next().unwrap_or("")).or_default().push(l);
    }
    m
}

/// What is wrong with `table` against `additions` (`add_name` and `table_name` for the messages).
pub fn errors(additions: &str, table: &str, add_name: &str, table_name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (a, t) = (by_key(additions), by_key(table));
    if additions.lines().find(|l| !l.starts_with('#')) != table.lines().next() {
        out.push(format!("{add_name}: its header line differs from {table_name}'s"));
    }
    for (key, rows) in &a {
        match t.get(key) {
            None => out.push(format!("{table_name} lacks the rows of `{key}` that {add_name} keeps: regenerate it with spec/tools/abi_extract.py --layouts-only")),
            Some(got) if got != rows => out.push(format!("{table_name}: the rows of `{key}` differ from {add_name} (a hand-kept group is changed in one place only: edit {add_name}, then regenerate)")),
            Some(_) => {}
        }
    }
    out
}

/// The check.
pub fn check(root: &Path) -> Result<(), String> {
    let mut all = Vec::new();
    let mut keys = 0;
    for (add, table) in PAIRS {
        let a = fs::read_to_string(root.join(add)).map_err(|e| format!("{add}: {e}"))?;
        let t = fs::read_to_string(root.join(table)).map_err(|e| format!("{table}: {e}"))?;
        keys += by_key(&a).len();
        all.extend(errors(&a, &t, add, table));
    }
    if all.is_empty() {
        println!("abi-additions: {keys} hand-kept groups, each present unchanged in its table");
        Ok(())
    } else {
        Err(all.join("\n"))
    }
}

/// This module's checks of `cargo xtask static` (build.rs collects them; `static_list` sorts them by name).
pub(crate) const STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &[
    ("abi-additions", check),
];

#[cfg(test)]
mod tests {
    //! no spec clause: the provenance of spec/abi/layouts.tsv and enumerators.tsv (Appendix C.0, "Additions").
    use super::errors;

    const HEAD: &str = "type\tmember\tsize\n";

    #[test]
    fn kept_group_present_in_place_is_clean() {
        let add = format!("# why\n{HEAD}struct a\tx\t4\nstruct a\ty\t8\n");
        let table = format!("{HEAD}struct b\tz\t1\nstruct a\tx\t4\nstruct a\ty\t8\n");
        assert!(errors(&add, &table, "add", "table").is_empty());
    }

    #[test]
    fn dropped_group_is_reported() {
        let add = format!("{HEAD}struct a\tx\t4\n");
        let table = format!("{HEAD}struct b\tz\t1\n");
        assert_eq!(errors(&add, &table, "add", "table").len(), 1);
    }

    #[test]
    fn changed_or_reordered_row_is_reported() {
        let add = format!("{HEAD}struct a\tx\t4\nstruct a\ty\t8\n");
        let changed = format!("{HEAD}struct a\tx\t4\nstruct a\ty\t16\n");
        let reordered = format!("{HEAD}struct a\ty\t8\nstruct a\tx\t4\n");
        assert_eq!(errors(&add, &changed, "add", "table").len(), 1);
        assert_eq!(errors(&add, &reordered, "add", "table").len(), 1);
    }

    #[test]
    fn header_mismatch_is_reported() {
        let add = "tag\tname\tvalue\nanon A\tA\t0\n";
        let table = format!("{HEAD}anon A\tA\t0\n");
        assert_eq!(errors(add, &table, "add", "table").len(), 1);
    }
}
