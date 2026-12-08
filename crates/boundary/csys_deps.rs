// The parser of the compiler's dependency output that `build.rs` uses to watch what it compiles (PRODUCT-BUILD-BOUNDARY-ONCE).
// Included by `build.rs` and by `cargo xtask so`'s watch check (`xtask/src/so.rs`, `check_boundary_watch`): one parser for both.
// The including scope provides `PathBuf`.

/// The files a compiler's dependency output (`-MD -MF`, one make rule `<object>: <source> <header>...`) names as
/// read: line continuations joined, `\ ` an escaped space, `$$` a `$`.
fn depfile_paths(text: &str) -> Vec<PathBuf> {
    let joined = text.replace("\\\r\n", " ").replace("\\\n", " ");
    let Some((_, deps)) = joined.split_once(": ") else { return Vec::new() };
    let (mut out, mut cur, mut esc) = (Vec::new(), String::new(), false);
    for ch in deps.replace("$$", "$").chars() {
        match (esc, ch) {
            (false, '\\') => esc = true,
            (false, c) if c.is_whitespace() => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur).into());
                }
            }
            (true, c) if c != ' ' && c != '#' => {
                cur.push('\\');
                cur.push(c);
                esc = false;
            }
            (_, c) => {
                cur.push(c);
                esc = false;
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur.into());
    }
    out
}
