//! Slice 12 (plan/headers.md section 4: network core and name services): the markers of the sixteen network headers.
//! Listed by `xtask/build.rs` (plan/headers.md section 4, "Adding a slice").
//!
//! * `@@needs H ...`: `#include <H>`; the headers H supply the names `visibility.tsv` lists for them. Each H needs a
//!   template: every header libniji ships has one, and an include guarded by `__has_include (<H>)` is not
//!   translatable by perl's h2ph (HEADERS-H2PH-TRANSLATABLE), so a header without one is an error.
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
        if !g.root.join("headers").join(format!("{n}.in")).is_file() {
            g.errors.push(format!("headers/{}.in: @@needs {n}: libniji has no template headers/{n}.in", g.header));
        }
        g.out.push(format!("#include <{n}>"));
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

    /// The parts header_check.py's whole run is cut into (`--shard K/N`), one test each.
    const HEADER_CHECK_SHARDS: usize = 6;

    /// python3 -I `script` `args` from the tree's root must exit 0.
    fn script_passes(script: &str, args: &[&str]) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let out = std::process::Command::new("python3").arg("-I").arg(root.join(script)).args(args).output().expect("python3");
        assert!(out.status.success(), "{script} {args:?}:\n{}", String::from_utf8_lossy(&out.stdout));
    }

    /// The part that runs the form module's problems (D-X.171): form.py pins it (`problems_part`), whatever modules
    /// are added, and header_check_shards_cover_the_whole_run asserts this one.
    const FORM_PART: usize = 4;

    // no spec clause: plan/headers.md section 3 (P1 member layouts and constants, P5 hygiene of the sixteen slice 12
    // headers, P8 with the build host's kernel UAPI headers in the libc-first order, which header_check.py skips where
    // the host has none): part `shard` of HEADER_CHECK_SHARDS of header_check.py's whole run (its units and its slice
    // modules' problems, split by `--shard`; header_check_shards_cover_the_whole_run proves the parts add up to the whole).
    fn header_check_part(shard: usize) {
        script_passes("spec/tools/header_check.py", &["--shard", &format!("{shard}/{HEADER_CHECK_SHARDS}")]);
    }

    // no spec clause: part 0 of [`header_check_part`].
    #[test]
    fn network_headers_pass_header_check_shard_0() {
        header_check_part(0);
    }

    // no spec clause: part 1 of [`header_check_part`].
    #[test]
    fn network_headers_pass_header_check_shard_1() {
        header_check_part(1);
    }

    // no spec clause: part 2 of [`header_check_part`].
    #[test]
    fn network_headers_pass_header_check_shard_2() {
        header_check_part(2);
    }

    // no spec clause: part 3 of [`header_check_part`].
    #[test]
    fn network_headers_pass_header_check_shard_3() {
        header_check_part(3);
    }

    // no spec clause: part 4 of [`header_check_part`], with the form module's problems (FORM_PART).
    #[test]
    fn network_headers_pass_header_check_shard_4() {
        header_check_part(4);
    }

    // no spec clause: part 5 of [`header_check_part`].
    #[test]
    fn network_headers_pass_header_check_shard_5() {
        header_check_part(5);
    }

    // no spec clause: h2ph's limits (sizeof, escaped character constants) are counted, a differing plain constant fails
    // (h2ph.py --self-test); P10, the network headers' macros against the build host's own headers, run only where that
    // input exists, and the skip is printed.
    #[test]
    fn network_headers_pass_h2ph_and_the_hosts_macros() {
        script_passes("spec/tools/header_checks/h2ph.py", &["--self-test"]);
        if Path::new("/usr/include/netinet/in.h").is_file() {
            script_passes("spec/tools/header_checks/s12.py", &[]);
        } else {
            println!("skip P10: the build host has no reference <netinet/in.h>");
        }
    }

    // no spec clause: header_check.py --shard K/N (the parts network_headers_pass_header_check_shard_* run), through
    // its `--shard-self-test` for HEADER_CHECK_SHARDS parts (no compiler runs): each unit and each slice module's
    // problems in exactly one part, each unit's result at its own position, a pinned module's part unmoved by the
    // other modules, and the form module's problems in FORM_PART; one compiling run for --only. Defects: a unit or a
    // module's problems in no part or in two, results put back at the wrong units, a pinned module's part that moves
    // when a module is added (the test D-X.171 names would no longer run its check), a part number the whole run does
    // not have, a part failing because it got none of an --only selection's units.
    #[test]
    fn header_check_shards_cover_the_whole_run() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let out = std::process::Command::new("python3")
            .arg("-I")
            .arg(root.join("spec/tools/header_check.py"))
            .args(["--shard-self-test", &HEADER_CHECK_SHARDS.to_string()])
            .output()
            .expect("python3");
        let text = String::from_utf8_lossy(&out.stdout);
        assert_eq!(out.status.code(), Some(0), "header_check.py --shard-self-test {HEADER_CHECK_SHARDS}:\n{text}");
        let parts = text.lines().find_map(|l| l.strip_prefix("header_check: modules' problems by part: ")).expect(&text);
        assert!(parts.split(", ").count() > 20, "the self-test saw the slice modules: {parts}");
        assert!(parts.split(", ").any(|p| p == format!("form {FORM_PART}")), "the form module's problems run in part {FORM_PART}: {parts}");
        // An --only selection is the whole run's: a part that gets none of its units passes.
        let out = std::process::Command::new("python3")
            .arg("-I")
            .arg(root.join("spec/tools/header_check.py"))
            .args(["--only", "^levels$", "--shard", "999/1000"])
            .output()
            .expect("python3");
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && text.ends_with("header_check: 0 failed of 0\n"), "a part with none of the --only selection:\n{text}");
        assert!(std::process::Command::new("python3")
            .arg("-I")
            .arg(root.join("spec/tools/header_check.py"))
            .args(["--shard", "2/2"])
            .output()
            .expect("python3")
            .status
            .code()
            .is_some_and(|c| c != 0 && c != 1), "--shard 2/2 is refused");
    }

    // no spec clause: header_check.py runs its units in parallel (HEADER-CHECK-PARALLEL) and must print what a serial
    // run prints. A copy of libc-include/ whose <sys/rseq.h> starts with an #error fails units, clang units and the
    // s08.d rseq module's problems (run in a process of its own). Defects: results printed or listed in the order
    // units finish, a unit, a module's problems or a phase lost or moved, a wrong count or exit status, more
    // compilers at a time than --jobs (a `gcc`/`g++` on PATH counts the ones running), a failing check missing from
    // the `header_check: FAIL by check:` line before the total (a log cut to its first FAIL lines must still name
    // each) or counts there that do not add up.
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
        let by = out.lines().rev().nth(1).and_then(|l| l.strip_prefix("header_check: FAIL by check: ")).expect(&out);
        let counts: Vec<(&str, usize)> = by.split(", ").map(|c| c.rsplit_once(' ').map(|(k, v)| (k, v.parse().unwrap())).expect(by)).collect();
        assert_eq!(counts.first(), Some(&("s08.d/40-rseq", problems)), "the module's problems first:\n{out}");
        assert!(counts.iter().any(|c| c.0 == "P5"), "the P5 units:\n{out}");
        assert_eq!(counts.iter().map(|c| c.1).sum::<usize>(), fails.len(), "{out}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // no spec clause: header_check.py's compile cache (spec/tools/unit_cache.py, GATE-XTASK-TESTS-PATH) gives a stored
    // compiler result only where the compiler would give it again. Through header_check.py, on a copy of libc-include/
    // whose <stdarg.h> is shadowed by one with an #error (stdio.h units fail, string.h units pass), each run in a work
    // directory of its own: a cold and a warm cached run must print and list what an uncached run prints, the warm one
    // reusing every unit. Defects: a failing result replayed with the stored run's paths instead of this run's, a
    // result lost or reused for the wrong unit, nothing reused on an unchanged tree.
    #[test]
    fn header_check_cache_follows_its_inputs() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let dir = std::env::temp_dir().join(format!("niji-hc-cache-{}", std::process::id()));
        let inc = dir.join("include");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(std::process::Command::new("cp").arg("-r").arg(root.join("libc-include")).arg(&inc).status().unwrap().success());
        std::fs::write(inc.join("stdarg.h"), "#error niji shadow\n").unwrap();
        let mut n = 0;
        // (exit code, output with this run's work directory as <work>, result list, [reused, ran]).
        let mut run = |cache: bool| {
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
        let fresh = run(false);
        assert_eq!(fresh.0, Some(1), "the shadowing <stdarg.h> fails stdio.h units:\n{}", fresh.1);
        assert!(fresh.2.contains("P5 string.h") && fresh.2.lines().any(|l| l.ends_with("\tok")), "string.h units pass:\n{}", fresh.2);
        let cold = run(true);
        assert_eq!((&cold.0, &cold.1, &cold.2), (&fresh.0, &fresh.1, &fresh.2), "cold cached run differs from the uncached one");
        assert!(cold.3[0] == 0 && cold.3[1] > 0, "cold cached run: {:?}", cold.3);
        let warm = run(true);
        assert_eq!((&warm.0, &warm.1, &warm.2), (&fresh.0, &fresh.1, &fresh.2), "warm cached run differs from the uncached one");
        assert_eq!(warm.3, [cold.3[1], 0], "warm cached run: every unit reused");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // no spec clause: the compile cache's own self-test (unit_cache.py --self-test, direct gcc runs on a copy of
    // libc-include/, each against an uncached run): a stored result used after a header it read changed, after a header
    // was added where the search finds it first, or for another compiler; a result kept by file time instead of content
    // (features.h put back); a "..." include cached; standard input not keyed on its text; a forked child that hands
    // on its parent's records or whose records do not reach the parent.
    #[test]
    fn unit_cache_self_test_passes() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let dir = std::env::temp_dir().join(format!("niji-hc-cache-self-{}", std::process::id()));
        let inc = include_copy(&root, &dir);
        let out = std::process::Command::new("python3")
            .arg("-I")
            .arg(root.join("spec/tools/unit_cache.py"))
            .arg("--self-test")
            .arg(&inc)
            .arg(dir.join("self-test"))
            .env_remove("NIJI_HEADER_CHECK_CACHE")
            .env_remove("NIJI_TRAIN")
            .output()
            .expect("python3");
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && text == "unit_cache self-test: ok\n", "self-test:\n{text}{}", String::from_utf8_lossy(&out.stderr));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // no spec clause: the compile cache on the form probe's object runs (`-c` units and their `nm -S` listing,
    // HEADER-CHECK-PROBE-CACHE), through header_check.py on <sys/vlimit.h> of a copy of libc-include/ (its INFINITY is
    // an enforced pair of header_checks/form.py): a warm run reuses every compile and listing; a planted INFINITY of
    // type long must miss and fail the check as an uncached run does; put back, it passes from the store. Defects:
    // object runs not cached, a stored listing used after the header it was made from changed, a forked worker's
    // results or counts lost.
    #[test]
    fn header_check_cache_follows_the_form_probes_inputs() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        if !["/usr/include/sys/vlimit.h", "/usr/include/x86_64-linux-gnu/sys/vlimit.h"].iter().any(|p| Path::new(p).is_file()) {
            println!("skip: the reference has no <sys/vlimit.h> to compare with");
            return;
        }
        let dir = std::env::temp_dir().join(format!("niji-hc-cache-form-{}", std::process::id()));
        let inc = include_copy(&root, &dir);
        // A gcc and g++ first on PATH note each compile they start (`-c`, `-fsyntax-only`) in $NIJI_CC_LOG and run the
        // real one: the compiles a run starts, counted outside the cache whose counts are under test.
        use std::os::unix::fs::PermissionsExt;
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let path = std::env::var_os("PATH").unwrap_or_default();
        for cc in ["gcc", "g++"] {
            let real = std::env::split_paths(&path).map(|d| d.join(cc)).find(|p| p.is_file()).expect("gcc and g++ on PATH");
            let script = format!(
                "#!/bin/sh\ncase \" $* \" in *\" -c \"*|*\" -fsyntax-only \"*) echo >> \"$NIJI_CC_LOG\";; esac\nexec {} \"$@\"\n",
                real.display()
            );
            std::fs::write(bin.join(cc), script).unwrap();
            std::fs::set_permissions(bin.join(cc), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = std::env::join_paths(std::iter::once(bin.clone()).chain(std::env::split_paths(&path))).unwrap();
        let mut m = 0;
        // (exit code, output, [ran, not cacheable], compiles started); probe false: NIJI_FORM_PROBE=0 (the same run
        // without the form probe).
        let mut form = |cache: bool, probe: bool| {
            m += 1;
            let work = dir.join(format!("form-work-{m}"));
            let log = dir.join(format!("cc-{m}.log"));
            let mut cmd = std::process::Command::new("python3");
            cmd.env("PATH", &path).env("NIJI_CC_LOG", &log).arg("-I")
                .arg(root.join("spec/tools/header_check.py"))
                .args(["--only", r"^(form macro probe|P5 sys/vlimit\.h)$", "--include"])
                .arg(&inc)
                .arg("--work")
                .arg(&work)
                .env("NIJI_FORM_HEADERS", "sys/vlimit.h")
                .env("NIJI_HEADER_CHECK_CACHE_DIR", dir.join("cache"))
                .env_remove("NIJI_HEADER_CHECK_CACHE")
                .env_remove("NIJI_HEADER_CHECK_CACHE_STATS")
                .env_remove("NIJI_TRAIN");
            if !cache {
                cmd.arg("--no-cache");
            }
            if !probe {
                cmd.env("NIJI_FORM_PROBE", "0");
            }
            let out = cmd.output().expect("python3");
            let err = String::from_utf8_lossy(&out.stderr).into_owned();
            // `H reused, R ran (S stored), U not cacheable`: [R, U] (a probe the cache refuses counts in U, not R).
            let ran = err.lines().find_map(|l| l.strip_prefix("header_check: compile cache: ")).map(|l| {
                let w: Vec<&str> = l.split_whitespace().collect();
                [2, 6].map(|i| w.get(i).and_then(|v| v.parse::<usize>().ok()).expect("a count"))
            });
            let started = std::fs::read_to_string(&log).map_or(0, |s| s.lines().count());
            (out.status.code(), String::from_utf8_lossy(&out.stdout).replace(&work.display().to_string(), "<work>"), ran, started)
        };
        let fresh = form(false, true);
        assert_eq!(fresh.0, Some(0), "form probe on <sys/vlimit.h>:\n{}", fresh.1);
        // The runs the cache refuses without the form probe (a clang the host has, ...): the probe adds none.
        let floor = form(true, false).2.expect("cache summary")[1];
        let cold = form(true, true);
        assert_eq!((&cold.0, &cold.1), (&fresh.0, &fresh.1), "form probe, cold cached run");
        // Every compile the run started is counted (as ran, or not cacheable), those of the probe's forked workers too.
        let [ran, refused] = cold.2.expect("cache summary");
        assert!(cold.3 > 0 && ran <= cold.3 && cold.3 <= ran + refused, "form probe, cold cached run: {} compiles started, {ran} ran, {refused} not cacheable", cold.3);
        let warm = form(true, true);
        assert_eq!((&warm.0, &warm.1, warm.2), (&fresh.0, &fresh.1, Some([0, floor])), "form probe, warm run: every compile and listing reused");
        assert!(warm.3 <= floor, "form probe, warm run: {} compiles started, {floor} not cacheable", warm.3);
        let vlimit = inc.join("sys/vlimit.h");
        let good = std::fs::read_to_string(&vlimit).unwrap();
        assert!(good.contains("# define INFINITY 2147483647\n"), "sys/vlimit.h's INFINITY moved: update this test");
        std::fs::write(&vlimit, good.replace("# define INFINITY 2147483647\n", "# define INFINITY 2147483647L\n")).unwrap();
        let planted = form(true, true);
        let planted_fresh = form(false, true);
        assert_eq!((&planted.0, &planted.1), (&planted_fresh.0, &planted_fresh.1), "planted INFINITY: cached run differs from uncached");
        assert!(planted.0 == Some(1) && planted.1.contains("FAIL form INFINITY <sys/vlimit.h>"), "planted INFINITY must fail:\n{}", planted.1);
        std::fs::write(&vlimit, &good).unwrap();
        let back = form(true, true);
        assert_eq!((&back.0, &back.1, back.2), (&fresh.0, &fresh.1, Some([0, floor])), "sys/vlimit.h put back: passes from the store");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A copy of libc-include/ under `dir`/include (the directory made anew).
    fn include_copy(root: &Path, dir: &Path) -> std::path::PathBuf {
        let inc = dir.join("include");
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).unwrap();
        assert!(std::process::Command::new("cp").arg("-r").arg(root.join("libc-include")).arg(&inc).status().unwrap().success());
        inc
    }

    // no spec clause: the UAPI-PAIR sweep's stored units and verdicts (alias_matrix.py `pairs`, unit_cache.memo,
    // D-X.268) on copies of libc-include/ and of the host's kernel UAPI trees: a warm run reuses them and prints what an
    // uncached run prints; a change only the pair reaches (a libc-compat.h branch taken after <net/if.h>, the same
    // line count, so neither header preprocessed alone shows it; a macro appended to <net/if.h> that breaks <linux/if.h>
    // after it) misses and fails the pair as an uncached run does, also when served again; put back, the stored
    // passing result is reused. Defects: a key without the kernel tree, without libniji's tree, or of the headers'
    // preprocessed texts alone; a stored failing verdict taken as passing.
    #[test]
    fn uapi_pair_sweep_store_follows_both_trees() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let dir = std::env::temp_dir().join(format!("niji-pair-memo-{}", std::process::id()));
        let inc = include_copy(&root, &dir);
        let kern = dir.join("work/kernel-uapi");
        std::fs::create_dir_all(&kern).unwrap();
        let asm = ["/usr/include/asm", "/usr/include/x86_64-linux-gnu/asm"].into_iter().find(|p| Path::new(p).is_dir());
        let (Some(asm), true) = (asm, Path::new("/usr/include/linux/libc-compat.h").is_file()) else {
            println!("skipped: no kernel UAPI headers on this host");
            return;
        };
        for (from, to) in [("/usr/include/linux", "linux"), ("/usr/include/asm-generic", "asm-generic"), (asm, "asm")] {
            assert!(std::process::Command::new("cp").args(["-rL", from]).arg(kern.join(to)).status().unwrap().success());
        }
        // (exit code, standard output, whether the sweep came from the store).
        let run = |cache: bool| {
            let mut cmd = std::process::Command::new("python3");
            cmd.arg("-I")
                .arg(root.join("spec/tools/header_checks/alias_matrix.py"))
                .args(["pairs", "--headers", "net/if.h", "--include"])
                .arg(&inc)
                .arg("--work")
                .arg(dir.join("work"))
                .env("NIJI_HEADER_CHECK_CACHE_DIR", dir.join("cache"))
                .env_remove("NIJI_TRAIN")
                .env_remove("NIJI_HEADER_CHECK_CACHE_STATS");
            if !cache {
                cmd.env("NIJI_HEADER_CHECK_CACHE", "0");
            } else {
                cmd.env_remove("NIJI_HEADER_CHECK_CACHE");
            }
            let out = cmd.output().expect("python3");
            let err = String::from_utf8_lossy(&out.stderr).into_owned();
            assert_eq!(err.contains(", 1 memo reused, 0 computed") || err.contains(", 0 memo reused, 1 computed"), cache, "memo summary:\n{err}");
            (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned(), err.contains(", 1 memo reused"))
        };
        let fresh = run(false);
        assert!(fresh.0 == Some(0) && fresh.1.contains(" units, 0 failing"), "uncached sweep:\n{}", fresh.1);
        assert_eq!(run(true), (fresh.0, fresh.1.clone(), false), "cold run");
        assert_eq!(run(true), (fresh.0, fresh.1.clone(), true), "warm run");
        let compat = kern.join("linux/libc-compat.h");
        let compat_text = std::fs::read_to_string(&compat).unwrap();
        let guard = "#if defined(_NET_IF_H) && defined(__USE_MISC)\n";
        assert!(compat_text.contains(guard), "linux/libc-compat.h: no <net/if.h> branch");
        let netif = inc.join("net/if.h");
        let netif_text = std::fs::read_to_string(&netif).unwrap();
        // Each change fails <net/if.h> then <linux/if.h> only: `1/0` is evaluated only once <net/if.h> defined
        // _NET_IF_H; `if_settings` is a tag of <linux/if.h> that <net/if.h> alone never names.
        for (path, planted, what) in [
            (&compat, compat_text.replacen(guard, "#if defined(_NET_IF_H) && defined(__USE_MISC) && 1/0\n", 1), "kernel linux/libc-compat.h"),
            (&netif, format!("{netif_text}#define if_settings (\n"), "libniji net/if.h"),
        ] {
            let good = std::fs::read_to_string(path).unwrap();
            std::fs::write(path, planted).unwrap();
            let want = "FAIL UAPI-PAIR <net/if.h> then <linux/if.h>: the reference compiles, libniji does not";
            let miss = run(true);
            assert!(!miss.2 && miss.0 == Some(1) && miss.1.contains(want), "{what} planted: must miss and fail:\n{}", miss.1);
            assert_eq!(run(false), (miss.0, miss.1.clone(), false), "{what} planted: uncached run");
            assert_eq!(run(true), (miss.0, miss.1.clone(), true), "{what} planted: served from the store");
            std::fs::write(path, good).unwrap();
            assert_eq!(run(true), (fresh.0, fresh.1.clone(), true), "{what} put back: the passing result from the store");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// header_check.py `--only only` on `inc`: (exit code, standard output).
    fn header_check_only(root: &Path, inc: &Path, work: &Path, only: &str) -> (Option<i32>, String) {
        let out = std::process::Command::new("python3")
            .arg("-I")
            .arg(root.join("spec/tools/header_check.py"))
            .args(["--only", only, "--include"])
            .arg(inc)
            .arg("--work")
            .arg(work)
            .output()
            .expect("python3");
        (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned())
    }

    // no spec clause: the iquote check (spec/tools/header_checks/iquote.py, HEADERS-H2PH-TRANSLATABLE-2) passes on the
    // tree's libc-include/ (cases A and B) and on a coexist-style include tree that ships the kernel UAPI headers itself
    // (niji6-dev: there the kernel header is never only in the -iquote directory, so case B is skipped and the skip is
    // printed). Defects: case B run on a tree that ships linux/prctl.h (6 FAIL lines), or skipped
    // on the tree itself.
    #[test]
    fn iquote_check_fits_the_tree_and_a_coexist_tree() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let kernel = [("/usr/include/linux", "linux"), ("/usr/include/asm-generic", "asm-generic"), ("/usr/include/x86_64-linux-gnu/asm", "asm")];
        if !kernel.iter().all(|(src, _)| Path::new(src).is_dir()) {
            println!("skip: the build host has no kernel UAPI headers to make a coexist tree from (/usr/include/linux, asm, asm-generic)");
            return;
        }
        let dir = std::env::temp_dir().join(format!("niji-hc-iquote-{}", std::process::id()));
        let only = "^kernel header via -iquote$";
        let tree = header_check_only(&root, &root.join("libc-include"), &dir.join("work-tree"), only);
        assert_eq!(tree.0, Some(0), "the tree:\n{}", tree.1);
        assert!(!tree.1.contains("case B skipped"), "the tree ships no kernel header, case B runs:\n{}", tree.1);
        let inc = include_copy(&root, &dir);
        for (src, name) in kernel {
            assert!(std::process::Command::new("cp").arg("-rL").arg(src).arg(inc.join(name)).status().unwrap().success());
        }
        let coexist = header_check_only(&root, &inc, &dir.join("work-coexist"), only);
        assert_eq!(coexist.0, Some(0), "the coexist tree:\n{}", coexist.1);
        assert!(coexist.1.contains("NOTE iquote: case B skipped:"), "the coexist tree: no skip note:\n{}", coexist.1);
        assert!(coexist.1.ends_with("header_check: 0 failed of 1\n"), "{}", coexist.1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
