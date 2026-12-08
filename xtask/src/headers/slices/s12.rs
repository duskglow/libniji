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
                // Every compiler runs: the count of live compilers is what this test reads (spec/tools/unit_cache.py).
                .env("NIJI_HEADER_CHECK_CACHE", "0")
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

    // no spec clause: header_check.py's compile cache (spec/tools/unit_cache.py, GATE-XTASK-TESTS-PATH) gives a stored
    // compiler result only where the compiler would give it again. On a copy of libc-include/, each run in a work
    // directory of its own, a cached run must print and list what an uncached run of the same tree prints. Defects: a
    // stored result used after a header it read changed (features.h ends in an #error), after a header was added
    // where the search finds it before the one the stored run read (<stdarg.h> ahead of the compiler's), or for
    // another compiler (a gcc and g++ of other content first on PATH); a failing result replayed with the stored
    // run's paths instead of this run's; nothing reused on an unchanged tree, or a result kept by file time instead
    // of content (features.h put back).
    #[test]
    fn header_check_cache_follows_its_inputs() {
        use std::path::PathBuf;
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let dir = std::env::temp_dir().join(format!("niji-hc-cache-{}", std::process::id()));
        let (inc, bin) = (dir.join("include"), dir.join("bin"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&bin).unwrap();
        assert!(std::process::Command::new("cp").arg("-r").arg(root.join("libc-include")).arg(&inc).status().unwrap().success());
        let mut n = 0;
        // (exit code, output with this run's work directory as <work>, result list, [reused, ran]); cached or not,
        // with `path` first on PATH.
        let mut run = |cache: bool, path: Option<&PathBuf>| {
            n += 1;
            let (work, list) = (dir.join(format!("work-{n}")), dir.join(format!("list-{n}")));
            let mut cmd = std::process::Command::new("python3");
            cmd.arg("-I")
                .arg(root.join("spec/tools/header_check.py"))
                .args(["--only", r"^P5 (stdio|string)\.h$", "--include"])
                .arg(&inc)
                .arg("--work")
                .arg(&work)
                .arg("--list")
                .arg(&list)
                .env("NIJI_HEADER_CHECK_CACHE_DIR", dir.join("cache"))
                .env_remove("NIJI_HEADER_CHECK_CACHE")
                .env_remove("NIJI_HEADER_CHECK_CACHE_STATS")
                .env_remove("NIJI_TRAIN");
            if !cache {
                cmd.arg("--no-cache");
            }
            if let Some(p) = path {
                cmd.env("PATH", format!("{}:{}", p.display(), std::env::var("PATH").unwrap_or_default()));
            }
            let out = cmd.output().expect("python3");
            let err = String::from_utf8_lossy(&out.stderr).into_owned();
            // `header_check: compile cache: H reused, R ran (S stored), U not cacheable`
            let counts = err.lines().find_map(|l| l.strip_prefix("header_check: compile cache: ")).map(|l| {
                let w: Vec<&str> = l.split_whitespace().collect();
                [0, 2].map(|i| w.get(i).and_then(|v| v.parse::<usize>().ok()).expect("a count"))
            });
            assert_eq!(counts.is_some(), cache, "cache summary line:\n{err}");
            let text = String::from_utf8_lossy(&out.stdout).replace(&work.display().to_string(), "<work>");
            (out.status.code(), text, std::fs::read_to_string(&list).unwrap_or_default(), counts.unwrap_or([0, 0]))
        };
        let same = |a: &(Option<i32>, String, String, [usize; 2]), b: &(Option<i32>, String, String, [usize; 2]), what: &str| {
            assert_eq!((&a.0, &a.1, &a.2), (&b.0, &b.1, &b.2), "{what}: the cached run differs from the uncached one");
        };
        let fresh = run(false, None);
        assert_eq!(fresh.0, Some(0), "{}", fresh.1);
        let first = run(true, None);
        same(&fresh, &first, "first cached run");
        assert!(first.3[0] == 0 && first.3[1] > 0, "first cached run: {:?}", first.3);
        let units = first.3[1];
        let second = run(true, None);
        same(&fresh, &second, "unchanged tree");
        assert_eq!(second.3, [units, 0], "unchanged tree: every unit reused");
        // A header the units read changes.
        let features = inc.join("features.h");
        let text = std::fs::read_to_string(&features).unwrap();
        std::fs::write(&features, format!("{text}\n#error niji planted\n")).unwrap();
        let failing = run(false, None);
        assert_eq!(failing.0, Some(1), "{}", failing.1);
        let a = run(true, None);
        same(&failing, &a, "features.h changed");
        assert_eq!(a.3[0], 0, "features.h changed: nothing reused");
        let replayed = run(true, None);
        same(&failing, &replayed, "failing results replayed");
        assert_eq!(replayed.3, [units, 0], "failing results replayed: every unit reused");
        std::fs::write(&features, &text).unwrap();
        let back = run(true, None);
        same(&fresh, &back, "features.h put back");
        assert_eq!(back.3, [units, 0], "features.h put back: the first results reused");
        // A header added ahead of the one the stored runs found.
        std::fs::write(inc.join("stdarg.h"), "#error niji shadow\n").unwrap();
        let shadowed = run(false, None);
        assert_eq!(shadowed.0, Some(1), "{}", shadowed.1);
        let b = run(true, None);
        same(&shadowed, &b, "stdarg.h added");
        assert!(b.3[1] > 0, "stdarg.h added: {:?}", b.3);
        std::fs::remove_file(inc.join("stdarg.h")).unwrap();
        // Another compiler: a gcc and g++ of their own content, which run the real ones.
        for cc in ["gcc", "g++"] {
            let real = String::from_utf8(std::process::Command::new("sh").args(["-c", &format!("command -v {cc}")]).output().unwrap().stdout).unwrap();
            std::fs::write(bin.join(cc), format!("#!/bin/sh\n# niji: another compiler\nexec {} \"$@\"\n", real.trim())).unwrap();
            assert!(std::process::Command::new("chmod").arg("+x").arg(bin.join(cc)).status().unwrap().success());
        }
        let other = run(true, Some(&bin));
        same(&fresh, &other, "another compiler");
        assert_eq!(other.3, [0, units], "another compiler: nothing reused");
        // What header_check's units never do: a main file that names a header as "..." (searched first in the main
        // file's own directory, where q.h appears between two runs), and units on standard input that differ only in
        // their text. Printed: the exit codes, then the cache's summary.
        let script = dir.join("direct.py");
        std::fs::write(
            &script,
            [
                "import os, subprocess, sys",
                "sys.path.insert(0, sys.argv[1])",
                "import unit_cache",
                "d = sys.argv[2]",
                "unit_cache.install(d)",
                "def unit():",
                "    with open(os.path.join(d, 'u.c'), 'w') as f:",
                "        f.write('#if __has_include(\"q.h\")\\n#error q.h found\\n#endif\\nint niji_u;\\n')",
                "    return subprocess.run(['gcc', '-nostdinc', '-fsyntax-only', os.path.join(d, 'u.c')], capture_output=True).returncode",
                "def stdin(text):",
                "    return subprocess.run(['gcc', '-nostdinc', '-fsyntax-only', '-x', 'c', '-'], input=text, capture_output=True, text=True).returncode",
                "a = unit()",
                "open(os.path.join(d, 'q.h'), 'w').close()",
                "print(a, unit(), stdin('int niji_a;\\n'), stdin('#error niji\\n'), stdin('int niji_a;\\n'))",
                "print(unit_cache.finish())",
                "",
            ]
            .join("\n"),
        )
        .unwrap();
        let out = std::process::Command::new("python3")
            .arg("-I")
            .arg(&script)
            .arg(root.join("spec/tools"))
            .arg(&dir)
            .env("NIJI_HEADER_CHECK_CACHE_DIR", dir.join("cache-direct"))
            .env_remove("NIJI_HEADER_CHECK_CACHE")
            .env_remove("NIJI_TRAIN")
            .output()
            .expect("python3");
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.starts_with("0 1 0 1 0\ncompile cache: 1 reused, 2 ran"), "direct runs:\n{text}{}", String::from_utf8_lossy(&out.stderr));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
