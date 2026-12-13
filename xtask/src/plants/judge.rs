//! Which plants need the products, and how a plant's command is judged: product reads, narrowing and the tests it selects.

use super::*;

/// PLANTS-ONE-BASELINE: [`Config::snapshot`] of `cargo xtask so`'s set (the profile of the test paths, which the
/// plants' product builds use).
pub(super) fn so_snapshot(dir: &Path, name: &str, root: &Path) -> Result<usize, String> {
    crate::so_cache::snapshot(dir, name, root, crate::so::Profile::for_tests().name())
}

/// PLANTS-ONE-BASELINE: [`Config::restore`] of `cargo xtask so`'s set.
pub(super) fn so_restore(dir: &Path, name: &str, root: &Path) -> Result<usize, String> {
    crate::so_cache::restore_snapshot(dir, name, root)
}

/// XTASK-PLANTS-PRODUCTS-REBUILD: per plant, whether its command may use the products, so that
/// they are rebuilt with the mutant first. The test targets are judged by the rule
/// `cargo xtask affected` uses to build the products (`Repo::test_uses_products`), narrowed to the tests the
/// command selects ([`judge_plants`]).
pub fn plants_use_products(copy: &Path, plants: &[Plant]) -> Vec<bool> {
    judge_plants(copy, plants, true)
}

/// PLANTS-PRODUCTS-ONCE: per plant, whether its command may read the products at all (so a copy that runs it builds
/// them before the baselines): it may use them ([`plants_use_products`]), or it runs unit tests that may read them
/// ([`crate::affected::unit_tests_may_read_products`], the rule the gate orders its steps with).
pub fn plants_read_products(copy: &Path, plants: &[Plant]) -> Vec<bool> {
    judge_plants(copy, plants, false)
}

/// PLANTS-REBUILD-ONLY-NEEDED: each plant's command judged ([`cmd_uses_products`] when `uses`, else
/// [`cmd_reads_products`]) twice, on the tree and on the tree with the plant's mutant, and may use (read) the products
/// when either says so: the mutant may change what its tests reach. A test target the whole-target rule says uses the
/// products is narrowed to the tests the command's filters select ([`reach::selected_tests_read`]); when that walk is
/// unsure the target keeps the whole-target verdict (a full product build), and the `uses` pass says so per plant.
pub(super) fn judge_plants(copy: &Path, plants: &[Plant], uses: bool) -> Vec<bool> {
    let repo = crate::affected::Repo::load(copy);
    let disk = |rel: &str| fs::read_to_string(copy.join(rel)).ok();
    plants
        .iter()
        .map(|p| {
            let notes = std::cell::RefCell::new(std::collections::BTreeSet::new());
            let mutated = disk(&p.path).and_then(|s| mutate(&s, &p.pattern).ok());
            let with_mutant = |rel: &str| if rel == p.path { mutated.clone() } else { disk(rel) };
            let verdict = [&disk as Reader, &with_mutant as Reader].into_iter().fold(false, |acc, file| {
                let target = |krate: Option<&str>, name: &str, filters: &[String], exact: bool| match repo.test_uses_products(krate, name) {
                    Some(true) => {
                        let Some((dir, support)) = repo.test_target_dirs(krate, name) else { return Some(true) };
                        let (reads, note) = match reach::selected_tests_read(copy, file, &dir, name, &support, filters, exact) {
                            Ok(None) => (false, "its selected tests reach no code naming the products".to_string()),
                            Ok(Some(w)) => (true, format!("its selected tests reach {w}, which names the products")),
                            Err(e) => (true, format!("whole-target rule, a full product build (unsure: {e})")),
                        };
                        notes.borrow_mut().insert(format!("--test {name}: {note}"));
                        Some(reads)
                    }
                    other => other.or_else(|| xtask_test_uses_products(copy, krate, name)),
                };
                let units = |krate: Option<&str>, filters: &[String], exact: bool| crate::affected::unit_tests_may_read_products(copy, &repo, krate, filters, exact);
                let judge = Judge { target: &target, units: &units, file };
                // Both passes run, so that the notes cover the mutant's walk too.
                let this = if uses { cmd_uses_products(&p.cmd, &judge) } else { cmd_reads_products(&p.cmd, &judge) };
                acc | this
            });
            if uses {
                for n in notes.into_inner() {
                    println!("plants: {}: products: {n}", p.id);
                }
            }
            verdict
        })
        .collect()
}

/// PLANTS-PRODUCTS-ONCE: whether a change to `path` (relative to the tree's root) may change what `cargo xtask so`
/// builds. Not only for a file under a crate's `tests/`, `benches/` or `examples/` directory (cargo compiles those
/// for `cargo test`, `cargo bench` and `cargo run --example` only, and a product build that reads one fails its
/// build-tag check, `so::TAG_SKIPPED_DIRS`) and under `xtask/tests/` (xtask's integration tests, never part of the
/// `xtask` binary that builds the products). Anything else, an odd path included, may: a plant on it whose command
/// reads the products gets them rebuilt with its mutant. PLANTS-NO-PRODUCTS-REBUILD: nor for a path that
/// `cargo xtask affected`'s map says reaches no product ([`crate::affected::reaches_no_product`]: `records/`, an
/// xtask tool, audit or leaf step module).
pub fn may_change_products(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    if path.starts_with('/') || parts.iter().any(|p| p.is_empty() || *p == "." || *p == "..") {
        return true;
    }
    !matches!(parts.as_slice(), ["crates", _, dir, _, ..] if ["tests", "benches", "examples"].contains(dir)) && !matches!(parts.as_slice(), ["xtask", "tests", _, ..]) && crate::affected::reaches_no_product(path).is_none()
}

/// PLANTS-NO-PRODUCTS-REBUILD: whether `p`'s products are built traced, judged on the tree `src`: it is marked
/// `layout:traced` or its command names a layout test or `layout-check` ([`targets_layout`]). A `cargo xtask affected
/// ... --run` without `--only` is traced when the plant's file may change the products ([`may_change_products`]: as
/// before, its mutant may move the layout) or when the selection that command makes (the tree's changes and the
/// plant's file) measures the layout ([`crate::affected::run_selects_layout`]; unsure: traced). So a plant on a file
/// that reaches no product, under a command whose selection measures no layout, builds ungrouped.
pub fn plant_traced(src: &Path, p: &Plant) -> bool {
    if p.layout || names_layout(&p.cmd) {
        return true;
    }
    if !affected_run(&p.cmd) {
        return false;
    }
    if may_change_products(&p.path) {
        return true;
    }
    // Each simple command that is an affected run is judged; shell syntax is unsure.
    let Some(cmds) = simple_commands(&p.cmd) else { return true };
    cmds.iter().any(|w| match w.iter().position(|a| a == "affected") {
        Some(at) if at >= 2 && w[at - 2] == "cargo" && w[at - 1] == "xtask" && w.iter().any(|a| a == "--run") => crate::affected::run_selects_layout(src, &w[at + 1..], &p.path).unwrap_or(true),
        _ => false,
    })
}

/// What one plant needs from the products ([`needs`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Need {
    /// Its command may read the products: the copy that runs it builds them (unmutated) before the baselines.
    pub reads: bool,
    /// They are rebuilt with its mutant before its command: the command may use them and the plant's file may change
    /// them ([`may_change_products`]). Never set without `reads`.
    pub mutant: bool,
}

/// PLANTS-PRODUCTS-ONCE: each plant's [`Need`], from what its command uses (`uses`, [`plants_use_products`]) and
/// reads (`reads`, [`plants_read_products`]) and its layout (a plant that measures the layout reads the products by
/// definition).
pub fn needs(plants: &[Plant], uses: &[bool], reads: &[bool], traced: &[bool]) -> Vec<Need> {
    plants.iter().enumerate().map(|(i, p)| {
        let reads = uses[i] || reads[i] || traced[i];
        Need { reads, mutant: (uses[i] || traced[i]) && may_change_products(&p.path) }
    }).collect()
}

/// PLANTS-PRODUCTS-ONCE: the plants each of `copies` tree copies runs, as indices into the plants file (each share in
/// file order, no share empty), so that the products are built in as few copies as possible: a copy builds them only
/// when one of its plants reads them. Plants that rebuild them with their mutant are dealt in turn over as many copies
/// as there are such plants (each such copy builds anyway); plants that only read the unmutated products join those
/// copies (one copy when no plant rebuilds), so they never make another copy build; the plants that read none fill
/// the copies that build nothing, or, when every copy builds, are dealt over all of them.
pub fn assign(needs: &[Need], copies: usize) -> Vec<Vec<usize>> {
    let copies = copies.clamp(1, needs.len().max(1));
    let class = |f: &dyn Fn(&Need) -> bool| -> Vec<usize> { needs.iter().enumerate().filter(|(_, n)| f(n)).map(|(i, _)| i).collect() };
    let (mutant, reads, none) = (class(&|n| n.mutant), class(&|n| n.reads && !n.mutant), class(&|n| !n.reads));
    let builders = if !mutant.is_empty() { copies.min(mutant.len()) } else { usize::from(!reads.is_empty()) };
    let mut shares = vec![Vec::new(); copies];
    for (k, &i) in mutant.iter().chain(&reads).enumerate() {
        shares[k % builders].push(i);
    }
    let (first, spread) = if builders < copies { (builders, copies - builders) } else { (0, copies) };
    for (k, &i) in none.iter().enumerate() {
        shares[first + k % spread].push(i);
    }
    shares.retain(|s| !s.is_empty());
    for s in &mut shares {
        s.sort_unstable();
    }
    if shares.is_empty() {
        shares.push(Vec::new());
    }
    shares
}

/// SO-MUTANT-PRODUCTS: per plant, the product groups its command reads ([`crate::affected::products_named`] of the
/// text of each test target it runs and of the files those include), so that the rebuild with its mutant makes only
/// those. `None` (every product) unless the command is made of `cargo test`s of named test targets only (unit tests
/// and other commands may read anything) and every file is read. A wrong answer is caught when the command runs: it
/// is watched, and a read of a product the partial build left makes the plant run again on a full rebuild.
pub fn plants_narrow(copy: &Path, plants: &[Plant]) -> Vec<Option<String>> {
    let repo = crate::affected::Repo::load(copy);
    plants.iter().map(|p| narrow_one(copy, &repo, &p.cmd).filter(|s| !s.is_all()).map(|s| s.to_string())).collect()
}

pub(super) fn narrow_one(copy: &Path, repo: &crate::affected::Repo, cmd: &str) -> Option<crate::so::Products> {
    let mut set = std::collections::BTreeSet::new();
    for w in simple_commands(cmd)? {
        let t = cargo_test(&w)?;
        if t.unit || t.tests.is_empty() {
            return None;
        }
        for name in &t.tests {
            let (dir, support) = repo.test_target_dirs(t.package.as_deref(), name)?;
            let tests = copy.join(&dir).join("tests");
            let mut files = vec![tests.join(format!("{name}.rs"))];
            for s in &support {
                for e in fs::read_dir(tests.join(s)).ok()?.flatten() {
                    files.push(e.path());
                }
            }
            let mut seen = std::collections::BTreeSet::new();
            while let Some(f) = files.pop() {
                if !seen.insert(f.clone()) || f.is_dir() {
                    continue;
                }
                let text = fs::read_to_string(&f).ok()?;
                // `#[path = "..."]` modules, relative to the including file.
                for l in text.lines().filter_map(|l| l.trim().strip_prefix("#[path = \"")) {
                    files.push(f.parent()?.join(l.split('"').next()?));
                }
                set.extend(crate::affected::products_named(&text)?.0);
            }
        }
    }
    Some(crate::so::Products(set))
}

/// SO-MUTANT-PRODUCTS: the products a partial build left in `copy` ([`crate::so::BASELINE_LIST`]) that `reads` (the
/// watcher's paths below `target/niji`) holds, and every open the watcher could not place (`?<name>`: it may be one);
/// `Err` when the list cannot be read.
pub(super) fn stale_reads(copy: &Path, reads: &[String]) -> Result<Vec<String>, String> {
    let list = copy.join("target/niji").join(crate::so::BASELINE_LIST);
    let text = fs::read_to_string(&list).map_err(|e| format!("{}: {e}", list.display()))?;
    let left: std::collections::BTreeSet<&str> = text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).collect();
    Ok(reads.iter().filter(|r| r.starts_with('?') || left.contains(r.as_str())).cloned().collect())
}

/// `Repo` leaves xtask's own crate out (it is the tool, not a product crate), so an xtask test target is judged here
/// by the same text rule ([`crate::affected::names_products`]). A plant on a header template or a generator then reuses
/// the baseline build for a test that runs the generator itself, instead of a product build that refuses the mutant's
/// stale `libc-include/` before the test runs (SL-HEADERS-VIS-FIX). Unsure (no package named, no such file, or the
/// file names a directory of `xtask/tests/`, which may be support code) is `None`: rebuild.
pub(super) fn xtask_test_uses_products(copy: &Path, krate: Option<&str>, name: &str) -> Option<bool> {
    if krate != Some("xtask") || name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return None;
    }
    let tests = copy.join("xtask/tests");
    let text = fs::read_to_string(tests.join(format!("{name}.rs"))).ok()?;
    let names_a_dir = fs::read_dir(&tests).ok()?.flatten().any(|e| e.path().is_dir() && text.contains(e.file_name().to_string_lossy().as_ref()));
    if names_a_dir {
        return None;
    }
    Some(crate::affected::names_products(&text))
}

/// [`Judge::target`]: `(package, target, filters, exact)` to whether the selected tests may use the products.
pub type TargetRule<'a> = dyn Fn(Option<&str>, &str, &[String], bool) -> Option<bool> + 'a;
/// [`Judge::units`]: `(package, filters, exact)` to whether the selected unit tests may read the products.
pub type UnitRule<'a> = dyn Fn(Option<&str>, &[String], bool) -> bool + 'a;

/// What [`cmd_uses_products`] and [`cmd_reads_products`] know of the tree a plant's command runs in.
pub struct Judge<'a> {
    /// Whether the tests of test target `(package, name)` that libtest's `(filters, exact)` select may use the
    /// products; `None`: unknown (no such target, or more than one).
    pub target: &'a TargetRule<'a>,
    /// Whether the unit tests of a package (`None`: unnamed) that libtest's `(filters, exact)` select may read them.
    pub units: &'a UnitRule<'a>,
    /// A file of the tree by its path relative to the root (with the plant's mutant when that is judged).
    pub file: Reader<'a>,
}

/// Whether `cmd` may use the products. It is known not to only when it is one plain `cargo test`
/// whose targets are all named (`--lib`, `--bin <name>`, `--test <name>`) and no named test target
/// uses them (`judge.target(package, target, filters, exact) == Some(false)`). Anything else (shell syntax, another
/// program such as `cargo xtask affected`, an unknown option, all targets of a package, an unknown
/// target) may: when unsure, rebuild.
///
/// PLANTS-PRODUCTS-ONCE: a `sh -c '<list>'` (or the bare list) of simple commands joined by `&&`, `||` or `;` is
/// judged command by command ([`simple_commands`]); besides `cargo test`, the commands of [`RUNS_NO_PRODUCTS`] are
/// known not to use them (no argument naming them, [`crate::affected::names_products`]), and so are the transcript
/// checks of [`transcripts_read_none`].
pub fn cmd_uses_products(cmd: &str, judge: &Judge) -> bool {
    let Some(cmds) = simple_commands(cmd) else { return true };
    cmds.iter().any(|w| simple_uses(w, judge))
}

/// PLANTS-PRODUCTS-ONCE: whether `cmd` may read the products at all: it may use them ([`cmd_uses_products`]), or a
/// `cargo test` of it runs unit tests (`--lib`, `--bin`, `--bins`) that may (`judge.units(package, filters, exact)`).
pub fn cmd_reads_products(cmd: &str, judge: &Judge) -> bool {
    let Some(cmds) = simple_commands(cmd) else { return true };
    cmds.iter().any(|w| simple_uses(w, judge) || cargo_test(w).is_some_and(|t| t.unit && (judge.units)(t.package.as_deref(), &t.filters, t.exact)))
}

/// Commands known to read no products (PLANTS-PRODUCTS-ONCE), as word prefixes, with why: a plant whose command is
/// made of these and `cargo test`s of targets that read none needs no product build. `*` matches one plain name.
pub(super) const RUNS_NO_PRODUCTS: &[(&[&str], &str)] = &[
    (&["cargo", "xtask", "headers-gen"], "writes libc-include/ from headers/ and spec/; builds nothing else"),
    (&["python3", "spec/tools/header_check.py"], "compiles units against libc-include/ (-nostdinc, -fsyntax-only); target/niji/include only when an argument names it"),
    (&["python3", "spec/tools/header_checks/*"], "a slice's header checks, run like header_check.py's"),
];

/// PLANTS-REBUILD-ONLY-NEEDED: the transcript commands whose libniji side is the xtask binary itself
/// (`transcript::niji_default`: `ldconfig` is this binary, UTIL-3), which `cargo xtask` builds with the mutant.
pub(super) const TRANSCRIPTS_RUN_XTASK: &[&str] = &["ldconfig"];

/// Whether simple command `words` is one of [`RUNS_NO_PRODUCTS`] with no argument naming the products.
pub(super) fn runs_no_products(words: &[String]) -> bool {
    let plain = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c)) && !w.starts_with('.');
    let prefix_ok = |prefix: &[&str]| {
        words.len() >= prefix.len()
            && prefix.iter().zip(words).all(|(p, w)| match p.strip_suffix('*') {
                Some(dir) => w.strip_prefix(dir).is_some_and(plain),
                None => p == w,
            })
    };
    RUNS_NO_PRODUCTS.iter().any(|(prefix, _)| prefix_ok(prefix)) && !words.iter().any(|w| crate::affected::names_products(w))
}

/// PLANTS-REBUILD-ONLY-NEEDED: whether `words` is `cargo xtask transcript check <file>...` that reads no products:
/// every operand a relative path (no `..`, not an option) of an existing `*.transcript` file whose `command:` is one
/// of [`TRANSCRIPTS_RUN_XTASK`] and whose text names no products ([`crate::affected::names_products`]: no setup or bind
/// of a product). A directory operand, an option (`--niji`, `--reference`), another command or `record` may.
pub(super) fn transcripts_read_none(words: &[String], file: Reader) -> bool {
    const PREFIX: [&str; 4] = ["cargo", "xtask", "transcript", "check"];
    if words.len() <= PREFIX.len() || !words.iter().zip(PREFIX).all(|(w, p)| w == p) {
        return false;
    }
    words[PREFIX.len()..].iter().all(|f| {
        let plain = !f.starts_with('/') && !f.starts_with('-') && f.ends_with(".transcript") && !f.split('/').any(|c| c.is_empty() || c == "." || c == "..");
        plain
            && !crate::affected::names_products(f)
            && file(f).is_some_and(|text| !crate::affected::names_products(&text) && crate::transcript::command_of(&text).is_some_and(|c| TRANSCRIPTS_RUN_XTASK.contains(&c.as_str())))
    })
}

/// One simple command's verdict for [`cmd_uses_products`]: a `cargo test` by its targets, a [`RUNS_NO_PRODUCTS`]
/// command or a [`transcripts_read_none`] check no, anything else may.
pub(super) fn simple_uses(words: &[String], judge: &Judge) -> bool {
    if runs_no_products(words) || transcripts_read_none(words, judge.file) {
        return false;
    }
    // A gate step's xtask command reads what the gate builds for it (`affected`'s rule).
    let xtask = words.len() > 2 && words[..2] == ["cargo", "xtask"];
    if xtask && crate::affected::xtask_step_reads_none(&words[2..], judge.file) {
        return false;
    }
    match cargo_test(words) {
        None => true,
        Some(t) if !t.unit && t.tests.is_empty() => true,
        Some(t) => t.tests.iter().any(|n| (judge.target)(t.package.as_deref(), n, &t.filters, t.exact) != Some(false)),
    }
}

/// A `cargo test` whose targets are all named, as [`cargo_test`] reads it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct CargoTest {
    pub(super) package: Option<String>,
    /// `--lib`, `--bin <name>` or `--bins`: the package's unit tests.
    pub(super) unit: bool,
    pub(super) tests: Vec<String>,
    /// libtest's name filters (none: every test), and `--exact`.
    pub(super) filters: Vec<String>,
    pub(super) exact: bool,
}

/// `words` as a plain `cargo test` of named targets (`--lib`, `--bin <name>`, `--bins`, `--test <name>`; no target
/// flag: all of them, `unit` and `tests` empty); `None` for anything else (another program, an unknown option, a
/// second package).
pub(super) fn cargo_test(words: &[String]) -> Option<CargoTest> {
    // `--opt=value` is `--opt value`.
    let words: Vec<&str> = words.iter().flat_map(|w| match w.split_once('=') {
        Some((k, v)) if k.starts_with("--") => vec![k, v],
        _ => vec![w.as_str()],
    }).collect();
    let mut it = words.into_iter();
    if it.next() != Some("cargo") || it.next() != Some("test") {
        return None;
    }
    let mut t = CargoTest { package: None, unit: false, tests: Vec::new(), filters: Vec::new(), exact: false };
    let mut harness = false;
    while let Some(w) = it.next() {
        match w {
            // The test binaries' own arguments: libtest's filters and options.
            "--" if !harness => harness = true,
            "--exact" if harness => t.exact = true,
            "--skip" | "--test-threads" | "--format" | "--color" | "-Z" if harness => {
                it.next()?;
            }
            w if harness && w.starts_with('-') => {}
            "-p" | "--package" if t.package.is_none() => t.package = Some(it.next()?.to_string()),
            "--lib" | "--bins" => t.unit = true,
            "--bin" => {
                it.next()?;
                t.unit = true;
            }
            "--test" => t.tests.push(it.next()?.to_string()),
            "-q" | "--quiet" | "--release" | "--no-fail-fast" | "--locked" | "--offline" | "--frozen" => {}
            "--features" | "-F" | "-j" | "--jobs" => {
                it.next();
            }
            // `--tests`, `--all-targets`, `--workspace`, `--doc`, a second package, ...
            w if w.starts_with('-') => return None,
            // A test name filter.
            w => t.filters.push(w.to_string()),
        }
    }
    Some(t)
}

/// PLANTS-PRODUCTS-ONCE: `cmd` as its simple commands (words), when it is a list of them joined by `&&`, `||` or `;`,
/// bare or as the one argument of `sh -c '...'` / `bash -c '...'`. Words may be quoted (`'...'`, or `"..."` without
/// `$`, `` ` `` or `\`); `None` (so: may use the products) for anything else the shell would read: a pipe,
/// redirection, expansion, glob, subshell, background job, comment, a leading variable assignment or a nested `sh`.
pub fn simple_commands(cmd: &str) -> Option<Vec<Vec<String>>> {
    let t = cmd.trim();
    let inner = ["sh -c '", "bash -c '"].iter().find_map(|p| t.strip_prefix(p)?.strip_suffix('\'')).filter(|i| !i.contains('\''));
    let src = inner.unwrap_or(t);
    let (mut cmds, mut cur, mut word, mut in_word) = (Vec::new(), Vec::<String>::new(), String::new(), false);
    let mut chars = src.chars().peekable();
    let end_cmd = |cur: &mut Vec<String>, cmds: &mut Vec<Vec<String>>| -> Option<()> {
        if cur.is_empty() {
            return None;
        }
        cmds.push(std::mem::take(cur));
        Some(())
    };
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' => {
                if in_word {
                    cur.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            '\'' => {
                in_word = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        ch => word.push(ch),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '$' | '`' | '\\' => return None,
                        ch => word.push(ch),
                    }
                }
            }
            '&' | '|' | ';' => {
                if c != ';' && chars.next() != Some(c) {
                    return None;
                }
                if in_word {
                    cur.push(std::mem::take(&mut word));
                    in_word = false;
                }
                end_cmd(&mut cur, &mut cmds)?;
            }
            c if "$`\\()<>*?[]{}~#\n".contains(c) => return None,
            c => {
                in_word = true;
                word.push(c);
            }
        }
    }
    if in_word {
        cur.push(word);
    }
    end_cmd(&mut cur, &mut cmds)?;
    // A variable assignment before the command, or a shell inside the list.
    if cmds.iter().any(|w| w[0].contains('=') || ["sh", "bash", "env", "eval", "exec"].contains(&w[0].as_str())) {
        return None;
    }
    Some(cmds)
}

/// PLANTS-UNGROUPED-MUTANTS: whether `cmd` measures the start-up layout, so its products must be built traced
/// (`NIJI_LAYOUT_TRACE=1`) rather than ungrouped: it names a start-up layout test (`cargo xtask affected`'s
/// [`crate::affected::LAYOUT_TESTS`]) or `layout-check`, or it is a `cargo xtask affected ... --run` without
/// `--only` (a change that reaches `libc.a` selects the layout tests). Any other plant can mark itself `layout:traced`.
#[cfg(test)]
pub fn targets_layout(cmd: &str) -> bool {
    affected_run(cmd) || names_layout(cmd)
}

/// Whether `cmd` names a start-up layout test or `layout-check`, or builds the area binary holding a layout test
/// (`--test <area>`, PRODUCTS-AREA-BINARIES: without a module filter it runs every module of the area).
pub(super) fn names_layout(cmd: &str) -> bool {
    let names = |w: &str| w.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')).any(|t| t == "layout-check" || crate::affected::LAYOUT_TESTS.iter().any(|(_, name)| t == *name));
    let area = |w: &str| crate::affected::LAYOUT_TESTS.iter().any(|(k, name)| *k == crate::products_area::PACKAGE && crate::products_area::area_of(name) == Some(w));
    let words: Vec<&str> = cmd.split_whitespace().collect();
    words.iter().any(|w| names(w) || w.strip_prefix("--test=").is_some_and(area)) || words.windows(2).any(|w| matches!(w, [t, a] if *t == "--test" && area(a)))
}

/// Whether `cmd` runs `cargo xtask affected ... --run` without `--only`.
pub(super) fn affected_run(cmd: &str) -> bool {
    let words: Vec<&str> = cmd.split_whitespace().collect();
    words.windows(2).any(|w| w == ["xtask", "affected"]) && words.contains(&"--run") && !words.iter().any(|w| w.starts_with("--only"))
}

/// XTASK-PLANT-BUILD-OPT (D-X.212): the profile override a plant's `cargo test -p xtask` runs with (its baseline
/// too), as a `--config` after `cargo`; the gate and the workspace profile keep opt-level 2. Each copy has its own
/// target directory and the override gives the unoptimised build its own artefacts, so no cache is shared or
/// overwritten. Measured on 6 mutants (Haswell-EP, 12 CPUs): build plus filtered tests, median 20.4 s wall and 19 CPU s
/// against 56.0 s and 226 CPU s at opt-level 2 (handoff/XTASK-PLANT-BUILD-OPT.md).
pub const XTASK_TEST_CONFIG: &str = "profile.dev.package.xtask.opt-level=0";
/// The tests of an unoptimised baseline may take this long (the sum of libtest's `finished in`): some xtask tests
/// run 7 times slower unoptimised (739 s against 98 s), so a command over it runs as written.
pub const XTASK_UNOPT_TEST_SECS: f64 = 20.0;
/// The limit of an unoptimised baseline (its build and tests): what a command that falls back wastes at most.
pub const XTASK_UNOPT_BASELINE_SECS: u64 = 150;

/// `cmd` with [`XTASK_TEST_CONFIG`] when it is one simple command, a `cargo test -p xtask` with a test name filter or
/// of `--test` targets only (a whole unit-test run is long unoptimised); `None` (run as written) for anything else.
pub fn xtask_unoptimised(cmd: &str) -> Option<String> {
    let cmds = simple_commands(cmd)?;
    let [words] = cmds.as_slice() else { return None };
    let t = cargo_test(words)?;
    if t.package.as_deref() != Some("xtask") || (t.filters.is_empty() && (t.unit || t.tests.is_empty())) {
        return None;
    }
    let quote = |w: &String| {
        if !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || "_-.,:=/+@%".contains(c)) {
            w.clone()
        } else {
            format!("'{}'", w.replace('\'', r"'\''"))
        }
    };
    let rest: Vec<String> = words[1..].iter().map(quote).collect();
    Some(format!("cargo --config {XTASK_TEST_CONFIG} {}", rest.join(" ")))
}

/// Whether an unoptimised baseline that ended with `rc` and wrote `log` keeps its command unoptimised: it passed and
/// its tests (libtest's `finished in`, summed over the test binaries) took at most [`XTASK_UNOPT_TEST_SECS`].
pub fn keeps_unoptimised(end: End, log: &str) -> Result<f64, String> {
    match end {
        End::Exited(0) => {}
        End::Exited(rc) => return Err(format!("exit {rc}")),
        End::Limit => return Err("timed out".into()),
    }
    let secs: Vec<f64> = log.lines().filter(|l| l.starts_with("test result:")).filter_map(|l| l.rsplit_once("finished in ")?.1.trim().strip_suffix('s')?.parse().ok()).collect();
    match secs.iter().sum::<f64>() {
        _ if secs.is_empty() => Err("no test result line".into()),
        s if s > XTASK_UNOPT_TEST_SECS => Err(format!("its tests took {s:.1} s, over {XTASK_UNOPT_TEST_SECS} s")),
        s => Ok(s),
    }
}

/// The start-up layout of a plants run's product build (`NIJI_LAYOUT_TRACE`, [`crate::hotlists::TRACE_ENV`]).
pub(super) fn layout_env(layout: crate::hotlists::Layout) -> &'static str {
    match layout {
        crate::hotlists::Layout::Traced => "1",
        crate::hotlists::Layout::Ungrouped => "ungrouped",
    }
}

pub(super) fn layout_name(layout: crate::hotlists::Layout) -> &'static str {
    match layout {
        crate::hotlists::Layout::Traced => "traced",
        crate::hotlists::Layout::Ungrouped => "ungrouped",
    }
}

/// The outcome of a run: the exit status and the verdict per plant (in file order).
#[derive(Debug)]
pub struct Outcome {
    pub code: u8,
    pub verdicts: Vec<(String, Verdict)>,
}

/// PLANTS-RELEASE-TEST-PROFILE (D-X.211): whether `cmd` builds with the release profile (`--release`, `-r` or
/// `--profile release` among its words). That profile links with fat LTO in one codegen unit, so every mutant
/// recompiles and fat-links its test binary.
pub(super) fn builds_release(cmd: &str) -> bool {
    let words: Vec<&str> = cmd.split(|c: char| c.is_whitespace() || "'\";&|()".contains(c)).filter(|w| !w.is_empty()).collect();
    words.iter().enumerate().any(|(i, w)| match *w {
        "--release" | "--profile=release" => true,
        // `-r` is cargo's short `--release` only in a cargo command.
        "-r" => words[..i].contains(&"cargo"),
        "--profile" => words.get(i + 1) == Some(&"release"),
        _ => false,
    })
}

/// PLANTS-RELEASE-TEST-PROFILE (D-X.211): one WARN-RELEASE line per plant whose command builds with the release
/// profile, with the measured cost and the profile to use instead.
pub fn release_warnings(plants: &[Plant]) -> Vec<String> {
    plants.iter().filter(|p| builds_release(&p.cmd)).map(|p| format!("plants: WARN-RELEASE: {}: its command builds with --release: {RELEASE_COST}", p.id)).collect()
}

/// What a `--release` plant costs (step 0 of PLANTS-RELEASE-TEST-PROFILE, D-X.211) and what to use instead.
pub(super) const RELEASE_COST: &str = "every mutant then recompiles and fat-links its test binary (measured on niji-math: 219 CPU s per mutant, 18 in the dev profile, which builds niji, niji-boundary and niji-math at opt-level 2); a plant command should not use --release (docs/plants.md, D-X.211)";
