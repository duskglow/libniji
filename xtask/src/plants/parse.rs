//! The plants file: its lines, their patterns and the mutation each makes.

use super::*;

/// Parse a plants file (see the module comment). Every line is checked; the errors are joined.
pub fn parse_plants(text: &str) -> Result<Vec<Plant>, String> {
    let mut plants: Vec<Plant> = Vec::new();
    let mut errors = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match parse_line(line) {
            Ok(p) if plants.iter().any(|q| q.id == p.id) => errors.push(format!("line {}: duplicate plant id {}", n + 1, p.id)),
            Ok(p) => plants.push(p),
            Err(e) => errors.push(format!("line {}: {e}", n + 1)),
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("; "));
    }
    if plants.is_empty() {
        return Err("the plants file has no plants".into());
    }
    Ok(plants)
}

pub(super) fn parse_line(line: &str) -> Result<Plant, String> {
    let mut fields: Vec<&str> = line.split(" | ").map(str::trim).collect();
    // Optional fields after the expectation, in either order: `layout:traced`, and `skips:<set>[,<set>...]`, the
    // test sets whose skip under the mutant is expected (a set as a skip line names it, `crate::skip_line::is_set`).
    let mut layout = false;
    let mut skips: Option<Vec<String>> = None;
    while fields.len() >= 5 {
        let last = fields[fields.len() - 1];
        if let Some(v) = last.strip_prefix("layout:") {
            if v.trim() != "traced" || layout {
                return Err(format!("`layout:{v}`: the only layout mark is `layout:traced`, once (the plant's products are built with the traced start-up layout)"));
            }
            layout = true;
        } else if let Some(v) = last.strip_prefix("skips:") {
            let sets: Vec<String> = v.split(',').map(|t| t.trim().to_string()).collect();
            if skips.is_some() || !sets.iter().all(|t| crate::skip_line::is_set(t)) {
                return Err(format!("`skips:{v}`: one field naming the test sets whose skip is expected, `skips:<set>[,<set>...]`"));
            }
            skips = Some(sets);
        } else {
            break;
        }
        fields.pop();
    }
    if fields.len() < 4 {
        return Err("expected `id | path | pattern | cmd | msg:<regex>` (or `equivalent:<reason>` last)".into());
    }
    let (id, path, pattern) = (fields[0], fields[1], fields[2]);
    // The last field (from the fifth on) is the expectation; a `cmd` may itself contain ` | `.
    let last = if fields.len() >= 5 { fields[fields.len() - 1] } else { "" };
    let field = fields.len();
    let expect = if let Some(re) = last.strip_prefix("msg:") {
        if re.is_empty() { return Err(format!("field {field} (msg): msg: needs a regex")) }
        ere_valid(re).map_err(|e| format!("field {field} (msg): `{re}` is no extended regular expression the judge's grep -E reads: {e}"))?;
        Expect::Msg(re.to_string())
    } else if let Some(why) = last.strip_prefix("equivalent:") {
        if why.trim().is_empty() { return Err("equivalent: needs a reason".into()) }
        Expect::Equivalent(why.trim().to_string())
    } else if fields.len() >= 5 && looks_like_expectation(last) {
        // Read as one more ` | ` part of the command it would run as a shell pipe stage, its expectation lost.
        return Err(format!("field {field} (expectation) `{last}`: an expectation is `msg:<regex>` or `equivalent:<reason>` (a trailing mark is `layout:traced` or `skips:<set>,...`)"));
    } else {
        Expect::RcOnly
    };
    let cmd_end = if expect == Expect::RcOnly { fields.len() } else { fields.len() - 1 };
    let cmd = fields[3..cmd_end].join(" | ");
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) {
        return Err(format!("bad plant id `{id}` (letters, digits, - _ . only)"));
    }
    let rel = Path::new(path);
    if path.is_empty() || rel.is_absolute() || rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(format!("{id}: path `{path}` must be relative to the tree, without `..`"));
    }
    if cmd.trim().is_empty() {
        return Err(format!("{id}: empty cmd"));
    }
    // An unknown `cargo xtask <c>` fails, and a failing cmd reads as the plant caught: every one must be a command.
    let words: Vec<&str> = cmd.split_whitespace().collect();
    for (i, _) in words.windows(2).enumerate().filter(|(_, w)| *w == ["cargo", "xtask"]) {
        let c = words.get(i + 2).copied().unwrap_or("");
        if !crate::is_command(c) {
            return Err(format!("{id}: `cargo xtask {c}` names no command xtask dispatches"));
        }
    }
    let pattern = if let Some(lit) = pattern.strip_prefix("lit:") {
        // `<old> ==>` with nothing after it deletes `<old>` (the field is trimmed).
        let (old, new) = lit.split_once(" ==> ").or_else(|| lit.strip_suffix(" ==>").map(|o| (o, ""))).ok_or(format!("{id}: lit: needs `<old> ==> <new>`"))?;
        if old.is_empty() { return Err(format!("{id}: empty literal")) }
        Pattern::Literal { old: old.to_string(), new: new.to_string() }
    } else if let Some(e) = pattern.strip_prefix("perl:") {
        check_perl(e).map_err(|m| format!("{id}: {m}"))?;
        Pattern::Perl(e.to_string())
    } else {
        return Err(format!("{id}: pattern must start with lit: or perl:"));
    };
    if path.ends_with(".S") {
        let text = match &pattern { Pattern::Literal { old, .. } => old.as_str(), Pattern::Perl(e) => e.as_str() };
        if !names_machine_anchor(text) {
            return Err(format!("{id}: a plant on a .S file must name its `niji_machine_<fn>:` label (e.g. perl:s/(niji_machine_<fn>:.*?)<pattern>/$1<replacement>/s)"));
        }
    }
    Ok(Plant { id: id.to_string(), path: path.to_string(), pattern, cmd, expect, layout, skips: skips.unwrap_or_default() })
}

/// A last field that reads as a misspelt expectation or mark (`msq:x`, `Msg:x`, `msg x`, `equivalent same`) rather
/// than a pipe stage of the command: a word of letters, `-` and `_` followed by `:`, or `msg`/`equivalent` and a space.
pub(super) fn looks_like_expectation(last: &str) -> bool {
    let word = last.split(':').next().unwrap_or("");
    (last.contains(':') && !word.is_empty() && word.chars().all(|c| c.is_ascii_alphabetic() || "-_".contains(c)))
        || ["msg ", "equivalent "].iter().any(|k| last.to_ascii_lowercase().starts_with(k))
}

/// `Err` with grep's complaint when `re` is no extended regular expression `grep -E` accepts (status 2), as the
/// judge reads it (`exec::log_matches`): a bad one would never match and report a message mismatch.
pub(super) fn ere_valid(re: &str) -> Result<(), String> {
    let out = Command::new("grep").args(["-q", "-E", "-e", re]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).output().map_err(|e| format!("cannot run grep: {e}"))?;
    if out.status.code() == Some(2) {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(())
}

/// A `perl:` pattern is one `s` substitution changing one site: no `g` (every site) and no `r`
/// (which would leave the file unchanged).
pub(super) fn check_perl(e: &str) -> Result<(), String> {
    let mut chars = e.chars();
    let delim_ok = chars.next() == Some('s') && chars.next().is_some_and(|d| !d.is_alphanumeric() && !d.is_whitespace());
    if !delim_ok {
        return Err(format!("perl: must be one substitution s/<re>/<replacement>/<flags>, got `{e}`"));
    }
    let flags: String = e.chars().rev().take_while(char::is_ascii_lowercase).collect();
    if flags.contains('g') || flags.contains('r') {
        return Err("perl: the /g and /r flags are refused (a plant changes exactly one site)".into());
    }
    Ok(())
}

pub(super) fn names_machine_anchor(text: &str) -> bool {
    text.match_indices("niji_machine_").any(|(i, m)| {
        let rest = &text[i + m.len()..];
        let name_len = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').count();
        name_len > 0 && rest[name_len..].starts_with(':')
    })
}

/// The mutant of `src`, or why the plant is refused (no site, more than one site, no change).
pub fn mutate(src: &str, pattern: &Pattern) -> Result<String, String> {
    let (sites, out) = match pattern {
        Pattern::Literal { old, new } => (src.matches(old.as_str()).count(), src.replacen(old.as_str(), new, 1)),
        Pattern::Perl(e) => perl_substitute(src, e)?,
    };
    match sites {
        0 => Err("the pattern matches no site".into()),
        1 if out == src => Err("the pattern matches one site but the replacement changes nothing".into()),
        1 => Ok(out),
        n => Err(format!("the pattern matches {n} sites; a plant must change exactly one (anchor it)")),
    }
}

/// Apply a `s///` expression with perl: the number of sites it matches (the same expression with
/// `/g`) and the text after one substitution.
pub(super) fn perl_substitute(src: &str, e: &str) -> Result<(usize, String), String> {
    const SCRIPT: &str = r#"binmode STDIN; binmode STDOUT; local $/; my $src = <STDIN>; my $e = $ENV{NIJI_PLANT_EXPR};
my $all = $src; my $n = eval "\$all =~ ${e}g"; die "bad perl: expression: $@" if $@;
my $one = $src; eval "\$one =~ $e"; die "bad perl: expression: $@" if $@;
print(($n || 0), "\n", $one);"#;
    let mut child = Command::new("perl")
        .args(["-e", SCRIPT])
        .env("NIJI_PLANT_EXPR", e)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("cannot run perl: {err}"))?;
    let mut stdin = child.stdin.take().ok_or("perl: no stdin")?;
    let input = src.as_bytes().to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let out = child.wait_with_output().map_err(|err| format!("perl: {err}"))?;
    let _ = writer.join();
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let text = String::from_utf8(out.stdout).map_err(|_| "perl: the result is not UTF-8")?;
    let (n, rest) = text.split_once('\n').ok_or("perl: no result")?;
    Ok((n.trim().parse().map_err(|_| format!("perl: bad site count {n}"))?, rest.to_string()))
}

/// Check every plant against the tree it will run on.
pub(super) fn check_all(tree: &Path, plants: &[Plant]) -> Result<(), String> {
    let errors: Vec<String> = plants
        .iter()
        .filter_map(|p| {
            let src = fs::read_to_string(tree.join(&p.path)).map_err(|e| format!("cannot read {}: {e}", p.path));
            src.and_then(|s| mutate(&s, &p.pattern)).err().map(|e| format!("{} ({}): {e}", p.id, p.path))
        })
        .collect();
    if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
}
