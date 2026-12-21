// XTASK-PLANTS: no spec clause (developer tooling): the plants runner on a toy tree.
use super::*;

/// A toy tree in a fresh temporary directory, and a `--dir` beside it that does not exist yet.
fn toy(name: &str) -> (PathBuf, PathBuf) {
    let base = std::env::temp_dir().join(format!("xtask-plants-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let src = base.join("tree");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::write(src.join("src/value.txt"), "answer=42\nother=7\nother=7\n").unwrap();
    fs::create_dir_all(src.join("target")).unwrap();
    fs::write(src.join("target/stale"), "not copied").unwrap();
    (src, base.join("run"))
}

const CHECK: &str = "grep -q answer=42 src/value.txt || { echo WRONG-ANSWER; exit 1; }";

fn config(src: &Path, dir: &Path, plants: &str) -> Config {
    Config { src: src.to_path_buf(), text: plants.to_string(), plants: parse_plants(plants).unwrap(), dir: dir.to_path_buf(), prepare: sh("true"), timeout: 60, prepare_timeout: 60, uses_products: |_, ps| vec![false; ps.len()], reads_products: |_, ps| vec![false; ps.len()], narrow: |_, ps| vec![None; ps.len()], copies: 1, warm: None, snapshot: toy_snapshot, restore: toy_restore }
}

/// The toy products are `product.txt` at the copy's root.
fn toy_snapshot(dir: &Path, name: &str, root: &Path) -> Result<usize, String> {
    fs::create_dir_all(dir.join(name)).map_err(|e| e.to_string())?;
    fs::copy(root.join("product.txt"), dir.join(name).join("product.txt")).map(|_| 1).map_err(|e| e.to_string())
}

fn toy_restore(dir: &Path, name: &str, root: &Path) -> Result<usize, String> {
    fs::copy(dir.join(name).join("product.txt"), root.join("product.txt")).map(|_| 1).map_err(|e| e.to_string())
}

const PRODUCT_CHECK: &str = "grep -q answer=42 product.txt || { echo WRONG-PRODUCT; exit 1; }";

/// A record file beside the toy tree `src`, outside every copy (PLANTS-COPY-RESET-OUTPUTS: what a plant's build or
/// command writes in the copy is undone after it).
fn record(src: &Path, name: &str) -> PathBuf {
    src.parent().unwrap().join(name)
}

// no spec clause (XTASK-PLANTS-PRODUCTS-REBUILD): a plant seen only through the products is CAUGHT (the baseline
// products alone would let it survive); a command that does not use them reuses the build, which is first rebuilt
// unmutated when the plant before left its mutant in it and the command reads them (PLANTS-PRODUCTS-ONCE: one that
// reads none is not rebuilt for). PLANTS-COPY-RESET-OUTPUTS: the mutant is left in the products only when the build
// rewrote a product in place (here `cp` onto `target/product.txt`: the reset cannot put it back and removes it);
// a build that replaces its products (a new file renamed over each) has them put back exactly, and nothing is
// rebuilt
#[test]
fn a_products_command_gets_the_products_rebuilt_with_the_mutant() {
    for (name, write, restores) in [("products", "cp src/value.txt target/product.txt", true), ("products-renamed", "cp src/value.txt target/p.new && mv target/p.new target/product.txt", false)] {
        let (src, dir) = toy(name);
        // `u2` mutates a file under a crate's `tests/` (`may_change_products == false`), so it reads baseline
        // products without rebuilding mutant products and exercises the unmutated restore path (`so-restore.log`).
        fs::create_dir_all(src.join("crates/a/tests")).unwrap();
        fs::write(src.join("crates/a/tests/u2.txt"), "answer=42\nother=7\nother=7\n").unwrap();
        let check = "grep -q answer=42 target/product.txt || { echo WRONG-PRODUCT; exit 1; }";
        let check_u2 = "grep -q answer=42 crates/a/tests/u2.txt || { echo WRONG-ANSWER; exit 1; }";
        let plants = format!(
            "u1 | src/value.txt | perl:s/(answer=42\\n)other=7/$1other=8/ | {CHECK} | equivalent:other= is not read\n\
                 pr | src/value.txt | lit:answer=42 ==> answer=43 | {check} | msg:WRONG-PRODUCT\n\
                 u3 | src/value.txt | perl:s/answer=42/answer=46/ | {CHECK} | msg:WRONG-ANSWER\n\
                 u2 | crates/a/tests/u2.txt | perl:s/answer=42/answer=44/ | {check_u2} | msg:WRONG-ANSWER\n"
        );
        let mut cfg = config(&src, &dir, &plants);
        let builds = record(&src, "builds.txt");
        cfg.prepare = sh(&format!("mkdir -p target && {write} && echo built >> {}", builds.display()));
        cfg.uses_products = |_, ps| ps.iter().map(|p| p.id == "pr").collect();
        // `u2`'s command reads the products (as a unit test may) without using its plant's.
        cfg.reads_products = |_, ps| ps.iter().map(|p| p.id == "u2").collect();
        let out = run(&cfg);
        assert_eq!(out.verdicts, vec![("u1".into(), Verdict::Equivalent), ("pr".into(), Verdict::Caught), ("u3".into(), Verdict::Caught), ("u2".into(), Verdict::Caught)], "{name}");
        assert_eq!(out.code, EXIT_OK);
        // The baseline, `pr` with its mutant, (rewritten in place) the unmutated rebuild before `u2`; none for
        // `u1` or `u3`.
        assert_eq!(fs::read_to_string(&builds).unwrap().lines().count(), if restores { 3 } else { 2 }, "{name}");
        assert!(dir.join("logs/pr.so.log").is_file());
        assert_eq!(dir.join("logs/u2.so-restore.log").is_file(), restores, "{name}");
        assert!(!dir.join("logs/u1.so.log").exists() && !dir.join("logs/u1.so-restore.log").exists());
        assert!(!dir.join("logs/u3.so.log").exists() && !dir.join("logs/u3.so-restore.log").exists());
        assert_eq!(fs::read_to_string(dir.join("src/target/product.txt")).unwrap(), "answer=42\nother=7\nother=7\n", "{name}");
        let _ = fs::remove_dir_all(src.parent().unwrap());
    }
}

// no spec clause (SO-MUTANT-PRODUCTS): a plant whose command reads only the groups it is rebuilt with keeps the
// other products from the baseline (no full rebuild); a plant whose command reads a product the partial build left
// is not judged on it: the read is seen, the products are rebuilt in full with the mutant and the command runs
// again, so a mutant that only the stale product would hide is CAUGHT, not SURVIVED; a reset that loses a file
// outside target/niji does not stop the next plant's narrowing (SO-MUTANT-PRODUCTS-2)
#[test]
fn a_partial_rebuild_whose_command_reads_a_left_product_runs_again_on_a_full_one() {
    let (src, dir) = toy("partial");
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(crate::so_cache::READS_SCRIPT);
    fs::create_dir_all(src.join("tools")).unwrap();
    fs::copy(&script, src.join(crate::so_cache::READS_SCRIPT)).unwrap();
    fs::create_dir_all(src.join("target/niji")).unwrap();
    if let Err(e) = crate::so_cache::Reads::start_on(&src, &src.join("target/niji"), &src.parent().unwrap().join("probe")) {
        eprintln!("skipped: no unprivileged fanotify read watcher here ({e})");
        return;
    }
    let check = |f: &str| format!("grep -q answer=42 target/niji/{f} || {{ echo WRONG-PRODUCT; exit 1; }}");
    let plants = format!(
        "own | src/value.txt | lit:answer=42 ==> answer=43 | {} | msg:WRONG-PRODUCT\n\
             stale | src/value.txt | lit:answer=42 ==> answer=44 | {} | msg:WRONG-PRODUCT\n",
        check("a.txt"),
        check("b.txt")
    );
    let mut cfg = config(&src, &dir, &plants);
    let builds = record(&src, "builds.txt");
    // `so --products libc` rebuilds a.txt only and lists b.txt as left; `so` rebuilds both. Each build also
    // rewrites target/dep.d in place (as cargo does a dep-info file): the reset loses it, which is outside
    // target/niji, so the products there are still the unmutated full set and the next plant still narrows.
    let put = |f: &str| format!("cp src/value.txt target/niji/{f}.new && mv target/niji/{f}.new target/niji/{f}");
    cfg.prepare = sh(&format!(
        "mkdir -p target/niji && echo \"$0\" >> target/dep.d && {} && if [ \"$0\" = --products ]; then printf '# left\\nb.txt\\n' > target/niji/{}; else {}; fi && echo \"built $0 $1\" >> {}",
        put("a.txt"),
        crate::so::BASELINE_LIST,
        put("b.txt"),
        builds.display()
    ));
    cfg.uses_products = |_, ps| vec![true; ps.len()];
    cfg.reads_products = |_, ps| vec![true; ps.len()];
    cfg.narrow = |_, ps| vec![Some("libc".to_string()); ps.len()];
    let out = run(&cfg);
    assert_eq!(out.verdicts, vec![("own".into(), Verdict::Caught), ("stale".into(), Verdict::Caught)]);
    let built: Vec<String> = fs::read_to_string(&builds).unwrap().lines().map(|l| l.trim().to_string()).collect();
    // The baseline, `own` partial, `stale` partial and then in full.
    assert_eq!(built, ["built sh", "built --products libc", "built --products libc", "built sh"].map(String::from).to_vec(), "{built:?}");
    assert!(!dir.join("logs/own.so-full.log").exists() && dir.join("logs/stale.so-full.log").is_file());
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause (SO-MUTANT-PRODUCTS): the groups a plant's command reads come from its test targets' text; a unit
// test, an unnamed target or another command is unsure (every product)
#[test]
fn a_plant_is_narrowed_to_the_groups_its_test_targets_name() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let cmds = [
        "cargo test -p niji-ld --test runpath_search",
        "cargo test -p niji-ld --lib",
        "cargo test -p niji-ld",
        "cargo xtask so && cargo test -p niji-ld --test runpath_search",
        "cargo test -p niji-ld --lib --test runpath_search",
    ];
    let plants: Vec<Plant> = cmds.iter().map(|c| parse_plants(&format!("x | crates/ld/src/tls.rs | lit:a ==> b | {c} | msg:x\n")).unwrap().remove(0)).collect();
    assert_eq!(plants_narrow(&root, &plants), [Some("libc,ld".to_string()), None, None, None, None]);
    // Every set holds libc (the other products link against it).
    assert_eq!(crate::so::Products::parse("ld").unwrap().to_string(), "libc,ld");
    assert!(crate::so::Products::parse("libc,").is_err() && crate::so::Products::parse("lib").is_err());
}

// no spec clause (PLANTS-UNGROUPED-MUTANTS): an ordinary plant's products (and its baseline) are built ungrouped, a
// plant that measures the layout (marked `layout:traced`, or naming a layout test) is built traced, and each command
// sees its plant's layout in NIJI_LAYOUT_TRACE
#[test]
fn ordinary_plants_build_ungrouped_and_layout_plants_traced() {
    let (src, dir) = toy("layout");
    let product = "grep -q answer=42 product.txt || { echo WRONG-PRODUCT; exit 1; }";
    let (builds, cmds) = (record(&src, "builds.txt"), record(&src, "cmds.txt"));
    let c = cmds.display();
    let plants = format!(
        "or | src/value.txt | lit:answer=42 ==> answer=43 | echo cmd-or=$NIJI_LAYOUT_TRACE >> {c}; {product} | msg:WRONG-PRODUCT\n\
             mk | src/value.txt | perl:s/answer=42/answer=44/ | echo cmd-mk=$NIJI_LAYOUT_TRACE >> {c}; {product} | msg:WRONG-PRODUCT | layout:traced\n\
             nm | src/value.txt | lit:answer=42 ==> answer=45 | echo hot_text_products cmd-nm=$NIJI_LAYOUT_TRACE >> {c}; {product} | msg:WRONG-PRODUCT\n"
    );
    let mut cfg = config(&src, &dir, &plants);
    cfg.prepare = sh(&format!("cp src/value.txt product.txt && echo \"$(head -1 src/value.txt) layout=$NIJI_LAYOUT_TRACE\" >> {}", builds.display()));
    // Only the ordinary plant's command is known to read the products: the layout plants rebuild regardless.
    cfg.uses_products = |_, ps| ps.iter().map(|p| p.id == "or").collect();
    let out = run(&cfg);
    assert_eq!(out.verdicts, vec![("or".into(), Verdict::Caught), ("mk".into(), Verdict::Caught), ("nm".into(), Verdict::Caught)]);
    assert_eq!(out.code, EXIT_OK);
    // Baseline traced, then ungrouped (the first plant's layout last, SO-MUTANT-PRODUCTS); then each plant's mutant
    // in its own layout.
    let builds = fs::read_to_string(&builds).unwrap();
    assert_eq!(builds, "answer=42 layout=1\nanswer=42 layout=ungrouped\nanswer=43 layout=ungrouped\nanswer=44 layout=1\nanswer=45 layout=1\n");
    assert!(dir.join("logs/so.log").is_file() && dir.join("logs/so-traced.log").is_file());
    // The baseline of each command, then the plant's run, each in the plant's layout.
    let cmds = fs::read_to_string(&cmds).unwrap();
    assert_eq!(cmds, "cmd-mk=1\nhot_text_products cmd-nm=1\ncmd-or=ungrouped\ncmd-or=ungrouped\ncmd-mk=1\nhot_text_products cmd-nm=1\n");
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause (PLANTS-UNGROUPED-MUTANTS): a file without layout plants never builds traced
#[test]
fn a_file_without_layout_plants_builds_ungrouped_only() {
    let (src, dir) = toy("ungrouped");
    let plants = format!("pr | src/value.txt | lit:answer=42 ==> answer=43 | {PRODUCT_CHECK} | msg:WRONG-PRODUCT\n");
    let mut cfg = config(&src, &dir, &plants);
    let builds = record(&src, "builds.txt");
    cfg.prepare = sh(&format!("cp src/value.txt product.txt && echo layout=$NIJI_LAYOUT_TRACE >> {}", builds.display()));
    cfg.uses_products = |_, ps| vec![true; ps.len()];
    let out = run(&cfg);
    assert_eq!(out.verdicts, vec![("pr".into(), Verdict::Caught)]);
    assert_eq!(fs::read_to_string(&builds).unwrap(), "layout=ungrouped\nlayout=ungrouped\n");
    assert!(!dir.join("logs/so-traced.log").exists());
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause (PLANTS-BUILD-2): the baseline build and every mutant's build of one run get ONE build tag (the
// variable `so::build_tag` reads), a plants-run tag and not an empty one, so a mutant outside the crates that
// carry the tag does not rebuild them; and the command that tests a mutant sees the same tag
#[test]
fn every_build_of_a_run_gets_one_build_tag() {
    let (src, dir) = toy("tag");
    let (builds, cmds) = (record(&src, "builds.txt"), record(&src, "cmds.txt"));
    let plants = format!(
        "pr | src/value.txt | lit:answer=42 ==> answer=43 | echo cmd=${} >> {}; {PRODUCT_CHECK} | msg:WRONG-PRODUCT\n\
             p2 | src/value.txt | lit:answer=42 ==> answer=44 | {PRODUCT_CHECK} | msg:WRONG-PRODUCT\n",
        crate::so::PLANTS_TAG_ENV,
        cmds.display()
    );
    let mut cfg = config(&src, &dir, &plants);
    cfg.prepare = sh(&format!("cp src/value.txt product.txt && echo ${} >> {}", crate::so::PLANTS_TAG_ENV, builds.display()));
    cfg.uses_products = |_, ps| vec![true; ps.len()];
    let out = run(&cfg);
    assert_eq!(out.verdicts, vec![("pr".into(), Verdict::Caught), ("p2".into(), Verdict::Caught)]);
    let builds = fs::read_to_string(&builds).unwrap();
    let tags: std::collections::BTreeSet<&str> = builds.lines().collect();
    assert!(builds.lines().count() >= 3, "the baseline and each mutant built: {builds:?}");
    assert_eq!(tags.len(), 1, "one tag for every build of the run: {builds:?}");
    // This process's tag, not whatever the environment brought: when this test itself runs under a plants run, a
    // child inherits that run's tag, which would hide a `run_logged` that sets none.
    assert_eq!(tags, std::collections::BTreeSet::from([run_build_tag().as_str()]), "{builds:?}");
    assert!(run_build_tag().starts_with("plants-") && run_build_tag().len() > "plants-".len());
    let cmds = fs::read_to_string(&cmds).unwrap();
    assert!(cmds.lines().all(|l| l == format!("cmd={}", tags.iter().next().unwrap())), "{cmds:?}");
    // PLANTS-WARM-COPY-2: in a warm copy every build and command of every run gets the warm copies' one tag, the
    // same in every copy (PLANTS-ONE-BASELINE); never the run's tag (new each run: the tagged crates would rebuild
    // every run). The record is kept outside the copies: the sync deletes what the tree lacks.
    let base = src.parent().unwrap().to_path_buf();
    let record = base.join("warm-tags.txt");
    let warm_cfg = |dir: &Path| {
        let mut c = Config { warm: Some(base.join("warm")), copies: 2, ..config(&src, dir, &plants) };
        c.prepare = sh(&format!("cp src/value.txt product.txt && echo build $(basename \"$PWD\") $(cat src/value.txt | head -1) ${} >> {}", crate::so::PLANTS_TAG_ENV, record.display()));
        c.uses_products = |_, ps| vec![true; ps.len()];
        c
    };
    for (n, dir) in [base.join("w1"), base.join("w2")].iter().enumerate() {
        let out = run(&warm_cfg(dir));
        assert_eq!(out.verdicts, vec![("pr".into(), Verdict::Caught), ("p2".into(), Verdict::Caught)], "warm run {n}");
        // PLANTS-ONE-BASELINE: copy 2's baseline products are copy 1's set, restored, not built again; its plant
        // (p2) still rebuilds them with its own mutant, which is what catches it.
        let so2 = fs::read_to_string(dir.join("logs-2/so.log")).unwrap();
        assert!(so2.contains("baseline products: restored from copy 1"), "warm run {n}: {so2:?}");
        assert!(fs::read_to_string(dir.join("logs-2/p2.so.log")).is_ok(), "warm run {n}: p2 rebuilt the products with its mutant");
    }
    let lines = fs::read_to_string(&record).unwrap();
    let tagged = |copy: &str| -> Vec<String> { lines.lines().filter_map(|l| l.strip_prefix(&format!("build {copy} "))).map(str::to_string).collect() };
    let tag = warm_build_tag();
    let (b, m1, m2) = (format!("answer=42 {tag}"), format!("answer=43 {tag}"), format!("answer=44 {tag}"));
    assert_eq!(tagged("copy-1"), vec![b.clone(), m1.clone(), b, m1], "copy 1: its baseline and its mutant, each run: {lines:?}");
    assert_eq!(tagged("copy-2"), vec![m2.clone(), m2], "copy 2: only its mutant, each run: {lines:?}");
    assert_eq!(lines.lines().count(), 6, "every build in a warm copy: {lines:?}");
    assert!(!tag.contains(&std::process::id().to_string()));
    // A copy whose restore fails builds its own baseline; so does a copy whose build tag is not the provider's
    // (here copy 2 is cold, its warm copy held by another run: the run's tag).
    let failing = |dir: &Path| Config { restore: |_, _, _| Err("broken set".into()), ..warm_cfg(dir) };
    let failed = run(&failing(&base.join("w3")));
    let held = take_warm(&base.join("warm"), 1).unwrap().expect("copy 2 is free");
    let other_tag = run(&warm_cfg(&base.join("w4")));
    for (what, out, dir) in [("restore fails", failed, base.join("w3")), ("tags differ", other_tag, base.join("w4"))] {
        assert_eq!(out.verdicts, vec![("pr".into(), Verdict::Caught), ("p2".into(), Verdict::Caught)], "{what}");
        let console = fs::read_to_string(dir.join("logs-2/so.log")).unwrap_or_default();
        assert!(!console.contains("restored from copy 1"), "{what}: {console:?}");
        if what == "restore fails" {
            drop(fs::File::open(dir.join("logs-2/so.log")).expect("copy 2 built its own baseline"));
        }
    }
    drop(held);
    let lines = fs::read_to_string(&record).unwrap();
    assert_eq!(lines.lines().filter(|l| l.starts_with("build copy-2 answer=42")).count(), 1, "the failed restore: copy 2 built its baseline: {lines:?}");
    assert_eq!(lines.lines().filter(|l| l.starts_with("build src-2 answer=42")).count(), 1, "the other tag: cold copy 2 built its baseline: {lines:?}");
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause (PLANTS-UNGROUPED-MUTANTS): the commands that measure the start-up layout
#[test]
fn which_commands_target_the_layout() {
    for cmd in [
        "cargo test -p niji-products --test image -- hot_text_products::",
        "cargo test -p niji-products --test=image",
        "cargo test -p niji-products --test image",
        "cargo nextest run -p niji-products -E 'test(/^cold_bss_products::/)'",
        "cargo xtask layout-check",
        "cargo xtask affected --only test:niji:hot_text_products --run",
        "cargo xtask affected --files csys/src/x.c --run",
    ] {
        assert!(targets_layout(cmd), "{cmd}");
    }
    for cmd in [
        "cargo test -p niji --test stdio_short_io",
        "cargo xtask affected --only conformance:s27_dladdr --with-exports --run",
        "cargo xtask affected --files csys/src/x.c --list",
        "cargo test -p xtask --bin xtask affected::tests --run",
        "cargo test -p xtask --bin xtask layout::tests",
        "cargo test -p niji --test hot_text_products_helper",
        "cargo test -p niji-products --test text",
        "cargo test -p niji-products --test=system image",
    ] {
        assert!(!targets_layout(cmd), "{cmd}");
    }
}

// no spec clause (XTASK-PLANT-BUILD-OPT, D-X.212): one `cargo test -p xtask` of a filtered set or of `--test`
// targets gets the unoptimised profile as `--config` after `cargo`; a whole unit-test run, another package, another
// program or several commands run as written
#[test]
fn filtered_xtask_test_commands_get_the_unoptimised_profile() {
    let o0 = "cargo --config profile.dev.package.xtask.opt-level=0 test";
    for (cmd, want) in [
        ("cargo test -p xtask --bin xtask -- affected::tests::a affected::tests::b", "-p xtask --bin xtask -- affected::tests::a affected::tests::b"),
        ("cargo test -p xtask locales::", "-p xtask locales::"),
        ("cargo test --package=xtask --test website", "--package=xtask --test website"),
        ("sh -c 'cargo test -p xtask --bin xtask plants::'", "-p xtask --bin xtask plants::"),
        ("cargo test -p xtask --bin xtask \"a b\" -- --exact", "-p xtask --bin xtask 'a b' -- --exact"),
    ] {
        assert_eq!(xtask_unoptimised(cmd), Some(format!("{o0} {want}")), "{cmd}");
    }
    for cmd in [
        "cargo test -p xtask --bin xtask",
        "cargo test -p xtask",
        "cargo test -p xtask --bins",
        "cargo test -p xtask --lib --test website",
        "cargo test -p niji --test stdio_short_io fflush",
        "cargo xtask affected --run --files records/compat/COMPAT-1.toml",
        "cargo test -p xtask --bin xtask a && cargo test -p xtask --bin xtask b",
        "cargo test -p xtask --test website | tail",
        "cargo --config x=1 test -p xtask --bin xtask a",
    ] {
        assert_eq!(xtask_unoptimised(cmd), None, "{cmd}");
    }
}

// no spec clause (XTASK-PLANT-BUILD-OPT, D-X.212): an unoptimised baseline is kept only when it passed and its
// tests (every test binary's `finished in`) took at most XTASK_UNOPT_TEST_SECS
#[test]
fn an_unoptimised_baseline_is_kept_only_when_it_passes_with_short_tests() {
    let result = |secs: &str| format!("test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in {secs}s\n");
    let two = format!("running 2 tests\n{}\n     Running tests/website.rs\n{}", result("1.50"), result("3.25"));
    let ok = End::Exited(0);
    assert_eq!(keeps_unoptimised(ok, &two), Ok(4.75));
    assert_eq!(keeps_unoptimised(ok, &result("20.00")), Ok(20.0));
    assert_eq!(keeps_unoptimised(ok, &format!("{}{}", result("15.00"), result("6.00"))), Err("its tests took 21.0 s, over 20 s".into()));
    assert_eq!(keeps_unoptimised(ok, "   Compiling xtask v0.1.0\n"), Err("no test result line".into()));
    assert_eq!(keeps_unoptimised(End::Exited(101), &result("0.10")), Err("exit 101".into()));
    assert_eq!(keeps_unoptimised(End::Limit, ""), Err("timed out".into()));
}

// no spec clause (XTASK-PLANT-BUILD-OPT, D-X.212): end to end on a toy `xtask` crate (opt-level 1 in its manifest)
// whose build script records the opt-level: a command whose unoptimised baseline passes runs its baseline and plant
// at 0; one whose unoptimised baseline fails runs both as written (1); both plants are caught
#[test]
fn a_filtered_xtask_test_command_runs_unoptimised_unless_its_baseline_fails() {
    let (src, dir) = toy("unoptimised");
    let w = |rel: &str, text: &str| fs::write(src.join(rel), text).unwrap();
    w("Cargo.toml", "[package]\nname = \"xtask\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n\n[profile.dev.package.xtask]\nopt-level = 1\n");
    w("build.rs", "fn main() { println!(\"cargo:rustc-env=PLANT_OPT_LEVEL={}\", std::env::var(\"OPT_LEVEL\").unwrap()); }\n");
    w("src/main.rs", "fn main() {}\nconst ANSWER: u32 = 42;\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn any_level() {\n        println!(\"PLANT-OPT-LEVEL {}\", env!(\"PLANT_OPT_LEVEL\"));\n        assert_eq!(super::ANSWER, 42);\n    }\n    #[test]\n    fn optimised_only() {\n        println!(\"PLANT-OPT-LEVEL {}\", env!(\"PLANT_OPT_LEVEL\"));\n        assert_ne!(env!(\"PLANT_OPT_LEVEL\"), \"0\");\n        assert_eq!(super::ANSWER, 42);\n    }\n}\n");
    let plants = "kept | src/main.rs | lit:ANSWER: u32 = 42 ==> ANSWER: u32 = 43 | cargo test -p xtask --bin xtask any_level | msg:any_level.*FAILED\n\
                      fallback | src/main.rs | lit:ANSWER: u32 = 42 ==> ANSWER: u32 = 44 | cargo test -p xtask --bin xtask optimised_only | msg:optimised_only.*FAILED\n";
    let mut cfg = config(&src, &dir, plants);
    cfg.timeout = 300;
    let out = run(&cfg);
    assert_eq!(out.verdicts, vec![("kept".to_string(), Verdict::Caught), ("fallback".to_string(), Verdict::Caught)]);
    let log = |name: &str| fs::read_to_string(dir.join("logs").join(name)).unwrap_or_default();
    assert!(log("baseline-1-unoptimised.log").contains("test result: ok"), "{}", log("baseline-1-unoptimised.log"));
    assert!(!dir.join("logs/baseline-1.log").exists(), "a kept unoptimised baseline is the baseline");
    assert!(log("kept.log").contains("PLANT-OPT-LEVEL 0"), "{}", log("kept.log"));
    assert!(log("baseline-2-unoptimised.log").contains("PLANT-OPT-LEVEL 0"), "{}", log("baseline-2-unoptimised.log"));
    assert!(log("baseline-2.log").contains("test result: ok"), "{}", log("baseline-2.log"));
    assert!(log("fallback.log").contains("PLANT-OPT-LEVEL 1"), "{}", log("fallback.log"));
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause (XTASK-PLANT-BUILD-OPT with SO-MUTANT-PRODUCTS, D-X.212): a filtered xtask test command kept
// unoptimised that reads a product its partial rebuild left runs again, after the full rebuild, still unoptimised
#[test]
fn an_unoptimised_command_that_reads_a_left_product_runs_again_unoptimised() {
    let (src, dir) = toy("unoptimised-rerun");
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(crate::so_cache::READS_SCRIPT);
    fs::create_dir_all(src.join("tools")).unwrap();
    fs::copy(&script, src.join(crate::so_cache::READS_SCRIPT)).unwrap();
    fs::create_dir_all(src.join("target/niji")).unwrap();
    if let Err(e) = crate::so_cache::Reads::start_on(&src, &src.join("target/niji"), &src.parent().unwrap().join("probe")) {
        eprintln!("skipped: no unprivileged fanotify read watcher here ({e})");
        return;
    }
    let w = |rel: &str, text: &str| fs::write(src.join(rel), text).unwrap();
    w("Cargo.toml", "[package]\nname = \"xtask\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n\n[profile.dev.package.xtask]\nopt-level = 1\n");
    w("build.rs", "fn main() { println!(\"cargo:rustc-env=PLANT_OPT_LEVEL={}\", std::env::var(\"OPT_LEVEL\").unwrap()); }\n");
    w("src/main.rs", "fn main() {}\nconst ANSWER: u32 = 42;\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn reads_left() {\n        println!(\"PLANT-OPT-LEVEL {}\", env!(\"PLANT_OPT_LEVEL\"));\n        let left = std::fs::read_to_string(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/target/niji/b.txt\")).unwrap();\n        assert!(left.contains(\"answer=42\"));\n        assert_eq!(super::ANSWER, 42);\n    }\n}\n");
    let plants = "rerun | src/main.rs | lit:ANSWER: u32 = 42 ==> ANSWER: u32 = 43 | cargo test -p xtask --bin xtask reads_left | msg:reads_left.*FAILED\n";
    let mut cfg = config(&src, &dir, plants);
    cfg.timeout = 300;
    // `so --products libc` lists b.txt as left from the baseline; `so` writes it (as the partial-rebuild test).
    cfg.prepare = sh(&format!(
        "mkdir -p target/niji && if [ \"$0\" = --products ]; then printf '# left\\nb.txt\\n' > target/niji/{}; else cp src/value.txt target/niji/b.txt.new && mv target/niji/b.txt.new target/niji/b.txt; fi",
        crate::so::BASELINE_LIST
    ));
    cfg.uses_products = |_, ps| vec![true; ps.len()];
    cfg.reads_products = |_, ps| vec![true; ps.len()];
    cfg.narrow = |_, ps| vec![Some("libc".to_string()); ps.len()];
    let out = run(&cfg);
    assert_eq!(out.verdicts, vec![("rerun".to_string(), Verdict::Caught)]);
    let log = |name: &str| fs::read_to_string(dir.join("logs").join(name)).unwrap_or_default();
    assert!(dir.join("logs/rerun.so-full.log").is_file(), "the left product's read was not seen");
    assert!(log("rerun.log").contains("PLANT-OPT-LEVEL 0"), "{}", log("rerun.log"));
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause (XTASK-PLANTS-PRODUCTS-REBUILD): a mutant whose products do not build is judged on the build's log
#[test]
fn a_mutant_that_breaks_the_products_build_is_judged_on_its_log() {
    let (src, dir) = toy("nobuild");
    let plants = format!("nb | src/value.txt | lit:answer=42 ==> answer=99 | {PRODUCT_CHECK} | msg:BUILD-BROKE\n");
    let mut cfg = config(&src, &dir, &plants);
    cfg.prepare = sh("grep -q answer=99 src/value.txt && { echo BUILD-BROKE; exit 1; }; cp src/value.txt product.txt");
    cfg.uses_products = |_, ps| vec![true; ps.len()];
    let out = run(&cfg);
    assert_eq!(out.verdicts, vec![("nb".into(), Verdict::Caught)]);
    assert!(!dir.join("logs/nb.log").exists(), "the command must not run on a mutant that does not build");
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause (XTASK-PLANTS-PRODUCTS-REBUILD): only a plain `cargo test` of named targets none of which uses the
// products skips the rebuild
#[test]
fn which_commands_use_the_products() {
    let lookup = |k: Option<&str>, t: &str| match (k, t) {
        (Some("niji") | None, "catalogs_products") => Some(true),
        (Some("niji") | None, "stdio_short_io") => Some(false),
        _ => None,
    };
    for (cmd, want) in [
        ("cargo test -p niji --test stdio_short_io", false),
        ("cargo test -p niji --test=stdio_short_io short_write -- --test-threads 1", false),
        ("cargo test -p xtask --bin xtask plants::", false),
        ("cargo test -p niji --lib diag", false),
        ("cargo test -p niji --test catalogs_products", true),
        ("cargo test -p niji --test stdio_short_io --test catalogs_products", true),
        ("cargo test -p niji --test unknown_target", true),
        ("cargo test -p niji", true),
        ("cargo test -p niji --tests", true),
        ("cargo test -p niji --test stdio_short_io && true", true),
        ("cargo xtask affected --only conformance:printf --with-exports --run", true),
        ("sh tests/oracle/run.sh", true),
    ] {
        assert_eq!(judged(cmd, lookup, |_, _, _| false, &[]).0, want, "{cmd}");
    }
}

/// (uses, reads) of `cmd` by a [`Judge`] made of a target lookup by name (the filters left out), a unit-test rule
/// and the files of a toy tree.
fn judged(cmd: &str, lookup: impl Fn(Option<&str>, &str) -> Option<bool>, units: impl Fn(Option<&str>, &[String], bool) -> bool, files: &[(&str, &str)]) -> (bool, bool) {
    let target = |k: Option<&str>, t: &str, _: &[String], _: bool| lookup(k, t);
    let file = |p: &str| files.iter().find(|(f, _)| *f == p).map(|(_, t)| t.to_string());
    let judge = Judge { target: &target, units: &units, file: &file };
    (cmd_uses_products(cmd, &judge), cmd_reads_products(cmd, &judge))
}

// no spec clause (PLANTS-REBUILD-ONLY-NEEDED): `cargo xtask transcript check` of files whose command is the xtask
// binary itself (ldconfig) and whose text names no products reads none; any other command, a directory, an option,
// `record`, a missing or unparsable file or a text naming the products may
#[test]
fn transcript_checks_of_ldconfig_read_no_products() {
    let ld = "name: quiet\nclause: s31_2_c_1\ncommand: ldconfig\narg: -r\narg: @ROOT@\n";
    let files = [
        ("v/a.transcript", ld),
        ("v/b.transcript", ld),
        ("v/getconf.transcript", "name: g\nclause: none (toy)\ncommand: getconf\narg: PAGESIZE\n"),
        ("v/linked.transcript", "name: l\nclause: none (toy)\ncommand: ldconfig\nnamespace: user\nbind: lib /target/niji/lib\n"),
        ("v/bad.transcript", "command ldconfig\n"),
        ("v/notes.txt", ld),
    ];
    // The products-naming fixture parses, so only its text makes it read them.
    let linked = files.iter().find(|(f, _)| *f == "v/linked.transcript").map(|(_, t)| *t).unwrap_or_default();
    assert_eq!(crate::transcript::command_of(linked).as_deref(), Some("ldconfig"));
    let lookup = |_: Option<&str>, _: &str| None;
    for (cmd, want) in [
        ("cargo xtask transcript check v/a.transcript", false),
        ("cargo xtask transcript check v/a.transcript v/b.transcript", false),
        ("sh -c 'cargo xtask transcript check v/a.transcript && cargo xtask headers-gen'", false),
        ("cargo xtask transcript check v/a.transcript v/getconf.transcript", true),
        ("cargo xtask transcript check v/linked.transcript", true),
        ("cargo xtask transcript check v/bad.transcript", true),
        ("cargo xtask transcript check v/absent.transcript", true),
        ("cargo xtask transcript check v/notes.txt", true),
        ("cargo xtask transcript check v", true),
        ("cargo xtask transcript check ./v/a.transcript", true),
        ("cargo xtask transcript check v/a.transcript --niji ldconfig=/x", true),
        ("cargo xtask transcript record v/a.transcript", true),
        ("cargo xtask transcript check", true),
        ("cargo xtask so && cargo xtask transcript check v/a.transcript", true),
    ] {
        assert_eq!(judged(cmd, lookup, |_, _, _| false, &files), (want, want), "uses, reads: {cmd}");
    }
}

// no spec clause (PLANTS-REBUILD-ONLY-NEEDED): a test target whose text names the products is narrowed to the tests
// the plant's command selects, judged on the tree and on the tree with the plant's mutant; a walk that is unsure
// keeps the whole-target verdict
#[test]
fn selected_tests_of_a_products_target_are_judged_by_what_they_reach() {
    let copy = std::env::temp_dir().join(format!("plants-reach.{}", std::process::id()));
    let _ = fs::remove_dir_all(&copy);
    let w = |rel: &str, text: &str| {
        let p = copy.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    };
    w("Cargo.toml", "[workspace]\nmembers = [\"crates/k\"]\n");
    w("crates/k/Cargo.toml", "[package]\nname = \"niji-k\"\n");
    w("crates/k/src/lib.rs", "pub fn f() {}\n");
    let t = "fn product() -> bool { std::path::Path::new(\"target/niji/ld.so\").exists() }\nfn model() -> bool { true }\n#[test]\nfn quick_one() { assert!(model()); }\n#[test]\nfn on_product() { assert!(product()); }\n";
    w("crates/k/tests/t.rs", t);
    w("crates/k/tests/m.rs", &format!("{t}\nmacro_rules! m {{ () => {{ #[test] fn quick_gen() {{}} }} }}\nm!();\n"));
    let plant = |id: &str, path: &str, pattern: &str, cmd: &str| parse_line(&format!("{id} | {path} | {pattern} | {cmd} | msg:x")).unwrap();
    let plants = [
        plant("quick", "crates/k/src/lib.rs", "lit:pub fn f() {} ==> pub fn f() { panic!() }", "cargo test -p niji-k --test t quick"),
        plant("exact", "crates/k/src/lib.rs", "lit:pub fn f() {} ==> pub fn f() { panic!() }", "cargo test -p niji-k --test t quick_one -- --exact"),
        plant("product", "crates/k/src/lib.rs", "lit:pub fn f() {} ==> pub fn f() { panic!() }", "cargo test -p niji-k --test t on_product"),
        plant("all", "crates/k/src/lib.rs", "lit:pub fn f() {} ==> pub fn f() { panic!() }", "cargo test -p niji-k --test t"),
        plant("none", "crates/k/src/lib.rs", "lit:pub fn f() {} ==> pub fn f() { panic!() }", "cargo test -p niji-k --test t absent"),
        plant("mutant", "crates/k/tests/t.rs", "lit:assert!(model()) ==> assert!(product())", "cargo test -p niji-k --test t quick"),
        plant("macro", "crates/k/src/lib.rs", "lit:pub fn f() {} ==> pub fn f() { panic!() }", "cargo test -p niji-k --test m quick"),
    ];
    assert_eq!(plants_use_products(&copy, &plants), [false, false, true, true, true, true, true]);
    assert_eq!(plants_read_products(&copy, &plants), [false, false, true, true, true, true, true]);
    let _ = fs::remove_dir_all(&copy);
}

// no spec clause: an xtask test target is judged by the products text rule (Repo leaves xtask out); one naming
// the products, a support directory, another package or no file at all stays unsure (rebuild)
#[test]
fn xtask_test_targets_are_judged_by_their_text() {
    let copy = std::env::temp_dir().join(format!("plants-xtask-tests.{}", std::process::id()));
    let _ = fs::remove_dir_all(&copy);
    let tests = copy.join("xtask/tests");
    fs::create_dir_all(tests.join("helpers")).unwrap();
    fs::write(tests.join("plain.rs"), "fn main() { run(env!(\"CARGO_BIN_EXE_xtask\")); }\n").unwrap();
    fs::write(tests.join("linked.rs"), "let a = root.join(\"target/niji/lib\");\n").unwrap();
    fs::write(tests.join("helped.rs"), "mod helpers;\n").unwrap();
    let got = |k: Option<&str>, n: &str| xtask_test_uses_products(&copy, k, n);
    assert_eq!(got(Some("xtask"), "plain"), Some(false));
    assert_eq!(got(Some("xtask"), "linked"), Some(true));
    assert_eq!(got(Some("xtask"), "helped"), None);
    assert_eq!(got(Some("xtask"), "absent"), None);
    assert_eq!(got(Some("xtask"), "../plain"), None);
    assert_eq!(got(None, "plain"), None);
    assert_eq!(got(Some("niji"), "plain"), None);
    let _ = fs::remove_dir_all(&copy);
}

// no spec clause: a plant its command catches is CAUGHT, a declared one with no msg is WARN-RC-ONLY, the copy has no target/
#[test]
fn a_caught_plant_exits_zero_and_is_restored() {
    let (src, dir) = toy("caught");
    let plants = format!("p1 | src/value.txt | lit:answer=42 ==> answer=43 | {CHECK} | msg:WRONG-ANSWER\np2 | src/value.txt | perl:s/answer=4\\d/answer=0/ | {CHECK}\n");
    let out = run(&config(&src, &dir, &plants));
    assert_eq!(out.verdicts, vec![("p1".to_string(), Verdict::Caught), ("p2".to_string(), Verdict::WarnRcOnly)]);
    assert_eq!(out.code, EXIT_OK);
    assert_eq!(fs::read_to_string(dir.join("src/src/value.txt")).unwrap(), "answer=42\nother=7\nother=7\n");
    assert!(!dir.join("src/target").exists(), "target/ must not be copied");
    assert!(dir.join("logs/p1.log").is_file());
    let results = fs::read_to_string(dir.join("results.txt")).unwrap();
    assert!(results.starts_with(&plants), "results.txt keeps the plants file: {results}");
    assert!(results.contains("\n# p1: CAUGHT, caught by no test the log names\n# p2: WARN-RC-ONLY, caught by "), "{results}");
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause (PLANTS-COPY-RESET-OUTPUTS, team finding #29): every file a plant's command wrote in the copy is
// put back after the plant, however the command ended (failed after writing, killed by --timeout half-way), in the
// source area (a generated file the tree holds, one a baseline made) and in target/ (a file only the mutant makes),
// so a later plant whose command does not regenerate them gets the verdict it gets alone; in a cold copy and a warm
// one alike
#[test]
fn a_plant_never_sees_files_an_earlier_plants_command_wrote() {
    let (src, _) = toy("leftovers");
    fs::create_dir_all(src.join("gen")).unwrap();
    fs::write(src.join("gen/out.txt"), "answer=42\nother=7\nother=7\n").unwrap();
    fs::write(src.join("src/note.txt"), "# a note\n").unwrap();
    let regen = "cp src/value.txt gen/out.txt && cp src/value.txt gen/made.txt";
    // gen/made.txt is made by A's baseline (B alone has none).
    let reads = "grep -q answer=42 gen/out.txt && { test ! -e gen/made.txt || grep -q answer=42 gen/made.txt; } && test ! -e target/marker || { echo LEFTOVER; exit 1; }";
    let b = |id: &str| format!("{id} | src/note.txt | lit:a note ==> a note, {id} | {reads} | equivalent:a comment\n");
    let plants = [
        format!("A | src/value.txt | lit:answer=42 ==> answer=43 | {regen} && grep -q answer=42 gen/out.txt || {{ echo A-WRONG; exit 1; }} | msg:A-WRONG\n"),
        b("B1"),
        "D | src/value.txt | lit:answer=42 ==> answer=47 | if grep -q answer=47 src/value.txt; then echo answer=0 > gen/out.txt; echo answer=0 > gen/made.txt; sleep 60; fi; true\n".to_string(),
        b("B2"),
        "E | src/value.txt | lit:answer=42 ==> answer=48 | if grep -q answer=48 src/value.txt; then mkdir -p target && touch target/marker && echo E-WRONG && exit 1; fi | msg:E-WRONG\n".to_string(),
        b("B3"),
    ]
    .concat();
    let base = src.parent().unwrap().to_path_buf();
    for (n, warm) in [None, Some(base.join("warm"))].into_iter().enumerate() {
        let mut cfg = Config { warm, ..config(&src, &base.join(format!("run-{n}")), &plants) };
        cfg.timeout = 3;
        let out = run(&cfg);
        let v = |id: &str, v: Verdict| (id.to_string(), v);
        assert_eq!(out.verdicts, vec![v("A", Verdict::Caught), v("B1", Verdict::Equivalent), v("D", Verdict::CaughtTimeout), v("B2", Verdict::Equivalent), v("E", Verdict::Caught), v("B3", Verdict::Equivalent)], "run {n}");
        assert_eq!(out.code, EXIT_OK, "run {n}");
    }
    // Alone, B gets the same verdict.
    let out = run(&config(&src, &base.join("alone"), &b("B1")));
    assert_eq!(out.verdicts, vec![("B1".to_string(), Verdict::Equivalent)]);
    let _ = fs::remove_dir_all(&base);
}

// no spec clause (PLANTS-WARM-COPY): a run in the role's warm copy judges as a cold run does, and the next run brings
// the copy back to the tree by content: a mutant a killed run left (its mtime older than the build made from it) is
// written again with a fresh mtime, an unchanged file keeps its mtime, a path the tree lacks goes, and target/ keeps
// cargo's cache only (no products, test scratch or uplifted binaries), so no run tests a left mutant
#[test]
fn a_warm_copy_is_synced_by_content_and_never_tests_a_left_mutant() {
    let (src, dir) = toy("warm");
    fs::write(src.join("src/keep.txt"), "kept\n").unwrap();
    fs::create_dir_all(src.join("fuzz")).unwrap();
    fs::write(src.join("fuzz/Cargo.toml"), "").unwrap();
    let base = src.parent().unwrap().to_path_buf();
    let plants = format!("p1 | src/value.txt | lit:answer=42 ==> answer=43 | {CHECK} | msg:WRONG-ANSWER\n");
    let warm_cfg = |dir: &Path| Config { warm: Some(base.join("warm")), ..config(&src, dir, &plants) };
    let out = run(&warm_cfg(&dir));
    assert_eq!((out.verdicts, out.code), (vec![("p1".to_string(), Verdict::Caught)], EXIT_OK));
    let copy = base.join("warm/copy-1");
    assert!(!dir.join("src").exists() && copy.join("src/keep.txt").is_file(), "the warm copy is used, not a cold one");
    // What a killed run leaves behind.
    let left = copy.join("src/value.txt");
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
    fs::write(&left, "answer=43\nother=7\nother=7\n").unwrap();
    for f in [&left, &copy.join("src/keep.txt")] {
        fs::File::options().write(true).open(f).unwrap().set_modified(old).unwrap();
    }
    fs::write(copy.join("stray.txt"), "x").unwrap();
    for d in ["target/niji", "target/tmp/t", "target/debug/.fingerprint/a", "target/debug/deps", "target/debug/niji-deps", "target/product/ld-pie/release/.fingerprint", "fuzz/target/x"] {
        fs::create_dir_all(copy.join(d)).unwrap();
    }
    for (f, text) in [("target/niji/libc.a", "stale"), ("target/debug/xtask", "uplifted"), ("target/debug/deps/kept", "cache"), ("target/CACHEDIR.TAG", "tag"), ("target/needed.sh", "log")] {
        fs::write(copy.join(f), text).unwrap();
    }
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(copy.join("target/tmp/t"), fs::Permissions::from_mode(0o000)).unwrap();
    }
    // A killed run's pre-plant links (PLANTS-COPY-RESET-OUTPUTS): its CACHEDIR.TAG must not save them from the prune.
    fs::create_dir_all(copy.join(reset::BACKUP).join("target")).unwrap();
    fs::write(copy.join(reset::BACKUP).join("target/CACHEDIR.TAG"), "tag").unwrap();
    let before = std::time::SystemTime::now();
    let s = sync_warm(&src, &copy).unwrap();
    assert_eq!((s.written, s.deleted), (1, 1), "only the left mutant rewritten, only stray.txt deleted");
    assert_eq!(fs::read_to_string(&left).unwrap(), "answer=42\nother=7\nother=7\n");
    assert!(fs::metadata(&left).unwrap().modified().unwrap() >= before, "the rewritten file has a fresh mtime");
    assert_eq!(fs::metadata(copy.join("src/keep.txt")).unwrap().modified().unwrap(), old, "an unchanged file is not rewritten");
    for gone in [reset::BACKUP, "stray.txt", "target/niji", "target/tmp", "target/needed.sh", "target/debug/niji-deps", "target/debug/xtask", "fuzz/target/x"] {
        assert!(fs::symlink_metadata(copy.join(gone)).is_err(), "{gone} kept in the warm copy");
    }
    for kept in ["target/CACHEDIR.TAG", "target/debug/deps/kept", "target/debug/.fingerprint/a", "target/product/ld-pie/release/.fingerprint"] {
        assert!(copy.join(kept).exists(), "{kept} (cargo's cache) removed");
    }
    // The mutant again, and a full run: its baseline would fail on it.
    fs::write(&left, "answer=43\nother=7\nother=7\n").unwrap();
    let out = run(&warm_cfg(&base.join("run-2")));
    assert_eq!((out.verdicts, out.code), (vec![("p1".to_string(), Verdict::Caught)], EXIT_OK));
    assert_eq!(fs::read_to_string(&left).unwrap(), "answer=42\nother=7\nother=7\n");
    // A copy the sync cannot bring to the tree is not used: the tree loses fuzz/, which the copy keeps around its
    // protected fuzz/target.
    fs::remove_dir_all(src.join("fuzz")).unwrap();
    let e = sync_warm(&src, &copy).err().expect("a copy that still differs from the tree is refused");
    assert!(e.contains("still differs") || e.contains("rsync failed"), "{e}");
    let _ = fs::remove_dir_all(&base);
}

// no spec clause (PLANTS-BUILD-WHAT-IS-READ): a copy whose plants were judged to read no products holds none, warm
// or cold: a command that reads them anyway fails its baseline, an error, never a SURVIVED
#[test]
fn a_copy_that_builds_no_products_holds_none() {
    let (src, _) = toy("noproducts");
    let base = src.parent().unwrap().to_path_buf();
    let plants = "p1 | src/value.txt | lit:answer=42 ==> answer=43 | cat target/niji/libc.so.6 | msg:x\n";
    let warm_cfg = |dir: &str| Config { warm: Some(base.join("warm")), ..config(&src, &base.join(dir), plants) };
    assert_eq!(run(&config(&src, &base.join("cold"), plants)).code, EXIT_BASELINE, "cold");
    let _ = run(&warm_cfg("run-0"));
    let stale = base.join("warm/copy-1/target/niji/libc.so.6");
    fs::create_dir_all(stale.parent().unwrap()).unwrap();
    fs::write(&stale, "stale").unwrap();
    assert_eq!(run(&warm_cfg("run-1")).code, EXIT_BASELINE, "a warm copy's earlier set is not read");
    let _ = fs::remove_dir_all(&base);
}

// no spec clause (PLANTS-WARM-COPY): a warm copy another run holds is never shared: this run copies cold into --dir,
// and the warm copy is free again once its holder ends
#[test]
fn a_busy_warm_copy_gives_a_cold_copy() {
    let (src, dir) = toy("warmbusy");
    let warm = src.parent().unwrap().join("warm");
    let held = take_warm(&warm, 0).unwrap().expect("a new warm copy is free");
    let plants = format!("p1 | src/value.txt | lit:answer=42 ==> answer=43 | {CHECK} | msg:WRONG-ANSWER\n");
    let out = run(&Config { warm: Some(warm.clone()), ..config(&src, &dir, &plants) });
    assert_eq!((out.verdicts, out.code), (vec![("p1".to_string(), Verdict::Caught)], EXIT_OK));
    assert!(dir.join("src/src/value.txt").is_file() && !warm.join("copy-1").exists(), "a cold copy, the busy warm copy untouched");
    drop(held);
    // XTASK-FILE-LOCK (D-X.1011): the lock ends with its holder, at once, even while a child another thread is spawning
    // shares its open file description (until that child's exec closes it). A duplicate kept open stands in for such a
    // child, after real children spawned without pause beside 200 takes and releases.
    let stop = std::sync::atomic::AtomicBool::new(false);
    let busy = std::thread::scope(|s| {
        s.spawn(|| {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                let _ = std::process::Command::new("true").status();
            }
        });
        let busy = (0..200).filter(|_| take_warm(&warm, 0).unwrap().is_none()).count();
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        busy
    });
    assert_eq!(busy, 0, "of 200 takes beside a spawning thread, each just after the last release, {busy} found the copy busy: the lock outlived its holder");
    let again = take_warm(&warm, 0).unwrap().expect("the lock ends with its holder");
    let child = again._lock.file().try_clone().unwrap();
    drop(again);
    assert!(take_warm(&warm, 0).unwrap().is_some(), "a duplicate of the lock's file kept the lock: the lock outlived its holder");
    drop(child);
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

/// PLANTS-WARM-BUDGET: a warm copy `<pool>/<name>` of 1 MiB that does not compress, last used `age` seconds ago (its lock
/// file's mtime).
fn pool_copy(pool: &Path, name: &str, age: u64) -> PathBuf {
    let copy = pool.join(name);
    fs::create_dir_all(&copy).unwrap();
    let mut x: u64 = 0x9e37_79b9_7f4a_7c15 ^ age;
    let data: Vec<u8> = (0..1 << 20)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect();
    fs::write(copy.join("data"), data).unwrap();
    let lock = fs::File::create(pool.join(format!("{name}.lock"))).unwrap();
    lock.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age)).unwrap();
    copy
}

/// PLANTS-WARM-BUDGET: set the pool's budget to `mib` MiB.
fn set_budget(pool: &Path, mib: f64) {
    fs::write(pool.join(BUDGET_FILE), format!("{}\n", mib / 1024.0)).unwrap();
}

// no spec clause (PLANTS-WARM-BUDGET): over the budget the host's warm copies (every role's) go least recently used
// first, only as many as the copy being taken needs (sized as the largest copy when it is new); a run's take is its use
#[test]
fn warm_copies_over_budget_go_least_recently_used_first() {
    let pool = std::env::temp_dir().join(format!("xtask-plants-budget-lru-{}", std::process::id()));
    let _ = fs::remove_dir_all(&pool);
    let oldest = pool_copy(&pool, "r1/copy-1", 3000);
    let middle = pool_copy(&pool, "r2/copy-2", 2000);
    let newest = pool_copy(&pool, "r2/copy-1", 1000);
    fs::create_dir_all(pool.join("r1/copy-9")).unwrap();
    let before = fs::metadata(pool.join("r2/copy-1.lock")).unwrap().modified().unwrap();
    set_budget(&pool, 10.0);
    let used = take_warm(&pool.join("r2"), 0).unwrap().expect("r2 copy 1 is free");
    assert!(fs::metadata(pool.join("r2/copy-1.lock")).unwrap().modified().unwrap() > before, "taking a copy records its use");
    let f = fit_budget(&pool.join("r2"), &used).unwrap();
    assert!(f.fits && f.evicted.is_empty(), "within the budget nothing goes: {}", f.summary);
    drop(used);
    let order: Vec<PathBuf> = pool_copies(&pool).into_iter().map(|c| c.path).collect();
    assert_eq!(order, vec![oldest.clone(), middle.clone(), newest.clone()], "least recently used first; a copy without a lock file is none");
    // A new copy needs as much as the largest: 4 MiB of copies in 3.5 MiB, so the oldest goes and only it.
    set_budget(&pool, 3.5);
    let new = take_warm(&pool.join("r1"), 1).unwrap().expect("r1 copy 2 is free");
    let f = fit_budget(&pool.join("r1"), &new).unwrap();
    assert!(f.fits, "{}", f.summary);
    assert_eq!(f.evicted.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>(), vec![oldest.clone()], "{}", f.summary);
    assert!(!oldest.exists() && middle.exists() && newest.exists(), "the least recently used copy went, the others stay");
    assert!(pool.join("r1/copy-1.lock").is_file(), "an evicted copy's lock file stays: a run may hold it open");
    let _ = fs::remove_dir_all(&pool);
}

// no spec clause (PLANTS-WARM-BUDGET): a warm copy another run holds is never evicted; when the copies that are free
// cannot make room, they stay unless the pool without the run's copy is over the budget, the run's copy does not
// fit, goes (this run holds it), and the run copies cold and passes
#[test]
fn a_held_warm_copy_is_never_evicted_and_a_run_over_budget_goes_cold() {
    let (src, dir) = toy("warmbudget");
    let pool = src.parent().unwrap().join("pool");
    let held_copy = pool_copy(&pool, "other/copy-1", 3000);
    let free_copy = pool_copy(&pool, "other/copy-2", 2000);
    let held = take_warm(&pool.join("other"), 0).unwrap().expect("a new pool's copy is free");
    let own = pool_copy(&pool, "role/copy-2", 1000);
    fs::copy(own.join("data"), own.join("more")).unwrap();
    let lock = fs::OpenOptions::new().write(true).open(pool.join("other/copy-1.lock")).unwrap();
    lock.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3000)).unwrap();
    set_budget(&pool, 2.5);
    let w = take_warm(&pool.join("role"), 1).unwrap().expect("role copy 2 is free");
    let evicted = |f: &Fitted| f.evicted.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>();
    // The run's 2 MiB copy cannot fit beside the held one even with the free one gone, so it goes; the free one
    // stays, as the pool without the run's copy fits.
    let f = fit_budget(&pool.join("role"), &w).unwrap();
    assert!(!f.fits && free_copy.join("data").is_file() && held_copy.join("data").is_file(), "a free copy that cannot make room stays: {}", f.summary);
    assert_eq!(evicted(&f), vec![own.clone()], "{}", f.summary);
    // A 1 MiB copy: two of the three copies fit. The held one is the least recently used (its lock file's mtime set
    // back again), yet the free one goes.
    pool_copy(&pool, "role/copy-2", 1000);
    let f = fit_budget(&pool.join("role"), &w).unwrap();
    assert!(f.fits && held_copy.join("data").is_file(), "the held copy stays: {}", f.summary);
    assert_eq!(evicted(&f), vec![free_copy.clone()], "{}", f.summary);
    // One copy's room: the run's copy does not fit, and the pool without it is over the budget too, so a free copy
    // goes as well; the held one stays.
    pool_copy(&pool, "other/copy-2", 2000);
    set_budget(&pool, 1.5);
    let f = fit_budget(&pool.join("role"), &w).unwrap();
    assert!(!f.fits && held_copy.join("data").is_file(), "{}", f.summary);
    assert!(!own.exists() && evicted(&f) == vec![free_copy.clone(), own.clone()], "{}", f.summary);
    drop(w);
    // A run over the budget with every other copy held: cold, and the verdicts are the cold run's.
    set_budget(&pool, 0.5);
    let plants = format!("p1 | src/value.txt | lit:answer=42 ==> answer=43 | {CHECK} | msg:WRONG-ANSWER\n");
    let out = run(&Config { warm: Some(pool.join("role")), ..config(&src, &dir, &plants) });
    assert_eq!((out.verdicts, out.code), (vec![("p1".to_string(), Verdict::Caught)], EXIT_OK));
    assert!(dir.join("src/src/value.txt").is_file() && !pool.join("role/copy-1").exists(), "a cold copy; no warm copy over the budget");
    assert!(held_copy.join("data").is_file(), "the held copy stays");
    drop(held);
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause (PLANTS-WARM-BUDGET): the budget is the operator's number of GiB in the pool, else a share of the file
// system; a budget file that is not a number is ignored and named
#[test]
fn the_warm_budget_is_the_operators_or_a_share_of_the_file_system() {
    let pool = std::env::temp_dir().join(format!("xtask-plants-budget-set-{}", std::process::id()));
    let _ = fs::remove_dir_all(&pool);
    fs::create_dir_all(&pool).unwrap();
    let (share, how) = warm_budget(&pool).unwrap();
    assert!(share > 0 && how.contains("of the"), "{how}");
    fs::write(pool.join(BUDGET_FILE), "2.5\n").unwrap();
    assert_eq!(warm_budget(&pool).unwrap().0, 5 << 29);
    for bad in ["lots", "-1", "inf", ""] {
        fs::write(pool.join(BUDGET_FILE), bad).unwrap();
        let (b, how) = warm_budget(&pool).unwrap();
        assert!(b == share && how.contains("ignored: not a number of GiB"), "{bad:?}: {how}");
    }
    let _ = fs::remove_dir_all(&pool);
}

// no spec clause (XTASK-PLANTS-CATCHER): one failing test in a recorded `cargo test` log names its binary and test
#[test]
fn catcher_names_the_failing_test_of_a_cargo_test_log() {
    let log = "   Compiling niji-ld v0.1.0\n     Running `target/debug/xtask affected --run`\n     Running unittests src/lib.rs (target/debug/deps/niji_ld-0f3a9c2b1d4e5f60)\n\nrunning 3 tests\ntest elf::ok ... ok\n\n     Running tests/elf_tables.rs (target/debug/deps/elf_tables-a1b2c3d4e5f60718)\n\nrunning 2 tests\ntest tables_read_back ... ok\ntest sysv_chain_loop ... FAILED\n\nfailures:\n\n---- sysv_chain_loop stdout ----\nthread 'sysv_chain_loop' panicked at crates/ld/tests/elf_tables.rs:9:5:\nloop not found\n\nerror: test failed, to rerun pass `-p niji-ld --test elf_tables`\n";
    assert_eq!(catcher(log), "elf_tables sysv_chain_loop");
    assert_eq!(catcher("     Running unittests src/lib.rs (target/debug/deps/niji_ld-0f3a9c2b1d4e5f60)\ntest elf::tests::bad ... FAILED\n"), "niji_ld elf::tests::bad");
    assert_eq!(catcher("   Doc-tests niji_ld\ntest crates/ld/src/elf.rs - Elf (line 3) ... FAILED\n"), "doctests::niji_ld crates/ld/src/elf.rs - Elf (line 3)");
}

// no spec clause (XTASK-PLANTS-CATCHER): with several failing tests the first one in the log is the catcher
#[test]
fn catcher_names_the_first_of_several_failing_tests() {
    let cargo = "     Running tests/stdio.rs (target/debug/deps/stdio-00112233aabbccdd)\ntest b_second ... ok\ntest c_third ... FAILED\ntest a_first ... FAILED\n";
    assert_eq!(catcher(cargo), "stdio c_third");
    let nextest = "    Starting 9 tests across 2 binaries\n        PASS [   0.010s] (1/9) niji-core::stdio ok_one\n        FAIL [   0.004s] (2/9) niji-core::stdio short_write\n     SIGSEGV [   0.020s] (3/9) niji-core::stdio crash\n------------\n     Summary [   0.100s] 9 tests run: 7 passed, 2 failed\n        FAIL [   0.004s] (2/9) niji-core::stdio short_write\n";
    assert_eq!(catcher(nextest), "niji-core::stdio short_write");
    assert_eq!(catcher("     SIGABRT [   0.020s] niji-core crash_test\n        FAIL [   0.004s] niji-core other\n"), "niji-core crash_test");
}

// no spec clause (XTASK-PLANTS-CATCHER): a panic with no test name, a binary that aborted, a build that fails, nothing
#[test]
fn catcher_without_a_failing_test_line() {
    let main = "     Running tests/posixipc_run.rs (target/debug/deps/posixipc_run-0123456789abcdef)\nthread 'main' panicked at crates/core/tests/posixipc_run.rs:40:9:\nphase nodev failed\nerror: test failed, to rerun pass `-p niji-core --test posixipc_run`\n";
    assert_eq!(catcher(main), "posixipc_run (a panic outside a named test, thread 'main')");
    assert_eq!(catcher("thread '<unnamed>' panicked at src/x.rs:1:1:\nboom\n"), "a binary the log does not name (a panic outside a named test, thread '<unnamed>')");
    let named = "     Running tests/t.rs (target/debug/deps/t-0123456789abcdef)\nthread 'mmap_guard' panicked at tests/t.rs:3:3:\nbad\n";
    assert_eq!(catcher(named), "t mmap_guard");
    let aborted = "     Running tests/t.rs (target/debug/deps/t-0123456789abcdef)\nrunning 1 test\nerror: test failed, to rerun pass `--test t`\n\nCaused by:\n  process didn't exit successfully (signal: 6, SIGABRT)\n";
    assert_eq!(catcher(aborted), "t (the log names no failing test)");
    assert_eq!(catcher("error: test failed, to rerun pass `--test t`\n"), "`--test t` (the log names no failing test)");
    assert_eq!(catcher("error[E0308]: mismatched types\nerror: could not compile `niji-ld` (lib) due to 1 previous error\n"), "the build (the mutant does not compile)");
    assert_eq!(catcher("WRONG-ANSWER\n"), "no test the log names");
}

// no spec clause (XTASK-PLANTS-CATCHER): results.txt replaces the block an earlier run appended
#[test]
fn results_replace_an_earlier_block() {
    let first = with_results("# story\np | a | lit:x ==> y | true\n", "1 plants: 1 CAUGHT", &["# p: CAUGHT, caught by t x".into()]);
    assert_eq!(first, "# story\np | a | lit:x ==> y | true\n# cargo xtask plants results (1 plants: 1 CAUGHT):\n# p: CAUGHT, caught by t x\n");
    assert_eq!(with_results(&first, "1 plants: 1 SURVIVED", &["# p: SURVIVED".into()]), "# story\np | a | lit:x ==> y | true\n# cargo xtask plants results (1 plants: 1 SURVIVED):\n# p: SURVIVED\n");
    assert_eq!(parse_plants(&first).unwrap().len(), 1);
    assert_eq!(with_results("p | a | lit:x ==> y | true", "s", &[]), "p | a | lit:x ==> y | true\n# cargo xtask plants results (s):\n");
}

// no spec clause: a surviving plant exits non-zero; a wrong msg is WARN-NO-MSG; an equivalent one is EQUIVALENT
#[test]
fn a_surviving_plant_exits_non_zero() {
    let (src, dir) = toy("survived");
    let plants = format!("s1 | src/value.txt | perl:s/(answer=42\\n)other=7/$1other=8/ | {CHECK} | msg:WRONG-ANSWER\ns2 | src/value.txt | lit:answer=42 ==> answer=41 | {CHECK} | msg:NOT-PRINTED\ns3 | src/value.txt | perl:s/(answer=42\\n)other=7/$1other=9/ | {CHECK} | equivalent:other= is not read\n");
    let out = run(&config(&src, &dir, &plants));
    assert_eq!(out.verdicts, vec![("s1".into(), Verdict::Survived), ("s2".into(), Verdict::WarnNoMsg), ("s3".into(), Verdict::Equivalent)]);
    assert_eq!(out.code, EXIT_SURVIVED);
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause: a plant matching two sites is refused before anything is copied
#[test]
fn a_plant_matching_two_sites_is_refused() {
    let (src, dir) = toy("twosites");
    for pattern in ["lit:other=7 ==> other=8", "perl:s/other=7/other=8/"] {
        let out = run(&config(&src, &dir, &format!("t1 | src/value.txt | {pattern} | {CHECK} | msg:X\n")));
        assert_eq!(out.code, EXIT_REFUSED, "{pattern}");
        assert!(!dir.exists(), "a refused run creates nothing");
    }
    assert!(mutate("a\na\n", &Pattern::Perl("s/a/b/".into())).unwrap_err().contains("2 sites"));
    assert!(mutate("a\n", &Pattern::Perl("s/z/b/".into())).unwrap_err().contains("no site"));
    assert!(parse_plants("t | x.txt | perl:s/a/b/g | true | msg:X").unwrap_err().contains("/g"));
    assert!(parse_plants("t | csys/src/machine/x.S | perl:s/ret/nop/ | true | msg:X").unwrap_err().contains("niji_machine_"));
    assert!(parse_plants("t | csys/src/machine/x.S | perl:s/(niji_machine_toyfn:.*?)ret/$1nop/s | true | msg:X").is_ok());
    assert!(parse_plants("t | ../x.txt | lit:a ==> b | true | msg:X").is_err());
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause: an existing --dir is refused and left untouched
#[test]
fn a_reused_dir_is_refused() {
    let (src, dir) = toy("reused");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("keep"), "x").unwrap();
    let out = run(&config(&src, &dir, &format!("r1 | src/value.txt | lit:answer=42 ==> answer=43 | {CHECK} | msg:WRONG-ANSWER\n")));
    assert_eq!(out.code, EXIT_REFUSED);
    assert!(out.verdicts.is_empty());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "nothing written into a reused dir");
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause: a failing baseline (products or command) exits 2 before any plant is applied
#[test]
fn a_failed_baseline_exits_two() {
    let (src, dir) = toy("baseline");
    let plants = "b1 | src/value.txt | lit:answer=42 ==> answer=43 | grep -q answer=99 src/value.txt | msg:X\n";
    let out = run(&config(&src, &dir, plants));
    assert_eq!(out.code, EXIT_BASELINE);
    assert!(out.verdicts.is_empty());
    assert_eq!(fs::read_to_string(dir.join("src/src/value.txt")).unwrap(), "answer=42\nother=7\nother=7\n");
    let dir2 = dir.with_file_name("run2");
    let mut cfg = config(&src, &dir2, &format!("b1 | src/value.txt | lit:answer=42 ==> answer=43 | {CHECK} | msg:X\n"));
    cfg.prepare = sh("echo the products are missing; exit 1");
    // A plant whose command reads the products: the copy builds them first.
    cfg.reads_products = |_, ps| vec![true; ps.len()];
    assert_eq!(run(&cfg).code, EXIT_BASELINE);
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause: the plants file format. The labels here are made up: naming a real machine export in xtask makes
// `affected` count this file as a user of that `.S` file and escalate its changes to FULL.
#[test]
fn plants_lines_parse() {
    let p = parse_plants("# comment\n\nx-1 | a/b.rs | lit:a || b ==> a && b | cargo test -p q --test t | msg:t1.*FAILED\ny | a/b.rs | perl:s{a}{b} | true | equivalent: same result\n").unwrap();
    assert_eq!(p[0].pattern, Pattern::Literal { old: "a || b".into(), new: "a && b".into() });
    assert_eq!(p[0].expect, Expect::Msg("t1.*FAILED".into()));
    assert_eq!(p[1].expect, Expect::Equivalent("same result".into()));
    assert!(parse_plants("x | a | lit:a ==> b | true | msg:X\nx | a | lit:a ==> c | true | msg:X").unwrap_err().contains("duplicate"));
    assert!(parse_plants("x | a | a ==> b | true | msg:X").is_err());
    assert_eq!(parse_plants("d | a | lit:drop me ==> | true").unwrap()[0].pattern, Pattern::Literal { old: "drop me".into(), new: String::new() });
    assert!(names_machine_anchor("(niji_machine_toyfn:.*?)x") && !names_machine_anchor("niji_machine_:") && !names_machine_anchor("niji_machine_x"));
    // PLANTS-UNGROUPED-MUTANTS: `layout:traced` after the expectation (or alone after the command).
    let l = parse_plants("a | f | lit:x ==> y | c1 | c2 | msg:BAD | layout:traced\nb | f | lit:x ==> y | c3 | layout:traced\nc | f | lit:x ==> y | c4 | msg:Z\n").unwrap();
    assert_eq!((l[0].cmd.as_str(), &l[0].expect, l[0].layout), ("c1 | c2", &Expect::Msg("BAD".into()), true));
    assert_eq!((l[1].cmd.as_str(), &l[1].expect, l[1].layout), ("c3", &Expect::RcOnly, true));
    assert!(!l[2].layout);
    assert!(parse_plants("a | f | lit:x ==> y | c | msg:X | layout:yes").unwrap_err().contains("layout:traced"));
    // XTASK-GATE-HONEST: a malformed row is refused when the file is read, naming the line and the field: a
    // misspelt expectation (else a pipe stage of the command, the expectation lost) and a regex grep -E refuses
    // (else it never matches: WARN-NO-MSG after the whole run).
    for (row, field) in [("q | f | lit:x ==> y | c | msq:FAILED", "field 5 (expectation) `msq:FAILED`"), ("q | f | lit:x ==> y | c | msg FAILED", "field 5 (expectation)"), ("q | f | lit:x ==> y | c1 | c2 | Equivalent: same", "field 6 (expectation)"), ("q | f | lit:x ==> y | c | msg:a(b", "field 5 (msg): `a(b`")] {
        let e = parse_plants(&format!("# head
{row}
")).unwrap_err();
        assert!(e.starts_with("line 2: ") && e.contains(field), "{row}: {e}");
    }
    // A command that pipes keeps parsing, and an ERE with alternation and classes is accepted.
    assert_eq!(parse_line("q | f | lit:x ==> y | c | grep -q x").unwrap().cmd, "c | grep -q x");
    assert!(parse_line("q | f | lit:x ==> y | c | msg:(FAILED|panicked)[[:space:]]+at").is_ok());
}

// no spec clause: the default per-plant limit is 600 s (the project rule), and --timeout overrides it
#[test]
fn default_timeout_is_600_seconds() {
    assert_eq!(DEFAULT_PREPARE_TIMEOUT, 3600);
    let (src, dir) = toy("defaulttimeout");
    let file = src.join("plants.txt");
    fs::write(&file, format!("d1 | src/value.txt | lit:answer=42 ==> answer=43 | {CHECK} | msg:WRONG-ANSWER\n")).unwrap();
    let (f, d) = (file.display().to_string(), dir.display().to_string());
    let cfg = parse_args(&src, &[f.clone(), "--dir".into(), d.clone()]).unwrap();
    assert_eq!(cfg.timeout, 600);
    assert_eq!(DEFAULT_TIMEOUT, 600);
    let cfg = parse_args(&src, &[f, "--dir".into(), d, "--timeout".into(), "7".into()]).unwrap();
    assert_eq!(cfg.timeout, 7);
    assert_eq!(cfg.prepare_timeout, 3600);
    let cfg = parse_args(&src, &[file.display().to_string(), "--dir".into(), dir.display().to_string(), "--prepare-timeout".into(), "9".into()]).unwrap();
    assert_eq!((cfg.timeout, cfg.prepare_timeout), (600, 9));
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

fn git(dir: &Path, args: &[&str]) -> bool {
    Command::new("git").arg("-C").arg(dir).args(args).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

// XTASK-PLANTS-TRACKED-COPY, no spec clause: every source path of a git work tree reaches the copy, including
// unusual kinds (a symlink, a dangling symlink, an executable script, a dot directory, a name with a space and a
// newline, a `target` directory below the top), and the copy check lists them all; without git, every file but /target.
#[test]
fn every_tracked_path_of_an_unusual_kind_is_copied() {
    let (src, dir) = toy("tracked");
    if !git(&src, &["init", "-q"]) {
        println!("skipped: no git (the tracked-path case needs `git init`)");
        return;
    }
    fs::create_dir_all(src.join(".config")).unwrap();
    fs::write(src.join(".config/x.toml"), "x = 1\n").unwrap();
    fs::create_dir_all(src.join("crates/x/target")).unwrap();
    fs::write(src.join("crates/x/target/keep.txt"), "source, not a build\n").unwrap();
    fs::write(src.join("src/a b\nc.txt"), "odd name\n").unwrap();
    fs::write(src.join("src/run.sh"), "#!/bin/sh\nexit 0\n").unwrap();
    let mut mode = fs::metadata(src.join("src/run.sh")).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut mode, 0o755);
    fs::set_permissions(src.join("src/run.sh"), mode).unwrap();
    std::os::unix::fs::symlink("value.txt", src.join("src/link")).unwrap();
    std::os::unix::fs::symlink("nowhere", src.join("src/dangling")).unwrap();
    fs::write(src.join(".gitignore"), "/target\n").unwrap();
    assert!(git(&src, &["add", "-A"]), "git add");
    fs::write(src.join("src/untracked.txt"), "new, not added yet\n").unwrap();
    let (paths, how) = source_paths(&src).unwrap();
    assert_eq!(how, "git ls-files");
    for p in [".config/x.toml", "crates/x/target/keep.txt", "src/a b\nc.txt", "src/run.sh", "src/link", "src/dangling", "src/untracked.txt"] {
        assert!(paths.iter().any(|x| x == p), "{p} listed: {paths:?}");
    }
    assert!(!paths.iter().any(|x| x.starts_with("target/")), "ignored target/ is not a source path");
    let out = run(&config(&src, &dir, &format!("c1 | src/value.txt | lit:answer=42 ==> answer=43 | {CHECK} && test -x src/run.sh && test -L src/dangling | msg:WRONG-ANSWER\n")));
    assert_eq!(out.code, EXIT_OK, "{:?}", out.verdicts);
    assert!(missing_in(&dir.join("src"), &paths).is_empty());
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// XTASK-PLANTS-TRACKED-COPY, no spec clause: a tracked file the copy lacks (here one force-added under the excluded
// /target) refuses the run before the build or any plant, naming the path
#[test]
fn a_tracked_path_missing_from_the_copy_refuses_the_run() {
    let (src, dir) = toy("missing");
    if !git(&src, &["init", "-q"]) {
        println!("skipped: no git (the tracked-path case needs `git init`)");
        return;
    }
    fs::write(src.join("target/needed.sh"), "echo a test needs me\n").unwrap();
    fs::write(src.join(".gitignore"), "/target\n").unwrap();
    assert!(git(&src, &["add", "src/value.txt", ".gitignore"]) && git(&src, &["add", "-f", "target/needed.sh"]), "git add");
    let mut cfg = config(&src, &dir, &format!("m1 | src/value.txt | lit:answer=42 ==> answer=43 | {CHECK} | msg:WRONG-ANSWER\n"));
    cfg.prepare = sh("echo BUILT > built.txt");
    let out = run(&cfg);
    assert_eq!(out.code, EXIT_REFUSED);
    assert!(out.verdicts.is_empty() && !dir.join("src/built.txt").exists(), "refused before the build");
    assert_eq!(missing_in(&dir.join("src"), &source_paths(&src).unwrap().0), vec!["target/needed.sh".to_string()]);
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause: the build step has its own limit; a slow build is not cut by the test timeout
#[test]
fn slow_prepare_is_not_cut_by_the_test_timeout() {
    let (src, dir) = toy("slowprep");
    let mut cfg = config(&src, &dir, "q1 | src/value.txt | lit:answer=42 ==> answer=43 | grep -q answer=42 src/value.txt || { echo WRONG-ANSWER; exit 1; } | msg:WRONG-ANSWER\n");
    cfg.prepare = sh("sleep 2");
    cfg.timeout = 1;
    cfg.prepare_timeout = 30;
    let out = run(&cfg);
    assert_eq!(out.verdicts, vec![("q1".to_string(), Verdict::Caught)]);
    assert_eq!(out.code, EXIT_OK);
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause (TOOLING-PAPERCUTS): a timeout is reported as one with its limit and flag, an exit status as
// itself, and a failed baseline names the plants whose command it ran (one command shared by two plants, another not)
#[test]
fn a_timeout_names_its_limit_and_the_baseline_names_its_plants() {
    assert_eq!(ended(End::Limit, 600, "--timeout"), "timed out after 600 s (--timeout <secs>)");
    assert_eq!(ended(End::Exited(124), 600, "--timeout"), "rc 124");
    let ps = parse_plants("a | f | lit:x ==> y | sleep 9 | msg:z\nb | f | lit:x ==> w | sleep 9 | msg:z\nc | f | lit:x ==> v | true | msg:z\n").unwrap();
    use crate::hotlists::Layout::{Traced, Ungrouped};
    let ls = [Ungrouped, Ungrouped, Ungrouped];
    assert_eq!(baseline_plants(&ps, &ls, Ungrouped, &sh("sleep 9"), false), vec!["a", "b"]);
    assert_eq!(baseline_plants(&ps, &ls, Ungrouped, &sh("cargo xtask so"), true), vec!["a", "b", "c"]);
    assert!(baseline_plants(&ps, &ls, Traced, &sh("sleep 9"), false).is_empty());
}

// no spec clause: a baseline build that runs into the prepare timeout is named as such
#[test]
fn baseline_prepare_timeout_is_reported() {
    let (src, dir) = toy("prepbase");
    let mut cfg = config(&src, &dir, "q1 | src/value.txt | lit:answer=42 ==> answer=43 | true | msg:x\n");
    cfg.prepare = sh("sleep 30");
    cfg.prepare_timeout = 1;
    cfg.reads_products = |_, ps| vec![true; ps.len()];
    let out = run(&cfg);
    assert_eq!(out.code, EXIT_BASELINE);
    assert!(out.verdicts.is_empty());
    assert!(dir.join("logs/so.log").exists());
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause: a mutant whose build times out is BUILD-TIMEOUT, never CAUGHT, and fails the run
#[test]
fn a_plant_build_that_times_out_is_not_caught() {
    let (src, dir) = toy("prepplant");
    let mut cfg = config(&src, &dir, "q1 | src/value.txt | lit:answer=42 ==> answer=43 | true | msg:x\n");
    cfg.prepare = sh("if grep -q answer=43 src/value.txt; then sleep 30; fi");
    cfg.prepare_timeout = 1;
    cfg.uses_products = |_, ps| vec![true; ps.len()];
    let out = run(&cfg);
    assert_eq!(out.verdicts, vec![("q1".to_string(), Verdict::BuildTimeout)]);
    assert_ne!(out.code, EXIT_OK);
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause: a plant whose command hangs is CAUGHT (timeout), even with a msg: its log cannot match; the
// verdict is counted apart in the summary and the record. A command that exits 124 itself is judged on its log.
#[test]
fn a_plant_that_times_out_is_caught() {
    let (src, dir) = toy("timeout");
    let plants = "h1 | src/value.txt | lit:answer=42 ==> answer=43 | if grep -q answer=43 src/value.txt; then sleep 30; fi | msg:WRONG-ANSWER\n\
                  h2 | src/value.txt | lit:answer=42 ==> answer=44 | if grep -q answer=44 src/value.txt; then echo WRONG-ANSWER; exit 124; fi | msg:WRONG-ANSWER\n";
    let mut cfg = config(&src, &dir, plants);
    cfg.timeout = 1;
    let out = run(&cfg);
    assert_eq!(out.verdicts, vec![("h1".to_string(), Verdict::CaughtTimeout), ("h2".to_string(), Verdict::Caught)]);
    assert_eq!(out.code, EXIT_OK);
    let results = fs::read_to_string(dir.join("results.txt")).unwrap();
    assert!(results.contains("2 plants: 1 CAUGHT, 1 CAUGHT (timeout), 0 SURVIVED"), "{results}");
    assert!(results.contains("\n# h1: CAUGHT (timeout), caught by timeout"), "{results}");
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

/// `n` processes that each loop `turns` times once TERM comes (a count, so that one left behind still ends).
fn step_spinners(n: usize, turns: u32) -> String {
    format!("(trap 'i=0; while [ $i -lt {turns} ]; do i=$((i+1)); done' TERM; sleep 300 & wait) & ").repeat(n)
}

/// A step that writes its process group to `pgidfile`, runs four spinners and a grandchild that ignores TERM.
fn step_script(pgidfile: &Path) -> String {
    let (spin, out) = (step_spinners(4, 1_000_000), pgidfile.display());
    format!("read -r a < /proc/$$/stat; set -- $a; echo $5 > {out}; {spin}(trap '' TERM; exec sleep 300) & wait")
}

/// KILLs the group named in its file when dropped in a panic, so that a failing step test leaves nothing running; not
/// when the group is seen empty (its number is then free for another group).
struct KillGroupOnPanic<'a>(&'a Path);

impl Drop for KillGroupOnPanic<'_> {
    fn drop(&mut self) {
        let Some(pgid) = fs::read_to_string(self.0).ok().and_then(|s| s.trim().parse::<u32>().ok()) else { return };
        let seen_empty = || spectest::elapsed::group_members(Path::new("/proc"), pgid).is_ok_and(|m| m.is_empty());
        if std::thread::panicking() && !seen_empty() {
            clock::signal_group(pgid, "-KILL");
        }
    }
}

/// Assert that the step ended at its limit and its group has no live member, each survivor named with its state.
fn check_step_group(end: End, pgidfile: &Path, how: &str) {
    let read = |path: String| fs::read_to_string(path).unwrap_or_default();
    let about = |pid: u32| {
        let keep = ["State:", "PPid:", "Threads:", "SigIgn:", "SigBlk:", "SigPnd:", "ShdPnd:"];
        let status = read(format!("/proc/{pid}/status"));
        let status: Vec<&str> = status.lines().filter(|l| keep.iter().any(|k| l.starts_with(k))).collect();
        let (stat, cgroup) = (read(format!("/proc/{pid}/stat")), read(format!("/proc/{pid}/cgroup")));
        format!("{pid}: {status:?}; stat {stat}; cgroup {cgroup}")
    };
    assert_eq!(end, End::Limit, "{how}");
    let pgid: u32 = fs::read_to_string(pgidfile).unwrap().trim().parse().unwrap();
    let members = spectest::elapsed::group_members(Path::new("/proc"), pgid).unwrap();
    let left: Vec<String> = members.iter().filter(|m| m.live).map(|m| about(m.pid)).collect();
    assert!(left.is_empty(), "{how}: processes of group {pgid} survived the step's timeout: {left:?}");
}

/// Poll until group `pgid` satisfies `done`; false after a minute (a hang guard).
fn wait_for_group(pgid: u32, done: impl Fn(&[spectest::elapsed::Member]) -> bool) -> bool {
    (0..6000).any(|_| {
        let ok = spectest::elapsed::group_members(Path::new("/proc"), pgid).is_ok_and(|m| done(&m));
        if !ok {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        ok
    })
}

// no spec clause: a step that ends at its limit leaves no process of its group alive when it returns (D-X.261), with
// a cgroup and with the process group alone; checked at once and by group, so a pid used again is no survivor
#[test]
fn a_timed_out_step_leaves_no_process_of_its_group() {
    let (src, dir) = toy("killtree");
    fs::create_dir_all(&dir).unwrap();
    // A step as plants runs it: in a cgroup of its own where the host allows one (cgroup.kill ends it too).
    let pgidfile = dir.join("step.pgid");
    let _kill = KillGroupOnPanic(&pgidfile);
    let step = sh(&step_script(&pgidfile));
    let (log, layout) = (dir.join("step.log"), crate::hotlists::Layout::Ungrouped);
    let end = run_logged(&dir, &step, &log, 1, layout, &run_build_tag(), None).unwrap();
    check_step_group(end, &pgidfile, "run_logged");
    // The process group alone, as where no cgroup can be made (an isolated gate's scope is not delegated).
    let pgidfile = dir.join("step-pgrp.pgid");
    let _kill = KillGroupOnPanic(&pgidfile);
    let step = clock::command(&sh(&step_script(&pgidfile)));
    let run = clock::run(step, std::time::Duration::from_secs(1), clock::Source::ProcessGroup).unwrap();
    assert_eq!(run.source, clock::Source::ProcessGroup);
    check_step_group(run.judged().unwrap(), &pgidfile, "process group");
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause: a failing run of the step test leaves no process of its step's group alive: its check, failing on
// a group never ended, KILLs the group as it unwinds; a spinner that TERM leaves behind ends after its turns
#[test]
fn a_failing_step_test_leaves_no_process_of_its_group() {
    let (src, dir) = toy("killtree-fail");
    fs::create_dir_all(&dir).unwrap();
    use std::os::unix::process::CommandExt as _;
    let group = |script: &str| Command::new("sh").args(["-c", script]).process_group(0).spawn().unwrap();
    // One spinner, TERMed once its `sleep` runs (its trap is set by then), ends by itself.
    let mut spin = group(&format!("{}wait", step_spinners(1, 1000)));
    let (pgid, spinfile) = (spin.id(), dir.join("spin.pgid"));
    fs::write(&spinfile, pgid.to_string()).unwrap();
    let _kill = KillGroupOnPanic(&spinfile);
    assert!(wait_for_group(pgid, |m| m.len() >= 3), "the spinner's group {pgid} did not start");
    assert!(clock::signal_group(pgid, "-TERM"));
    spin.wait().unwrap();
    let none_live = |m: &[spectest::elapsed::Member]| !m.iter().any(|m| m.live);
    assert!(wait_for_group(pgid, none_live), "a TERMed spinner of group {pgid} did not end by itself");
    // The step, never ended: the check fails while its whole group runs, and the guard ends the group.
    let pgidfile = dir.join("step.pgid");
    let mut step = group(&step_script(&pgidfile));
    let pgid = step.id();
    assert!(wait_for_group(pgid, |m| m.len() >= 10), "the step's group {pgid} did not start");
    let failed = std::panic::catch_unwind(|| {
        let _kill = KillGroupOnPanic(&pgidfile);
        check_step_group(End::Limit, &pgidfile, "a check made to fail (expected)");
    });
    assert!(failed.is_err(), "the check passed on group {pgid}, which was never ended");
    assert!(wait_for_group(pgid, none_live), "processes of group {pgid} outlived the failing check");
    step.wait().unwrap();
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

const MUT: Need = Need { reads: true, mutant: true };
const READ: Need = Need { reads: true, mutant: false };
const NONE: Need = Need { reads: false, mutant: false };

// no spec clause (PLANTS-COPIES, PLANTS-PRODUCTS-ONCE): plants that rebuild the products are dealt to the copies in
// turn, every plant once, no copy without a plant
#[test]
fn plants_are_dealt_to_the_copies_in_turn() {
    assert_eq!(assign(&[MUT; 5], 2), vec![vec![0, 2, 4], vec![1, 3]]);
    assert_eq!(assign(&[MUT; 3], 1), vec![vec![0, 1, 2]]);
    assert_eq!(assign(&[MUT; 2], 4), vec![vec![0], vec![1]]);
    assert_eq!(assign(&[NONE; 5], 2), vec![vec![0, 2, 4], vec![1, 3]]);
    assert_eq!(assign(&[], 2), vec![Vec::<usize>::new()]);
}

// no spec clause (PLANTS-PRODUCTS-ONCE): the products are built in as few copies as the plants allow: one per plant
// that rebuilds them (up to the copies), one for plants that only read them, none for plants that read none; a
// plant that only reads joins a building copy, one that reads none fills a copy that builds nothing
#[test]
fn the_products_are_built_in_as_few_copies_as_possible() {
    let building = |needs: &[Need], shares: &[Vec<usize>]| shares.iter().filter(|s| s.iter().any(|&i| needs[i].reads)).count();
    let cases: &[(&[Need], usize, usize)] = &[
        (&[NONE, NONE, NONE, NONE], 2, 0),
        (&[READ, NONE, READ, NONE], 2, 1),
        (&[NONE, MUT, NONE, READ, NONE], 2, 1),
        (&[MUT, READ, MUT, NONE], 2, 2),
        (&[MUT, MUT, MUT, READ, NONE], 2, 2),
        (&[READ, READ, READ], 3, 1),
        (&[MUT, READ, READ, READ], 1, 1),
    ];
    for &(needs, copies, builders) in cases {
        let shares = assign(needs, copies);
        let mut all: Vec<usize> = shares.iter().flatten().copied().collect();
        all.sort_unstable();
        assert_eq!(all, (0..needs.len()).collect::<Vec<_>>(), "every plant once: {needs:?} {shares:?}");
        assert!(shares.len() <= copies && shares.iter().all(|s| !s.is_empty() && s.windows(2).all(|w| w[0] < w[1])), "{needs:?} {shares:?}");
        assert_eq!(building(needs, &shares), builders, "copies that build: {needs:?} {shares:?}");
    }
    // Plants that read none go to the copy that builds nothing; with every copy building, they are spread.
    assert_eq!(assign(&[NONE, MUT, NONE, READ, NONE], 2), vec![vec![1, 3], vec![0, 2, 4]]);
    assert_eq!(assign(&[MUT, NONE, MUT, NONE], 2), vec![vec![0, 1], vec![2, 3]]);
}

// no spec clause (PLANTS-PRODUCTS-ONCE): any plant whose file may change the products and whose command uses,
// reads (including product-reading unit tests), or traces them gets them rebuilt with its mutant
#[test]
fn what_each_plant_needs_from_the_products() {
    let plant = |path: &str| parse_plants(&format!("x | {path} | lit:a ==> b | true | msg:X\n")).unwrap().remove(0);
    let ps = [
        plant("crates/a/src/lib.rs"),
        plant("crates/a/tests/t.rs"),
        plant("crates/a/src/lib.rs"),
        plant("crates/a/tests/t.rs"),
        plant("crates/a/src/lib.rs"),
        plant("crates/a/tests/t.rs"),
        plant("crates/a/src/lib.rs"),
    ];
    let uses = [true, true, false, false, false, false, false];
    let reads = [false, false, true, true, false, false, false];
    let traced = [false, false, false, false, false, true, true];
    assert_eq!(needs(&ps, &uses, &reads, &traced), vec![MUT, READ, MUT, READ, NONE, READ, MUT]);
}

// no spec clause (PLANTS-PRODUCTS-ONCE): a file under a crate's tests/, benches/ or examples/ or under xtask/tests/
// cannot change the products; anything else (a source, a header, xtask's own source, an odd path) may
#[test]
fn which_files_may_change_the_products() {
    for p in ["crates/niji/src/lib.rs", "crates/x/src/tests/a.rs", "csys/src/machine/x.S", "headers/stdio.h.in", "xtask/src/so.rs", "crates/x/build.rs", "crates/tests/src/a.rs", "crates/x/tests", "/crates/x/tests/a.rs", "crates/x/tests/../src/a.rs", "crates//x/tests/a.rs", "tests/oracle/a.c", ""] {
        assert!(may_change_products(p), "{p}");
    }
    for p in ["crates/niji/tests/stdio.rs", "crates/x/tests/support/mod.rs", "crates/x/benches/b.rs", "crates/x/examples/e.rs", "xtask/tests/plain.rs"] {
        assert!(!may_change_products(p), "{p}");
    }
    // PLANTS-NO-PRODUCTS-REBUILD: what `cargo xtask affected`'s map keeps off the product path (records, xtask tool
    // and audit modules); the product build's own modules and `affected.rs` (the layout step calls it) stay in.
    for p in ["records/compat/COMPAT-1.toml", "records/decisions/D-X/D-X.57.toml", "xtask/src/records/mod.rs", "xtask/src/records/check.rs", "xtask/src/compat_ids.rs", "xtask/src/plants.rs", "xtask/src/plants/reach.rs"] {
        assert!(!may_change_products(p), "{p}");
    }
    for p in ["xtask/src/affected.rs", "xtask/src/hottext.rs", "xtask/src/layout.rs", "xtask/src/so.rs", "crates/rt/src/lib.rs"] {
        assert!(may_change_products(p), "{p}");
    }
}

// no spec clause (PLANTS-NO-PRODUCTS-REBUILD): an affected run without `--only` builds traced when the plant's file
// may change the products or the command's own selection measures the layout; a plant on a file that reaches no
// product under a selection that measures none builds ungrouped. A layout mark or a named layout test stays traced.
#[test]
fn an_affected_run_is_traced_only_when_the_mutant_or_its_selection_reaches_the_layout() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap_or(Path::new("."));
    let plant = |path: &str, cmd: &str| parse_plants(&format!("x | {path} | lit:a ==> b | {cmd} | msg:X\n")).unwrap().remove(0);
    let rec = "records/compat/COMPAT-1.toml";
    assert!(!plant_traced(root, &plant(rec, &format!("cargo xtask affected --files {rec} --run"))), "a record under a records-only selection");
    assert!(!plant_traced(root, &plant("xtask/src/records/mod.rs", "cargo xtask affected --files xtask/src/records/mod.rs --run")));
    assert!(plant_traced(root, &plant(rec, &format!("cargo xtask affected --files {rec} crates/libc-so/src/lib.rs --run"))), "the selection reaches libc.a");
    assert!(plant_traced(root, &plant("crates/libc-so/src/lib.rs", "cargo xtask affected --files records/compat/COMPAT-1.toml --run")), "the mutant may move the layout");
    assert!(plant_traced(root, &plant(rec, "cargo xtask affected --run --no-such-flag")), "unsure: traced");
    assert!(plant_traced(root, &plant(rec, "cargo xtask affected --run | tail")), "shell syntax: traced");
    assert!(plant_traced(root, &plant(rec, "cargo test -p niji-products --test image -- hot_text_products::")));
    assert!(!plant_traced(root, &plant(rec, "cargo test -p xtask --bins records::")));
    let mut marked = plant(rec, "true");
    marked.layout = true;
    assert!(plant_traced(root, &marked));
}

// no spec clause (PLANTS-PRODUCTS-ONCE): a list of simple commands is split into words; any other shell syntax is
// not read (None: the caller treats it as using the products)
#[test]
fn simple_commands_split_a_list_and_refuse_other_syntax() {
    let w = |v: &[&[&str]]| Some(v.iter().map(|c| c.iter().map(|s| s.to_string()).collect()).collect::<Vec<Vec<String>>>());
    assert_eq!(simple_commands("cargo test -p a"), w(&[&["cargo", "test", "-p", "a"]]));
    assert_eq!(simple_commands("sh -c 'a b && c \"d e\"; f || g'"), w(&[&["a", "b"], &["c", "d e"], &["f"], &["g"]]));
    assert_eq!(simple_commands("bash -c 'x'"), w(&[&["x"]]));
    assert_eq!(simple_commands("a 'b c'd"), w(&[&["a", "b cd"]]));
    for bad in ["a | b", "a > f", "a < f", "a & b", "a $X", "a \"$X\"", "a `b`", "a \\ b", "(a)", "a *", "a ?", "a [b]", "a {b}", "~/a", "a # c", "a\nb", "X=1 a", "a && sh x", "a; env b", "eval a", "exec a", "a &&", "&& a", "a ;; b", "'a", "sh -c 'a' 'b'", "a 2>&1"] {
        assert_eq!(simple_commands(bad), None, "{bad}");
    }
}

// no spec clause (PLANTS-PRODUCTS-ONCE): a header story's commands (the generator, then the header checks) read no
// products unless an argument names them; anything else in the list still decides
#[test]
fn header_checks_read_no_products() {
    let lookup = |_: Option<&str>, t: &str| (t == "plain").then_some(false);
    let units = |_: Option<&str>, f: &[String], _: bool| f.iter().any(|f| f == "reads_them");
    for (cmd, want) in [
        ("sh -c 'cargo xtask headers-gen && python3 spec/tools/header_check.py --only stdio'", false),
        ("cargo xtask headers-gen", false),
        ("python3 spec/tools/header_checks/slice_12.py", false),
        ("sh -c 'cargo xtask headers-gen && cargo test -p xtask --test plain'", false),
        ("sh -c 'cargo xtask headers-gen && python3 spec/tools/header_check.py --include target/niji/include'", true),
        ("sh -c 'cargo xtask headers-gen && python3 spec/tools/header_checks/../x.py'", true),
        ("python3 spec/tools/header_checks/sub/x.py", true),
        ("python3 spec/tools/other.py", true),
        ("sh -c 'cargo xtask headers-gen && cargo xtask so'", true),
        ("sh -c 'cargo xtask headers-gen | tee x'", true),
        ("sh -c 'cargo xtask headers-gen && make check'", true),
    ] {
        assert_eq!(judged(cmd, lookup, units, &[]), (want, want), "uses, reads: {cmd}");
    }
}

// no spec clause (PLANTS-BUILD-WHAT-IS-READ): an xtask command is judged by affected's rule for its gate step:
// `static`, an audit command and a check of `static` run by name read no products; a products step, a name whose
// dispatch is not its static check, or any argument may
#[test]
fn xtask_gate_steps_read_what_the_gate_builds_for_them() {
    let none = |_: Option<&str>, _: &str| None;
    let units = |_: Option<&str>, _: &[String], _: bool| true;
    let main = "        \"measure-sites\" => waste::static_check(&root),\n        \"long-sweeps\" => longsweeps::run(&root, &args[1..]),\n        \"time-bounds\" => time_bounds::check(&root),\n";
    // Spelt in parts: xtask/build.rs refuses the declaration anywhere but at a line's start in a module.
    let decl = ["pub(crate) const ", "STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &[\n"].concat();
    let waste = format!("{decl}    (\"measure-sites\", static_check),\n];\n");
    let bounds = format!("{decl}    (\"time-bounds\", other),\n];\n");
    let files = [("xtask/src/main.rs", main), ("xtask/src/waste.rs", waste.as_str()), ("xtask/src/time_bounds.rs", bounds.as_str())];
    for (cmd, want) in [
        ("cargo xtask measure-sites", false),
        ("sh -c 'cargo xtask measure-sites && cargo xtask static'", false),
        ("cargo xtask fork-locks", false),
        ("cargo xtask measure-sites --x", true),
        ("cargo xtask symgap", true),
        ("cargo xtask layout-check", true),
        ("cargo xtask native", true),
        ("cargo xtask long-sweeps", true),
        ("cargo xtask time-bounds", true),
        ("cargo xtask bench", true),
        ("cargo xtask no-such-command", true),
    ] {
        assert_eq!(judged(cmd, none, units, &files), (want, want), "uses, reads: {cmd}");
    }
    // The real tree: measure-sites is static's check; long-sweeps and records name a check but dispatch elsewhere.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let disk = |p: &str| fs::read_to_string(root.join(p)).ok();
    for (c, want) in [("measure-sites", true), ("time-bounds", true), ("static", true), ("long-sweeps", false), ("records", false), ("so", false), ("symgap", false)] {
        assert_eq!(crate::affected::xtask_step_reads_none(&[c.to_string()], &disk), want, "cargo xtask {c}");
    }
}

// no spec clause (PLANTS-PRODUCTS-ONCE): unit tests (`--lib`, `--bin`, `--bins`) that may read the products also
// use them so their mutants rebuild the products; pure unit tests still skip product rebuilds
#[test]
fn unit_tests_read_the_products_by_the_unit_rule() {
    let lookup = |_: Option<&str>, _: &str| None;
    let units = |k: Option<&str>, f: &[String], exact: bool| k == Some("xtask") && f.iter().any(|f| f == "reads_them") && !exact;
    for (cmd, reads) in [
        ("cargo test -p xtask --bin xtask reads_them", true),
        ("cargo test -p xtask --bins -- reads_them --test-threads 1", true),
        ("cargo test -p xtask --bin xtask reads_them -- --exact", false),
        ("cargo test -p xtask --bin xtask other", false),
        ("cargo test -p xtask --lib -- --skip reads_them", false),
    ] {
        assert_eq!(judged(cmd, lookup, units, &[]), (reads, reads), "uses, reads: {cmd}");
    }
}

// no spec clause (PLANTS-COPIES): auto runs two copies only when the job's RAM holds two at the measured peak, and
// (PLANTS-WARM-COPY) only when the slot's CPUs or the file's plants make the split pay; (PLANTS-COPIES-WIDE) three when
// each copy gets 4 CPUs and 3 plants and no plant reads the products, never more
#[test]
fn auto_copies_follows_the_ram_limit() {
    let big = SPLIT_CPUS;
    assert_eq!(auto_copies(None, big, 9, || false), 1);
    assert_eq!(auto_copies(Some(2 * COPY_PEAK_BYTES - 1), big, 9, || false), 1);
    assert_eq!(auto_copies(Some(2 * COPY_PEAK_BYTES), big, 9, || false), 2);
    assert_eq!(auto_copies(Some(u64::MAX), big, 9, || false), 2, "8 CPUs give two copies 4 each, not three");
    assert_eq!(auto_copies(Some(u64::MAX), big, 1, || false), 1, "one plant needs one copy");
    // PLANTS-COPIES-WIDE: a third copy needs the RAM for three, 4 CPUs and 3 plants each; never a fourth.
    let wide = 3 * CPUS_PER_COPY;
    assert_eq!(auto_copies(Some(u64::MAX), 12, 9, || false), 3, "a 12-CPU slot with 9 plants runs three");
    assert_eq!(auto_copies(Some(u64::MAX), 11, 50, || false), 2, "an 11-CPU slot keeps two");
    assert_eq!(auto_copies(Some(3 * COPY_PEAK_BYTES), wide, 3 * PLANTS_PER_COPY, || false), 3);
    assert_eq!(auto_copies(Some(3 * COPY_PEAK_BYTES - 1), wide, 3 * PLANTS_PER_COPY, || false), 2, "RAM for two only");
    assert_eq!(auto_copies(Some(u64::MAX), wide - 1, 3 * PLANTS_PER_COPY, || false), 2, "fewer than 4 CPUs a copy");
    assert_eq!(auto_copies(Some(u64::MAX), wide, 3 * PLANTS_PER_COPY - 1, || false), 2, "fewer than 3 plants a copy");
    assert_eq!(auto_copies(Some(u64::MAX), 4 * CPUS_PER_COPY, 4 * PLANTS_PER_COPY, || false), AUTO_MAX_COPIES);
    assert_eq!(auto_copies(Some(u64::MAX), 64, 100, || false), 3, "at most three");
    assert_eq!(auto_copies(Some(u64::MAX), wide, 50, || true), 2, "a copy that builds the products keeps two");
    assert_eq!(auto_copies(Some(u64::MAX), big, 50, || panic!("asked")), 2, "the products are judged only for a third copy");
    assert_eq!(auto_copies(Some(2 * COPY_PEAK_BYTES - 1), wide, 50, || false), 1, "RAM still decides first");
    // A small slot: one copy up to SPLIT_PLANTS plants, two past it.
    assert_eq!(auto_copies(Some(u64::MAX), SPLIT_CPUS - 1, SPLIT_PLANTS, || false), 1);
    assert_eq!(auto_copies(Some(u64::MAX), SPLIT_CPUS - 1, SPLIT_PLANTS + 1, || false), 2);
    assert_eq!(auto_copies(Some(2 * COPY_PEAK_BYTES - 1), SPLIT_CPUS - 1, 50, || false), 1, "RAM still decides first");
}

// no spec clause (PLANTS-COPIES): the RAM a job may use is the smallest of the role budget, every cgroup's
// memory.max (`max` is no limit) and MemAvailable
#[test]
fn the_ram_limit_is_the_smallest_known() {
    const GIB: u64 = 1 << 30;
    let meminfo = "MemTotal:       79691776 kB\nMemAvailable:   62914560 kB\n";
    let maxes = |v: &[&str]| v.iter().map(|s| format!("{s}\n")).collect::<Vec<String>>();
    assert_eq!(smallest_limit(None, &maxes(&["max", "max"]), meminfo), Some(60 * GIB));
    assert_eq!(smallest_limit(None, &maxes(&["max", &(20 * GIB).to_string()]), meminfo), Some(20 * GIB));
    assert_eq!(smallest_limit(Some("8"), &maxes(&[&(20 * GIB).to_string()]), meminfo), Some(8 * GIB));
    assert_eq!(smallest_limit(Some("100"), &[], meminfo), Some(60 * GIB));
    assert_eq!(smallest_limit(Some("lots"), &maxes(&["max"]), ""), None);
}

// no spec clause (PLANTS-COPIES): --copies takes a number from 1 to 8 or auto
#[test]
fn copies_option_is_parsed_and_bounded() {
    let (src, dir) = toy("copiesarg");
    let file = src.join("plants.txt");
    fs::write(&file, format!("d1 | src/value.txt | lit:answer=42 ==> answer=43 | {CHECK} | msg:WRONG-ANSWER\n")).unwrap();
    let args = |c: &str| vec![file.display().to_string(), "--dir".into(), dir.display().to_string(), "--copies".into(), c.to_string()];
    assert_eq!(parse_args(&src, &args("2")).unwrap().copies, 2);
    assert!((1..=AUTO_MAX_COPIES).contains(&parse_args(&src, &args("auto")).unwrap().copies));
    for bad in ["0", "9", "two"] {
        assert!(parse_args(&src, &args(bad)).is_err(), "--copies {bad} accepted");
    }
    // PLANTS-WARM-COPY: warm copies by default beside the story directories, `--warm <dir>` elsewhere, `--cold` none.
    let base = src.parent().unwrap();
    assert_eq!(parse_args(&src, &args("1")).unwrap().warm, Some(base.parent().unwrap().join("plants-warm/tree")));
    assert_eq!(default_warm(Path::new("/dev/shm/claude/S-1/plants-2"), Path::new("/w/sh1")), Some(PathBuf::from("/dev/shm/claude/plants-warm/sh1")));
    assert_eq!(default_warm(Path::new("/s/plants-1"), Path::new("/w/sh1")), None, "no warm copies in /");
    let with = |extra: &[&str]| parse_args(&src, &[args("1"), extra.iter().map(|s| s.to_string()).collect()].concat()).map(|c| c.warm);
    assert_eq!(with(&["--warm", "/r/warm"]).unwrap(), Some(PathBuf::from("/r/warm")));
    assert_eq!(with(&["--cold"]).unwrap(), None);
    assert!(with(&["--warm"]).is_err(), "--warm without a directory accepted");
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause (PLANTS-COPIES): two copies give each plant the verdict, and results.txt the text, of a serial run;
// a plant that survives in the second copy is still SURVIVED and the run exits 1
#[test]
fn two_copies_report_as_a_serial_run() {
    let plants = format!(
        "c1 | src/value.txt | lit:answer=42 ==> answer=43 | {CHECK} | msg:WRONG-ANSWER\n\
             s2 | src/value.txt | perl:s/(answer=42\\n)other=7/$1other=8/ | {CHECK} | msg:WRONG-ANSWER\n\
             e3 | src/value.txt | perl:s/(answer=42\\n)other=7/$1other=9/ | {CHECK} | equivalent:other= is not read\n\
             p4 | src/value.txt | perl:s/answer=42/answer=44/ | {PRODUCT_CHECK} | msg:WRONG-PRODUCT\n\
             c5 | src/value.txt | lit:answer=42 ==> answer=45 | {CHECK} | msg:WRONG-ANSWER\n"
    );
    let mut outs = Vec::new();
    for copies in [1, 2] {
        let (src, dir) = toy(&format!("copies{copies}"));
        let mut cfg = config(&src, &dir, &plants);
        // Each copy records its builds beside it in --dir (what a build writes in the copy is reset after a plant).
        cfg.prepare = sh("cp src/value.txt product.txt && echo built >> ../builds-$(basename \"$PWD\").txt");
        cfg.uses_products = |_, ps| ps.iter().map(|p| p.cmd.contains("product.txt")).collect();
        cfg.copies = copies;
        let out = run(&cfg);
        outs.push((out.code, out.verdicts, fs::read_to_string(dir.join("results.txt")).unwrap()));
        if copies == 2 {
            // PLANTS-PRODUCTS-ONCE: p4, the one plant that reads the products, ran in the first copy, which built
            // them (baseline, mutant); the others ran in the second copy, with its own tree and logs and no build.
            assert!(dir.join("logs/p4.so.log").is_file() && dir.join("logs/so.log").is_file() && dir.join("logs-2/c1.log").is_file() && dir.join("logs-2/s2.log").is_file());
            assert!(!dir.join("logs/c1.log").exists() && !dir.join("logs-2/p4.log").exists());
            assert_eq!(fs::read_to_string(dir.join("builds-src.txt")).unwrap().lines().count(), 2);
            assert!(!dir.join("builds-src-2.txt").exists() && !dir.join("logs-2/so.log").exists(), "a copy whose plants read no products built them");
            assert_eq!(fs::read_to_string(dir.join("src-2/src/value.txt")).unwrap(), "answer=42\nother=7\nother=7\n");
        }
        let _ = fs::remove_dir_all(src.parent().unwrap());
    }
    assert_eq!(outs[0], outs[1]);
    let (code, verdicts, _) = &outs[1];
    assert_eq!(*code, EXIT_SURVIVED);
    let got: Vec<(&str, Verdict)> = verdicts.iter().map(|(id, v)| (id.as_str(), *v)).collect();
    assert_eq!(got, vec![("c1", Verdict::Caught), ("s2", Verdict::Survived), ("e3", Verdict::Equivalent), ("p4", Verdict::Caught), ("c5", Verdict::Caught)]);
}

// no spec clause (PLANTS-COPIES): a baseline that fails in one copy fails the run (exit 2, no results.txt), as in a
// serial run
#[test]
fn a_baseline_failing_in_one_copy_fails_the_run() {
    let (src, dir) = toy("copiesbaseline");
    let plants = format!(
        "c1 | src/value.txt | lit:answer=42 ==> answer=43 | {CHECK} | msg:WRONG-ANSWER\n\
             b2 | src/value.txt | perl:s/answer=42/answer=44/ | false | msg:X\n"
    );
    let mut cfg = config(&src, &dir, &plants);
    cfg.copies = 2;
    let out = run(&cfg);
    assert_eq!(out.code, EXIT_BASELINE);
    assert!(!dir.join("results.txt").exists());
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause (PLANTS-RELEASE-TEST-PROFILE, D-X.211): a plant whose command builds with the release profile
// (`--release`, cargo's `-r`, `--profile release`, also inside `sh -c`) gets one WARN-RELEASE line naming it and
// the cost; a dev-profile command, another profile, another program's `-r` or a word that only contains
// "release" gets none
#[test]
fn a_release_plant_command_is_warned_about() {
    let warned = ["cargo test -p niji-math --release --lib -- wide_core::tests", "cargo test -r -p x", "cargo test --profile release -p x", "cargo test --profile=release -p x", "sh -c 'cargo build && cargo test --release -p x'"];
    let quiet = ["cargo test -p niji-math --lib -- wide_core::tests", "cargo test --profile plants -p x", "rm -r out && cargo test -p x", "cargo test -p x -- release_notes", "cargo test --profile release-lto-off -p x"];
    let line = |n: usize, cmd: &str| format!("p{n} | src/value.txt | lit:answer=42 ==> answer=43 | {cmd} | msg:X\n");
    let text: String = warned.iter().chain(&quiet).enumerate().map(|(n, c)| line(n, c)).collect();
    let warns = release_warnings(&parse_plants(&text).unwrap());
    let want: Vec<String> = (0..warned.len()).map(|n| format!("plants: WARN-RELEASE: p{n}: its command builds with --release: {RELEASE_COST}")).collect();
    assert_eq!(warns, want);
}

#[test]
fn a_plant_command_names_a_dispatched_xtask_command() {
    // no spec clause: XTASK-UNKNOWN-CMD-FAILS. An unknown `cargo xtask <c>` exits non-zero, which would read as the
    // plant caught: a plants line naming one is rejected when the file is read.
    let line = |cmd: &str| parse_line(&format!("p | crates/k/src/lib.rs | lit:a ==> b | {cmd} | msg:x"));
    for ok in ["cargo xtask so && cargo test -p niji-k", "cargo xtask affected --run --only t", "cargo test -p niji-k"] {
        assert!(line(ok).is_ok(), "{ok}: {:?}", line(ok).err());
    }
    for bad in ["cargo xtask fork-lock", "cargo xtask so && cargo xtask no-such-command --check", "cargo xtask"] {
        assert!(line(bad).is_err_and(|e| e.contains("names no command xtask dispatches")), "{bad}: {:?}", line(bad).map(|_| ()));
    }
}

// no spec clause: the skip lines of a log, distinct, with nextest's fold count dropped; the `SKIPPED lines:` summary
// of `cargo xtask affected` and a set that is not one word are not skip lines (affected counts the same lines)
#[test]
fn skip_lines_are_read_from_a_log() {
    let log = "test a ... ok\nSKIPPED timefmt_products: no localedef\n  SKIPPED zones_products: no localedef (x3)\nSKIPPED timefmt_products: no localedef\nSKIPPED lines: 2 (tests that skipped part of their checks)\nSKIPPED no colon here\nSKIPPED (as wanted): no cc\nSKIPPED transcripts/x.txt: no cc\n";
    let got = skips::skips(log);
    assert_eq!(got, vec![skips::Skip { set: "timefmt_products".into(), reason: "no localedef".into() }, skips::Skip { set: "zones_products".into(), reason: "no localedef".into() }, skips::Skip { set: "transcripts/x.txt".into(), reason: "no cc".into() }]);
    assert!(skips::skips("test a ... ok\n").is_empty());
}

// no spec clause: `skips:<set>[,<set>]` is an optional field after the expectation, beside
// `layout:traced` in either order; a malformed one is refused
#[test]
fn the_expected_skips_field_is_parsed() {
    let p = parse_line("a | src/v.txt | lit:x ==> y | cargo test | msg:FAILED | skips:timefmt_products, zones_products").unwrap();
    assert_eq!(p.skips, vec!["timefmt_products".to_string(), "zones_products".to_string()]);
    assert_eq!(p.expect, Expect::Msg("FAILED".into()));
    let q = parse_line("a | src/v.txt | lit:x ==> y | cargo test | msg:FAILED | skips:t1 | layout:traced").unwrap();
    assert!(q.layout && q.skips == vec!["t1".to_string()] && q.cmd == "cargo test");
    assert!(parse_line("a | src/v.txt | lit:x ==> y | cargo test | msg:FAILED").unwrap().skips.is_empty());
    assert!(parse_line("a | src/v.txt | lit:x ==> y | cargo test | msg:FAILED | skips:").is_err());
    assert!(parse_line("a | src/v.txt | lit:x ==> y | cargo test | msg:FAILED | skips:a b").is_err());
    assert_eq!(parse_line("a | src/v.txt | lit:x ==> y | cargo test | msg:FAILED | skips:transcripts/x.txt").unwrap().skips, vec!["transcripts/x.txt".to_string()]);
}

/// A command that acts as a test whose only check skips under the mutant `answer=4<n>`: it prints the skip line a
/// test prints and passes.
fn skips_under(n: u32) -> String {
    format!("if grep -q answer=4{n} src/value.txt; then echo 'SKIPPED fake_products: no localedef' >&2; exit 0; fi; {CHECK}")
}

// no spec clause: the copy complete: a plant whose only catching test skipped under the
// mutant is SURVIVED with the skip named, or WARN-SKIP when the plants file expects that skip; never CAUGHT. A
// failure of a test that ran stands as a catch, and so does a `msg:` match outside the skip lines; a failure the log
// attributes to nothing does not, nor a `msg:` that matches only the skip line.
#[test]
fn a_plant_whose_catcher_skipped_is_not_caught() {
    let (src, dir) = toy("skipcatch");
    let plants = format!(
        "s1 | src/value.txt | lit:answer=42 ==> answer=43 | {} | msg:WRONG-ANSWER\n\
         s2 | src/value.txt | lit:answer=42 ==> answer=44 | {} | msg:WRONG-ANSWER | skips:fake_products\n\
         s3 | src/value.txt | lit:answer=42 ==> answer=45 | echo 'SKIPPED fake_products: no localedef' >&2; echo 'test other ... FAILED'; {CHECK}\n\
         s4 | src/value.txt | lit:answer=42 ==> answer=46 | echo 'SKIPPED fake_products: no localedef' >&2; grep -q answer=42 src/value.txt\n\
         s5 | src/value.txt | lit:answer=42 ==> answer=47 | echo 'SKIPPED fake_products: no localedef' >&2; grep -q answer=42 src/value.txt || {{ echo 'MISMATCH value'; exit 1; }} | msg:MISMATCH value\n\
         s6 | src/value.txt | lit:answer=42 ==> answer=48 | echo 'SKIPPED fake_products: no localedef' >&2; grep -q answer=42 src/value.txt | msg:localedef\n",
        skips_under(3),
        skips_under(4)
    );
    let cfg = config(&src, &dir, &plants);
    let out = run(&cfg);
    let v = |id: &str| out.verdicts.iter().find(|(i, _)| i == id).map(|(_, v)| *v);
    assert_eq!(v("s1"), Some(Verdict::Survived));
    assert_eq!(v("s2"), Some(Verdict::WarnSkip));
    assert_eq!(v("s3"), Some(Verdict::WarnRcOnly), "a test that ran failed: the skip elsewhere does not undo the catch");
    assert_eq!(v("s4"), Some(Verdict::Survived), "a failure the log names nothing for, with a skip, is not a catch");
    assert_eq!(v("s5"), Some(Verdict::Caught), "the msg: failure is on a line that is not a skip: something that ran failed");
    assert_eq!(v("s6"), Some(Verdict::Survived), "a msg: that matches only the skip line is not a catch");
    assert_eq!(out.code, EXIT_SURVIVED);
    let results = fs::read_to_string(dir.join("results.txt")).unwrap();
    assert!(results.contains("\n# s1: SURVIVED; skipped under the mutant: fake_products (no localedef)"), "{results}");
    assert!(results.contains("\n# s2: WARN-SKIP; skipped under the mutant: fake_products (no localedef)"), "{results}");
    assert!(results.contains("\n# s3: WARN-RC-ONLY, caught by other (the test binary is not named in the log); skipped under the mutant: fake_products (no localedef)"), "{results}");
    assert!(results.contains("1 WARN-SKIP"), "{results}");
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

/// A command that acts as a products test: it skips (passing) without the compiled locale in the copy's
/// `target/test-locales`, and otherwise catches the mutant.
const NEEDS_LOCALE: &str = "if [ ! -f target/test-locales/xx_XX.UTF-8/LC_COLLATE ]; then echo 'SKIPPED fake_products: no localedef' >&2; exit 0; fi; grep -q answer=42 src/value.txt || { echo WRONG-ANSWER; exit 1; }";

// no spec clause: the copy carries the tree's `target/test-locales*` (and not the rest of
// `target/`), so a test that needs them runs and catches the plant; with the tree's locale deliberately missing its
// file the test skips in the copy and the plant is SURVIVED, the skip named, not CAUGHT
#[test]
fn the_copy_carries_the_test_locales_and_a_missing_one_is_not_a_catch() {
    for (name, complete) in [("carried", true), ("carriedmissing", false)] {
        let (src, dir) = toy(name);
        let loc = src.join("target/test-locales/xx_XX.UTF-8");
        fs::create_dir_all(&loc).unwrap();
        fs::write(loc.join("LC_CTYPE"), "ctype").unwrap();
        if complete {
            fs::write(loc.join("LC_COLLATE"), "collate").unwrap();
        }
        fs::write(src.join("target/test-locales/xx_XX.UTF-8.lock"), "").unwrap();
        let cfg = config(&src, &dir, &format!("c1 | src/value.txt | lit:answer=42 ==> answer=43 | {NEEDS_LOCALE} | msg:WRONG-ANSWER\n"));
        let out = run(&cfg);
        let copy = dir.join("src");
        assert!(!copy.join("target/stale").exists(), "only the test caches are carried");
        assert!(!copy.join("target/test-locales/xx_XX.UTF-8.lock").exists(), "a builder's lock is not carried");
        assert_eq!(copy.join("target/test-locales/xx_XX.UTF-8/LC_COLLATE").exists(), complete);
        let results = fs::read_to_string(dir.join("results.txt")).unwrap();
        if complete {
            assert_eq!(out.verdicts, vec![("c1".to_string(), Verdict::Caught)], "{results}");
            assert_eq!(out.code, EXIT_OK);
        } else {
            assert_eq!(out.verdicts, vec![("c1".to_string(), Verdict::Survived)], "{results}");
            assert!(results.contains("\n# c1: SURVIVED; skipped under the mutant: fake_products (no localedef)"), "{results}");
            assert_eq!(out.code, EXIT_SURVIVED);
        }
        let _ = fs::remove_dir_all(src.parent().unwrap());
    }
}

// D-X.279 (no spec clause): a plants copy's incremental switch reaches its dev-profile commands only.
#[test]
fn incremental_set_only_for_dev_profile_cargo_commands() {
    use super::incremental::dev_only;
    for ok in ["cargo test -p xtask --bin xtask plants::", "cargo --config profile.dev.package.xtask.opt-level=0 test -p xtask --bin xtask x", "cargo xtask so && cargo test -p niji --test t", "RUST_BACKTRACE=1 cargo nextest run -p niji-math"] {
        assert_eq!(dev_only(ok), Ok(()), "{ok}");
    }
    for no in ["cargo test -p niji-math --release --lib", "cargo test -r -p x", "cargo nextest run --cargo-profile release", "cargo xtask headers-gen --check", "cd crates && cargo test", "sh tools/x.sh", "cargo test $(echo -p) x", "cargo xtask so-traced", "python3 -I t.py"] {
        assert!(dev_only(no).is_err(), "{no}");
    }
}

// D-X.279 (no spec clause): a product build, or any step that is not `sh -c`, never gets the switch; a dev command gets
// it in RAM; nothing when the caller set it or the copy is not in RAM.
#[test]
fn incremental_env_never_reaches_a_product_build() {
    use super::incremental::{Mode, ENV, MARK_ENV};
    let prepare: Vec<String> = ["cargo", "xtask", "so"].map(String::from).to_vec();
    let on = Incremental::with_mode("t:", Mode::On);
    assert!(on.env_for(&prepare).is_empty());
    assert!(on.env_for(&sh("cargo test -p x --release")).is_empty());
    assert_eq!(on.env_for(&sh("cargo test -p x")), vec![(ENV, "1".to_string()), (MARK_ENV, super::incremental::mark())]);
    let caller = Incremental::start_with("t:", Some("0".into()), true);
    assert!(matches!(caller.mode(), Mode::Untouched(_)), "the caller's CARGO_INCREMENTAL was overridden");
    assert!(caller.env_for(&sh("cargo test -p x")).is_empty());
    let disk = Incremental::start_with("t:", None, false);
    assert!(matches!(disk.mode(), Mode::Untouched(_)));
    assert_eq!(Incremental::start_with("t:", None, true).mode(), Mode::On);
}

// D-X.279 (no spec clause): the product builds a plants command starts drop the switch; others keep the caller's.
#[test]
fn incremental_product_build_removes_the_switch_under_plants() {
    let root = Path::new("/nonexistent");
    let removed = |in_plants: bool| crate::so::LIBC_BUILD.command_in(root, root, crate::so::Profile::Release, None, in_plants).get_envs().any(|(k, v)| k == super::incremental::ENV && v.is_none());
    assert!(removed(true));
    assert!(!removed(false));
}

// D-X.279 (no spec clause): run_logged gives the switch to a dev command only, never to a step that is not one.
#[test]
fn incremental_switch_not_on_every_step() {
    use super::incremental::{Mode, MARK_ENV};
    let dir = std::env::temp_dir().join(format!("xtask-plants-inc-step-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let on = Incremental::with_mode("t:", Mode::On);
    let log = dir.join("env.log");
    let end = run_logged(&dir, &["env".to_string()], &log, 30, crate::hotlists::Layout::Ungrouped, &run_build_tag(), Some(&on)).unwrap();
    assert_eq!(end, End::Exited(0));
    assert!(!fs::read_to_string(&log).unwrap().lines().any(|l| l == format!("{MARK_ENV}={}", super::incremental::mark())), "a step that is not a dev command got the switch");
}

// no spec clause: an uncompilable mutant (rustc compile error or custom build script error, even if its `msg:` regex
// happens to match the error text) is judged BUILD_ERR and exits non-zero, never CAUGHT or exit 0.
#[test]
fn uncompilable_mutant_is_build_err_and_exits_non_zero() {
    for (name, fail_out, expect) in [
        ("rustc", "error[E0308]: mismatched types\\nerror: could not compile `niji` (lib) due to 1 previous error", "msg:E0308"),
        ("build-script", "error: failed to run custom build command for `niji-boundary v0.1.0`", "msg:custom build"),
        ("rc-only-compile", "error: could not compile `niji` (lib) due to 1 previous error", ""),
    ] {
        let (src, dir) = toy(&format!("builderr-{name}"));
        let cmd = format!("if grep -q answer=43 src/value.txt; then printf '%b\\n' '{fail_out}'; exit 101; fi");
        let tail = if expect.is_empty() { String::new() } else { format!(" | {expect}") };
        let plants = format!("c1 | src/value.txt | lit:answer=42 ==> answer=43 | {cmd}{tail}\n");
        let out = run(&config(&src, &dir, &plants));
        assert_eq!(out.verdicts, vec![("c1".into(), Verdict::BuildErr)], "{name}");
        assert_eq!(out.code, EXIT_SURVIVED, "{name}: uncompilable mutant must exit non-zero");
        let results = fs::read_to_string(dir.join("results.txt")).unwrap();
        assert!(results.contains("1 BUILD_ERR"), "{name}: {results}");
        assert!(results.contains("\n# c1: BUILD_ERR\n"), "{name}: {results}");
        let _ = fs::remove_dir_all(src.parent().unwrap());
    }
    // A products build that fails without matching `msg:` is also BUILD_ERR and exits non-zero.
    let (src, dir) = toy("builderr-so");
    let plants = format!("s1 | src/value.txt | lit:answer=42 ==> answer=99 | {PRODUCT_CHECK} | msg:EXPECTED-CHECK\n");
    let mut cfg = config(&src, &dir, &plants);
    cfg.prepare = sh("grep -q answer=99 src/value.txt && { echo UNRELATED-FAILURE; exit 1; }; cp src/value.txt product.txt");
    cfg.uses_products = |_, ps| vec![true; ps.len()];
    let out = run(&cfg);
    assert_eq!(out.verdicts, vec![("s1".into(), Verdict::BuildErr)]);
    assert_eq!(out.code, EXIT_SURVIVED);
    // Compile error after an earlier passing test binary still names the build in `catcher`.
    let mixed = "     Running unittests src/lib.rs (target/debug/deps/niji-0123456789abcdef)\ntest ok_test ... ok\nerror: could not compile `niji` (test \"t\") due to 1 previous error\n";
    assert_eq!(catcher(mixed), BUILD_FAILED_CATCHER);
    assert!(is_compile_error("error: failed to run custom build command for `niji-boundary`"));
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause: a plant whose command fails without matching its `msg:` regex is MISMATCH and exits non-zero.
#[test]
fn msg_mismatch_alone_exits_non_zero() {
    let (src, dir) = toy("mismatch-only");
    let plants = format!("m1 | src/value.txt | lit:answer=42 ==> answer=43 | {CHECK} | msg:NOT-IN-LOG\n");
    let out = run(&config(&src, &dir, &plants));
    assert_eq!(out.verdicts, vec![("m1".into(), Verdict::WarnNoMsg)]);
    assert_eq!(out.code, EXIT_SURVIVED, "MISMATCH must exit non-zero");
    let results = fs::read_to_string(dir.join("results.txt")).unwrap();
    assert!(results.contains("1 MISMATCH"), "{results}");
    assert!(results.contains("\n# m1: MISMATCH,"), "{results}");
    let _ = fs::remove_dir_all(src.parent().unwrap());
}

// no spec clause: a `--lib` or `--bin` unit test that reads built products triggers a mutant product rebuild, while a
// pure unit test skips it.
#[test]
fn product_reading_unit_test_triggers_mutant_product_rebuild() {
    let copy = std::env::temp_dir().join(format!("plants-unit-prod-{}", std::process::id()));
    let _ = fs::remove_dir_all(&copy);
    let w = |rel: &str, text: &str| {
        let p = copy.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    };
    w("Cargo.toml", "[workspace]\nmembers = [\"crates/prod\", \"crates/pure\"]\n");
    w("crates/prod/Cargo.toml", "[package]\nname = \"niji-prod\"\n");
    w("crates/prod/src/lib.rs", "pub fn check() -> bool { std::path::Path::new(\"target/niji/libc.so.6\").exists() }\n");
    w("crates/pure/Cargo.toml", "[package]\nname = \"niji-pure\"\n");
    w("crates/pure/src/lib.rs", "pub fn add(a: i32, b: i32) -> i32 { a + b }\n");
    let plant = |id: &str, path: &str, pat: &str, cmd: &str| parse_line(&format!("{id} | {path} | {pat} | {cmd} | msg:FAILED")).unwrap();
    let plants = [
        plant("prod_lib", "crates/prod/src/lib.rs", "lit:libc.so.6 ==> missing.so", "cargo test -p niji-prod --lib check"),
        plant("pure_lib", "crates/pure/src/lib.rs", "lit:a + b ==> a - b", "cargo test -p niji-pure --lib add"),
    ];
    let uses = plants_use_products(&copy, &plants);
    let reads = plants_read_products(&copy, &plants);
    assert_eq!(uses, [true, false], "product-reading --lib must use products; pure --lib must not");
    assert_eq!(reads, [true, false]);
    let n = needs(&plants, &uses, &reads, &[false, false]);
    assert_eq!(n, [MUT, NONE]);
    let _ = fs::remove_dir_all(&copy);
}
