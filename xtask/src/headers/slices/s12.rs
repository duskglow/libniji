//! Slice 12 (plan/headers.md section 4: network core and name services): the markers of the sixteen network headers.
//! Listed by `xtask/build.rs` (plan/headers.md section 4, "Adding a slice").
//!
//! * `@@needs H ...`: the headers H (slices not yet generated) supply the names `visibility.tsv` lists for them; the
//!   include is `__has_include`-guarded while H has no template.
//! * `@@alias NAME OF`: `#define NAME OF`, spelled as the macro it equals (linux/in.h spells `IP_RECVRETOPTS` as `IP_RETOPTS`,
//!   so a later kernel definition repeats the replacement list token for token, C 6.10.3p2); refused when `macros.tsv`
//!   gives the two different types or values. The template also names NAME in `@@owns-macro`.
//! * `@@needs-if NAME H`: `#include <H>` where NAME is visible; H supplies the names `visibility.tsv` lists for it.
use super::super::{mask_of, Gen, Marker, Slice};

pub(super) const SLICE: Slice = Slice {
    markers: &[Marker { name: "@@needs", run: needs }, Marker { name: "@@needs-if", run: needs_if }, Marker { name: "@@alias", run: alias }],
    inline: &[],
    linked_elsewhere: &[],
};

/// The names `visibility.tsv` lists for `header` count as covered here, in the configurations of their rows that are
/// also in `within` (the configurations where the include happens).
fn supply(g: &mut Gen<'_>, header: &str, within: u64) {
    for r in g.t.vis.iter().filter(|r| r["header"] == header) {
        *g.covered.entry((r["name"].clone(), r["kind"].clone())).or_insert(0) |= within & mask_of(&g.t.lv, &r["configs"]).unwrap_or(u64::MAX);
    }
}

fn needs(g: &mut Gen<'_>, args: &[&str]) {
    for n in args {
        supply(g, n, u64::MAX);
        if g.root.join("headers").join(format!("{n}.in")).is_file() {
            g.out.push(format!("#include <{n}>"));
        } else {
            g.out.extend([format!("#if __has_include(<{n}>)"), format!("# include <{n}>"), "#endif".into()]);
        }
    }
}

fn needs_if(g: &mut Gen<'_>, args: &[&str]) {
    let (n, h) = (args.first().copied().unwrap_or(""), args.get(1).copied().unwrap_or(""));
    // H's names count only where NAME is visible here (<sys/wait.h> includes <signal.h> only where SIGABRT shows, so
    // `__u_char`, which <signal.h> shows everywhere, is still emitted here in the strict modes).
    let within = g.rows(n).first().and_then(|r| mask_of(&g.t.lv, &r["configs"]).ok()).unwrap_or(0);
    supply(g, h, within);
    let c = g.cond(n, None);
    g.out.extend([format!("#if {c}"), format!("# include <{h}>"), "#endif".into()]);
}

fn alias(g: &mut Gen<'_>, args: &[&str]) {
    let (n, of) = (args.first().copied().unwrap_or(""), args.get(1).copied().unwrap_or(""));
    if !g.t.macros.contains_key(n) || g.t.macros.get(n) != g.t.macros.get(of) {
        g.errors.push(format!("headers/{}.in: @@alias {n} {of}: macros.tsv gives the two different types or values", g.header));
    }
    g.out.extend([format!("#ifndef {n}"), format!("# define {n} {of}"), "#endif".into()]);
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    // no spec clause: plan/headers.md section 3 (P1 member layouts and constants, P5 hygiene of the sixteen slice 12
    // headers, P8 with the build host's kernel UAPI headers in the libc-first order, which header_check.py skips where
    // the host has none; P10 against the build host's own headers, run only where that input exists, and the skip is
    // printed).
    #[test]
    fn network_headers_pass_header_check() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let run = |script: &str, args: &[&str]| {
            let out = std::process::Command::new("python3").arg("-I").arg(root.join(script)).args(args).output().expect("python3");
            assert!(out.status.success(), "{script} {args:?}:\n{}", String::from_utf8_lossy(&out.stdout));
        };
        run("spec/tools/header_check.py", &[]);
        if Path::new("/usr/include/netinet/in.h").is_file() {
            run("spec/tools/header_checks/s12.py", &[]);
        } else {
            println!("skip P10: the build host has no reference <netinet/in.h>");
        }
    }

    // no spec clause: header_check.py runs its units in parallel (HEADER-CHECK-PARALLEL) and must print what a serial
    // run prints. A copy of libc-include/ whose <sys/rseq.h> starts with an #error fails units, clang units and the
    // s08.d rseq module's problems (run in a process of its own). Defects: results printed or listed in the order
    // units finish, a unit, a module's problems or a phase lost or moved, a wrong count or exit status, more
    // compilers at a time than --jobs (a `gcc`/`g++` on PATH counts the ones running).
    #[test]
    fn header_check_parallel_prints_the_serial_result() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let dir = std::env::temp_dir().join(format!("niji-hc-parallel-{}", std::process::id()));
        let (inc, bin, live) = (dir.join("include"), dir.join("bin"), dir.join("live"));
        let _ = std::fs::remove_dir_all(&dir);
        for d in [&bin, &live] {
            std::fs::create_dir_all(d).unwrap();
        }
        assert!(std::process::Command::new("cp").arg("-r").arg(root.join("libc-include")).arg(&inc).status().unwrap().success());
        let rseq = inc.join("sys/rseq.h");
        let text = std::fs::read_to_string(&rseq).unwrap();
        std::fs::write(&rseq, format!("#error niji planted\n{text}")).unwrap();
        for cc in ["gcc", "g++"] {
            let real = String::from_utf8(std::process::Command::new("sh").args(["-c", &format!("command -v {cc}")]).output().unwrap().stdout).unwrap();
            let script = format!(
                "#!/bin/sh\nmkdir {l}/$$\nls {l} | wc -l >> {l}.counts\n{} \"$@\"\nrc=$?\nrmdir {l}/$$\nexit $rc\n",
                real.trim(),
                l = live.display()
            );
            std::fs::write(bin.join(cc), script).unwrap();
            assert!(std::process::Command::new("chmod").arg("+x").arg(bin.join(cc)).status().unwrap().success());
        }
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
        let only = r"^P5 (sys/rseq|stdio|string)\.h( clang-(c17|c\+\+17))?$|^rseq kernel definitions|^rseq without";
        let run = |jobs: &str| {
            let list = dir.join(format!("list-{jobs}"));
            let out = std::process::Command::new("python3")
                .arg("-I")
                .arg(root.join("spec/tools/header_check.py"))
                .args(["--only", only, "--jobs", jobs, "--include"])
                .arg(&inc)
                .arg("--work")
                .arg(dir.join("work"))
                .arg("--list")
                .arg(&list)
                .env("PATH", &path)
                .output()
                .expect("python3");
            // The most `gcc`/`g++` processes running at once in this run.
            let counts = dir.join("live.counts");
            let max = std::fs::read_to_string(&counts).unwrap().lines().map(|l| l.trim().parse::<usize>().unwrap()).max();
            std::fs::remove_file(&counts).unwrap();
            assert!(max.is_some_and(|m| m <= jobs.parse().unwrap()), "more than {jobs} compilers at a time: {max:?}");
            (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned(), std::fs::read_to_string(&list).unwrap())
        };
        let serial = run("1");
        let parallel = run("4");
        assert_eq!(serial, parallel, "--jobs 1 and --jobs 4 differ");
        let (code, out, list) = parallel;
        assert_eq!(code, Some(1), "{out}");
        // The list: configurations in spec/abi/ftm-configs.tsv order, each unit index after the one before.
        let ids: Vec<String> = std::fs::read_to_string(root.join("spec/abi/ftm-configs.tsv"))
            .unwrap()
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .skip(1)
            .map(|l| l.split('\t').next().unwrap().to_string())
            .collect();
        let rows: Vec<Vec<&str>> = list.lines().map(|l| l.split('\t').collect()).collect();
        let keys: Vec<(usize, usize)> =
            rows.iter().map(|r| (ids.iter().position(|i| i == r[0]).expect("a configuration"), r[1].parse().unwrap())).collect();
        assert!(keys.windows(2).all(|w| w[0] < w[1]), "list out of order:\n{list}");
        // The output: the module's problems, then the units' FAIL lines in list order, then clang's, then the count.
        let fails: Vec<&str> = out.lines().filter(|l| l.starts_with("FAIL ")).collect();
        let problems = fails.iter().take_while(|l| l.starts_with("FAIL rseq without")).count();
        assert!(problems > 0, "no problem of the rseq module:\n{out}");
        let want: Vec<String> = rows.iter().filter(|r| r[4] == "FAIL").map(|r| format!("FAIL {} {}:", r[2], r[0])).collect();
        assert!(!want.is_empty() && rows.iter().any(|r| r[4] == "ok"), "{list}");
        let units = &fails[problems..problems + want.len()];
        assert!(units.iter().zip(&want).all(|(l, w)| l.starts_with(w.as_str())), "unit FAIL lines:\n{out}");
        let clang = &fails[problems + want.len()..];
        let skipped = out.contains("header_check: clang P5 skipped");
        assert!(clang.iter().all(|l| l.starts_with("FAIL P5 sys/rseq.h clang-")) && (skipped || clang.len() == 2), "{out}");
        let total = problems + rows.len() + if skipped { 0 } else { 6 };
        assert!(out.ends_with(&format!("header_check: {} failed of {total}\n", fails.len())), "{out}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
