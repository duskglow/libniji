//! Shape and coverage check of the visibility tables (Appendix C.12, SL-HEADERS-2).
//!
//! `spec/abi/ftm-configs.tsv` lists the feature-test configurations; `spec/abi/visibility.tsv` gives, per public
//! header, each visible name, its kind and the configurations it is visible in (`*` = all). Both are written by
//! `spec/tools/header_probe.py` on the reference system. The check (part of `cargo xtask static`) fails when a
//! table's shape is wrong (columns, ids, kinds, a header outside the public inventory, unsorted or duplicate rows,
//! a configuration list that is not a sorted subset of the table or not in the probe's one spelling of its set)
//! or when a `prototypes.tsv` or `constants.tsv`
//! name is visible in no (header, configuration).

use std::collections::BTreeSet;
use std::path::Path;

const CONFIGS: &str = "spec/abi/ftm-configs.tsv";
const VISIBILITY: &str = "spec/abi/visibility.tsv";
const INVENTORY: &str = "plan/headers-inventory.tsv";
const CONFIG_HEAD: &str = "id\tlanguage\tflags\tprobes";
const VIS_HEAD: &str = "header\tname\tkind\tconfigs";
/// Kinds in the order the rows of one (header, name) are sorted.
const KINDS: [&str; 9] = ["macro", "typedef", "function", "object", "enumerator", "struct", "union", "enum", "include-error"];
/// Table names the probe cannot show, with the reason.
const EXEMPT: [(&str, &str); 2] = [
    ("sched_getattr", "owner ruling R3: a GLIBC_2.41 addition, absent from the 2.39 reference"),
    ("sched_setattr", "owner ruling R3: a GLIBC_2.41 addition, absent from the 2.39 reference"),
];
/// The header of the rows for the empty translation unit (compiler predefines).
const EMPTY_UNIT: &str = "-";

pub(crate) fn is_ident(s: &str) -> bool {
    let mut c = s.chars();
    matches!(c.next(), Some(f) if f == '_' || f.is_ascii_alphabetic()) && c.all(|x| x == '_' || x.is_ascii_alphanumeric())
}

/// The spelling of a configuration set (`visible_in[i]` for `ids[i]`): `*` for all of them, else the shorter of
/// the ids it holds and `!` with the ids it lacks (the ids on a tie), both comma-joined in table order; `None` for
/// the empty set. `spec/tools/header_probe.py` writes the same form.
pub(crate) fn configs_form(ids: &[String], visible_in: &[bool]) -> Option<String> {
    let pick = |want: bool| ids.iter().zip(visible_in).filter(|(_, v)| **v == want).map(|(i, _)| i.as_str()).collect::<Vec<_>>().join(",");
    match visible_in.iter().filter(|v| **v).count() {
        0 => None,
        n if n == ids.len() => Some("*".to_string()),
        _ => {
            let (listed, rest) = (pick(true), format!("!{}", pick(false)));
            Some(if rest.len() < listed.len() { rest } else { listed })
        }
    }
}

/// Configuration ids in table order, or the problems found.
fn parse_configs(text: &str, errors: &mut Vec<String>) -> Vec<String> {
    let mut lines = text.lines();
    if lines.next() != Some(CONFIG_HEAD) {
        errors.push(format!("{CONFIGS}: the first line must be `{}`", CONFIG_HEAD.replace('\t', "<TAB>")));
    }
    let mut ids: Vec<String> = Vec::new();
    for (n, line) in lines.enumerate() {
        let f: Vec<&str> = line.split('\t').collect();
        let at = format!("{CONFIGS}:{}", n + 2);
        if f.len() != 4 {
            errors.push(format!("{at}: {} fields, expected 4", f.len()));
            continue;
        }
        if f[0].is_empty() || !f[0].chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()) {
            errors.push(format!("{at}: id `{}` is not lower-case letters and digits", f[0]));
        }
        if ids.iter().any(|i| i == f[0]) {
            errors.push(format!("{at}: id `{}` repeated", f[0]));
        }
        if f[1] != "c" && f[1] != "c++" {
            errors.push(format!("{at}: language `{}` is not c or c++", f[1]));
        }
        if !f[2].split(' ').any(|x| x.starts_with("-std=")) {
            errors.push(format!("{at}: flags name no -std="));
        }
        ids.push(f[0].to_string());
    }
    if ids.is_empty() {
        errors.push(format!("{CONFIGS}: no configuration"));
    }
    ids
}

/// Problems of the two tables; `public` is the inventory's public header set, `required` the names (with their
/// source table) that must be visible somewhere.
fn check_tables(configs: &str, vis: &str, public: &BTreeSet<String>, required: &[(String, &str)]) -> Vec<String> {
    let mut errors = Vec::new();
    let ids = parse_configs(configs, &mut errors);
    let mut lines = vis.lines();
    if lines.next() != Some(VIS_HEAD) {
        errors.push(format!("{VISIBILITY}: the first line must be `{}`", VIS_HEAD.replace('\t', "<TAB>")));
    }
    let mut prev: Option<(String, String, usize)> = None;
    let mut visible: BTreeSet<String> = BTreeSet::new();
    for (n, line) in lines.enumerate() {
        let at = format!("{VISIBILITY}:{}", n + 2);
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 4 {
            errors.push(format!("{at}: {} fields, expected 4", f.len()));
            continue;
        }
        let (header, name, kind, cfgs) = (f[0], f[1], f[2], f[3]);
        if header != EMPTY_UNIT && !public.contains(header) {
            errors.push(format!("{at}: `{header}` is not a public header of {INVENTORY}"));
        }
        let Some(k) = KINDS.iter().position(|x| *x == kind) else {
            errors.push(format!("{at}: unknown kind `{kind}`"));
            continue;
        };
        if (kind == "include-error") != (name == "-") || (name != "-" && !is_ident(name)) {
            errors.push(format!("{at}: name `{name}` does not fit kind `{kind}`"));
        }
        if cfgs != "*" {
            let (negated, list) = cfgs.strip_prefix('!').map_or((false, cfgs), |l| (true, l));
            let mut last = None;
            let mut picked = vec![false; ids.len()];
            let mut ok = true;
            for c in list.split(',') {
                match ids.iter().position(|i| i == c) {
                    Some(p) if last.is_none_or(|l| p > l) => {
                        last = Some(p);
                        picked[p] = true;
                    }
                    Some(_) => {
                        ok = false;
                        errors.push(format!("{at}: configuration `{c}` out of table order or repeated"));
                    }
                    None => {
                        ok = false;
                        errors.push(format!("{at}: unknown configuration `{c}`"));
                    }
                }
            }
            if ok {
                // The configurations the row is visible in, then the one spelling the probe writes for them.
                let visible_in: Vec<bool> = picked.iter().map(|&p| p != negated).collect();
                match configs_form(&ids, &visible_in) {
                    None => errors.push(format!("{at}: visible in no configuration; drop the row")),
                    Some(form) if form != cfgs => errors.push(format!("{at}: configurations `{cfgs}` must be written `{form}`")),
                    Some(_) => {}
                }
            }
        }
        let key = (header.to_string(), name.to_string(), k);
        if let Some(p) = &prev
            && *p >= key
        {
            errors.push(format!("{at}: row out of order or repeated (sorted by header, name, kind)"));
        }
        prev = Some(key);
        if kind != "include-error" {
            visible.insert(name.to_string());
        }
    }
    for (name, table) in required {
        if !visible.contains(name) && !EXEMPT.iter().any(|(n, _)| n == name) {
            errors.push(format!("{VISIBILITY}: `{name}` ({table}) is visible in no (header, configuration)"));
        }
    }
    errors
}

pub(crate) fn read(root: &Path, rel: &str) -> Result<String, String> {
    std::fs::read_to_string(root.join(rel)).map_err(|e| format!("{rel}: {e}"))
}

/// The inventory's public header set.
pub(crate) fn public_headers(root: &Path) -> Result<BTreeSet<String>, String> {
    let inventory = read(root, INVENTORY)?;
    Ok(inventory
        .lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() > 3 && f[3] == "public").then(|| f[0].to_string())
        })
        .collect())
}

/// First column of each data row of a TSV with a header line.
fn first_column(text: &str) -> impl Iterator<Item = &str> {
    text.lines().skip(1).filter_map(|l| l.split('\t').next()).filter(|s| !s.is_empty())
}

/// `cargo xtask static` entry: the tables' shape and the coverage of `prototypes.tsv` and `constants.tsv`.
pub fn check(root: &Path) -> Result<(), String> {
    let public = public_headers(root)?;
    let mut required: Vec<(String, &str)> = Vec::new();
    for table in ["prototypes.tsv", "constants.tsv"] {
        let text = read(root, &format!("spec/abi/{table}"))?;
        required.extend(first_column(&text).map(|n| (n.to_string(), table)));
    }
    let errors = check_tables(&read(root, CONFIGS)?, &read(root, VISIBILITY)?, &public, &required);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!("visibility: {} problem(s):\n{}", errors.len(), errors.join("\n")))
    }
}

/// This module's checks of `cargo xtask static` (build.rs collects them; `static_list` sorts them by name).
pub(crate) const STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &[
    ("visibility", check),
];

#[cfg(test)]
mod tests {
    //! no spec clause: Appendix C.12's table format (SL-HEADERS-2); each test breaks one rule of the check.
    use super::*;

    const CFG: &str = "id\tlanguage\tflags\tprobes\nc89\tc\t-std=c89\tISO C90\ngnu\tc\t-std=gnu17 -D_GNU_SOURCE\tGNU\ncxx98\tc++\t-std=c++98\tC++98\n";
    const VIS: &str = "header\tname\tkind\tconfigs\n-\t_GNU_SOURCE\tmacro\tgnu\nstdio.h\t-\tinclude-error\tcxx98\nstdio.h\tEOF\tmacro\t*\nstdio.h\tFILE\ttypedef\t*\nstdio.h\tstdin\tmacro\t!cxx98\nstdio.h\tstdin\tobject\t!cxx98\nstdio.h\ttm\tstruct\tgnu\n";

    fn public() -> BTreeSet<String> {
        ["stdio.h".to_string()].into_iter().collect()
    }

    fn req(names: &[&str]) -> Vec<(String, &'static str)> {
        names.iter().map(|n| (n.to_string(), "constants.tsv")).collect()
    }

    fn errs(cfg: &str, vis: &str, names: &[&str]) -> Vec<String> {
        check_tables(cfg, vis, &public(), &req(names))
    }

    fn fails(cfg: &str, vis: &str, names: &[&str], needle: &str) {
        let e = errs(cfg, vis, names);
        assert!(e.iter().any(|x| x.contains(needle)), "expected `{needle}` in {e:?}");
    }

    #[test]
    fn good_tables_pass() {
        assert_eq!(errs(CFG, VIS, &["EOF", "stdin"]), Vec::<String>::new());
    }

    #[test]
    fn config_shape() {
        fails(&CFG.replace("id\tlanguage", "id\tlang"), VIS, &[], "first line");
        fails(&CFG.replace("\tISO C90", ""), VIS, &[], "fields, expected 4");
        fails(&CFG.replace("c89\tc\t", "C89\tc\t"), VIS, &[], "lower-case");
        fails(&CFG.replace("gnu\tc\t", "c89\tc\t"), VIS, &[], "repeated");
        fails(&CFG.replace("cxx98\tc++", "cxx98\tcpp"), VIS, &[], "language");
        fails(&CFG.replace("-std=c89", "-ansi"), VIS, &[], "no -std=");
        fails("id\tlanguage\tflags\tprobes\n", VIS, &[], "no configuration");
    }

    #[test]
    fn visibility_shape() {
        fails(CFG, &VIS.replace("header\tname", "hdr\tname"), &[], "first line");
        fails(CFG, &VIS.replace("\tFILE\ttypedef\t*", "\tFILE\ttypedef"), &[], "fields, expected 4");
        fails(CFG, &VIS.replace("stdio.h\ttm", "bits/types.h\ttm"), &[], "not a public header");
        fails(CFG, &VIS.replace("\ttm\tstruct", "\ttm\tclass"), &[], "unknown kind");
        fails(CFG, &VIS.replace("-\tinclude-error", "x\tinclude-error"), &[], "does not fit kind");
        fails(CFG, &VIS.replace("\tEOF\tmacro", "\tEOF+\tmacro"), &[], "does not fit kind");
        fails(CFG, &VIS.replace("\tEOF\tmacro\t*", "\tEOF\tmacro\tc99"), &[], "unknown configuration");
        fails(CFG, &VIS.replace("\tstdin\tmacro\t!cxx98", "\tstdin\tmacro\tgnu,c89"), &[], "out of table order");
        fails(CFG, &VIS.replace("\tstdin\tmacro\t!cxx98", "\tstdin\tmacro\tc89,c89"), &[], "out of table order");
        fails(CFG, &VIS.replace("\tEOF\tmacro\t*", "\tEOF\tmacro\tc89,gnu,cxx98"), &[], "must be written `*`");
        fails(CFG, &VIS.replace("\tEOF\tmacro\t*", "\tEOF\tmacro\t!c89,gnu,cxx98"), &[], "drop the row");
        fails(CFG, &VIS.replace("\tEOF\tmacro\t*", "\tEOF\tmacro\t!c89,cxx98"), &[], "must be written `gnu`");
        // Two ids, `c89,gnu` (7 characters), against one, `!cxx98` (6): the shorter string wins, not fewer ids.
        fails(CFG, &VIS.replace("\tEOF\tmacro\t*", "\tEOF\tmacro\tc89,gnu"), &[], "must be written `!cxx98`");
        fails(CFG, &VIS.replace("\tEOF\tmacro\t*", "\tEOF\tmacro\t!gnu,c89"), &[], "out of table order");
        assert_eq!(errs(CFG, &VIS.replace("\tEOF\tmacro\t*", "\tEOF\tmacro\t!gnu"), &[]), Vec::<String>::new());
    }

    #[test]
    fn configs_form_tie() {
        let ids: Vec<String> = ["a", "bb", "c"].iter().map(|s| s.to_string()).collect();
        // `a,c` and `!bb` are both 3 characters: the ids are written.
        assert_eq!(configs_form(&ids, &[true, false, true]).as_deref(), Some("a,c"));
        assert_eq!(configs_form(&ids, &[true, false, false]).as_deref(), Some("a"));
        assert_eq!(configs_form(&ids, &[false, true, true]).as_deref(), Some("!a"));
        assert_eq!(configs_form(&ids, &[true; 3]).as_deref(), Some("*"));
        assert_eq!(configs_form(&ids, &[false; 3]), None);
    }

    #[test]
    fn row_order() {
        fails(CFG, &VIS.replace("stdio.h\tstdin\tmacro\t!cxx98\nstdio.h\tstdin\tobject", "stdio.h\tstdin\tobject\t!cxx98\nstdio.h\tstdin\tmacro"), &[], "out of order");
        fails(CFG, &VIS.replace("stdio.h\ttm\tstruct\tgnu\n", "stdio.h\ttm\tstruct\tgnu\nstdio.h\ttm\tstruct\tgnu\n"), &[], "out of order");
        fails(CFG, &VIS.replace("-\t_GNU_SOURCE\tmacro\tgnu\n", "").replace("stdio.h\ttm\tstruct\tgnu\n", "stdio.h\ttm\tstruct\tgnu\n-\t_GNU_SOURCE\tmacro\tgnu\n"), &[], "out of order");
    }

    #[test]
    fn coverage() {
        fails(CFG, VIS, &["EOF", "fopen"], "`fopen` (constants.tsv) is visible in no");
        // An include error does not make a name visible; the empty unit and the exemptions do.
        fails(CFG, &VIS.replace("stdio.h\tFILE\ttypedef\t*\n", ""), &["FILE"], "`FILE`");
        assert_eq!(errs(CFG, VIS, &["_GNU_SOURCE", "sched_getattr"]), Vec::<String>::new());
    }

    // The driver of the splice test: argv 1 is the tree, argv 2 a directory holding the committed tables. `QCMD` and
    // `HAND` are hand-recorded (no candidate); `bad.h` fails to include in `lfs`; `NEW` is a candidate the committed
    // table never probed; `fort` has no base configuration.
    const SPLICE_DRIVER: &str = r#"
import sys
sys.path.insert(0, sys.argv[1] + "/spec/tools")
import header_probe as p
out = sys.argv[2]
cfgs = [("c17", "c", "-std=c17", "C17"), ("lfs", "c", "-std=c17 -D_LARGEFILE_SOURCE", "LFS"),
        ("fort", "c", "-std=gnu17 -O2 -D_FORTIFY_SOURCE=2", "fortify"), ("cxx98", "c++", "-std=c++98", "C++98")]
gap = lambda key, lang: "not a candidate" if key[1] in ("QCMD", "HAND") else None
try:
    p.splice(out, {}, ["fort"], cfgs, gap)
    print("fort: spliced")
except SystemExit as e:
    print("fort:", str(e).split(";")[0])
probed = {("stdio.h", "EOF", "macro"): {"lfs"}, ("bad.h", "-", "include-error"): {"lfs"},
          ("foo.h", "-", "include-error"): {"lfs"}, ("stdio.h", "NEW", "macro"): {"lfs"}}
sets, ids, carried, bases, dropped = p.splice(out, probed, ["lfs"], cfgs, gap)
p.write_tables(out, [c for c in cfgs if c[0] in ids], sets)
print(sorted(carried.items()), bases, dropped)
"#;

    // Prints the visibility.tsv rows whose name is not one of header_probe.py's candidates (argv 1: the tree).
    const CANDIDATE_DRIVER: &str = r#"
import os, sys
sys.path.insert(0, os.path.join(sys.argv[1], "spec/tools"))
import header_probe as p
names, tags = map(set, p.candidates())
with open(os.path.join(sys.argv[1], "spec/abi/visibility.tsv")) as f:
    for line in f.read().splitlines()[1:]:
        h, n, k, _ = line.split("\t")
        if k != "include-error" and n not in (tags if k in ("struct", "union", "enum") else names):
            print(h, n, k)
"#;

    // no spec clause: every row of visibility.tsv names a candidate of header_probe.py, so a probe run measures it.
    // A row kept by hand is in no probe run: a splice that adds configurations can only carry its cells forward.
    // Skipped, and says why, without python3.
    #[test]
    fn every_visibility_row_is_a_probe_candidate() {
        if std::process::Command::new("python3").arg("-c").arg("pass").output().is_err() {
            eprintln!("skipped: needs python3 (header_probe.py gives the candidates)");
            return;
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let out = std::process::Command::new("python3").arg("-I").arg("-c").arg(CANDIDATE_DRIVER).arg(&root).output().expect("python3");
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "driver failed:\n{text}{}", String::from_utf8_lossy(&out.stderr));
        assert!(text.is_empty(), "visibility.tsv rows no probe candidate names (add the name to a header_probe.d fragment):\n{text}");
    }

    // no spec clause: header_probe.py --splice adds configurations to the committed tables. A cell the run did not
    // probe is carried forward and reported, never written "not visible": a hand-recorded row keeps its committed
    // cells and takes its base configuration's cell in a new configuration. A new include-error row is added; a
    // header that fails to include shows none of its names; a new name the other configurations never probed is
    // dropped; a new configuration without a base fails the run. Skipped, and says why, without python3.
    #[test]
    fn probe_splice_carries_unprobed_cells() {
        if std::process::Command::new("python3").arg("-c").arg("pass").output().is_err() {
            eprintln!("skipped: needs python3 (header_probe.py is the code under test)");
            return;
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let dir = std::env::temp_dir().join(format!("niji-splice-test.{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ftm-configs.tsv"), "id\tlanguage\tflags\tprobes\nc17\tc\t-std=c17\tC17\ncxx98\tc++\t-std=c++98\tC++98\n").unwrap();
        std::fs::write(
            dir.join("visibility.tsv"),
            "header\tname\tkind\tconfigs\nbad.h\tHAND\tmacro\t*\nstdio.h\tEOF\tmacro\t*\nsys/quota.h\tQCMD\tmacro\t!cxx98\n",
        )
        .unwrap();
        let out = std::process::Command::new("python3").arg("-I").arg("-c").arg(SPLICE_DRIVER).arg(&root).arg(&dir).output().expect("python3");
        let configs = std::fs::read_to_string(dir.join("ftm-configs.tsv")).unwrap_or_default();
        let vis = std::fs::read_to_string(dir.join("visibility.tsv")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(out.status.success(), "driver failed:\n{text}{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(
            text,
            "fort: splice: 2 committed cells not probed in a new configuration that has no base configuration to carry them from\n\
             [(('sys/quota.h', 'QCMD', 'macro'), ('not a candidate', ['lfs']))] {'lfs': 'c17'} 1\n"
        );
        assert_eq!(configs, "id\tlanguage\tflags\tprobes\nc17\tc\t-std=c17\tC17\nlfs\tc\t-std=c17 -D_LARGEFILE_SOURCE\tLFS\ncxx98\tc++\t-std=c++98\tC++98\n");
        assert_eq!(
            vis,
            "header\tname\tkind\tconfigs\nbad.h\t-\tinclude-error\tlfs\nbad.h\tHAND\tmacro\t!lfs\nfoo.h\t-\tinclude-error\tlfs\n\
             stdio.h\tEOF\tmacro\t*\nsys/quota.h\tQCMD\tmacro\t!cxx98\n"
        );
    }
}
