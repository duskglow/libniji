# WEBSITE-LIBNIJI-ORG: the libniji.org site

Branch `task/website-libniji-org`. Code head `23b393a67` (the handoff commit sits on top). Role mei:~/w/s2.

## What is there

* `website/build.py` (stdlib-only Python; its own Markdown renderer) writes the whole site to `target/website/` and
  then checks it: titles, internal links and anchors, alt text, nothing loaded from another site.
  `website/README.md` covers how to build, what to upload and what the build reads.
* Front page `website/pages/home.html`: what libniji is, what it's for, where to find it, how to try it, and the
  status. The mascot (WebP) is in `website/static/`. Search: `website/pages/search.html` plus `static/search.js`,
  using a generated `search-index.js` (titles, headings, decision and compat ids).
* Documentation tree: the Markdown of the top level, docs/, spec/, plan/ (decision views included), benchmarks/,
  validation/, conformance/, tools/ and crates/, with an index page per section. 281 pages, 7.3 MiB,
  6545 internal links and anchors checked, 0 errors.
* Gate: `xtask/tests/website.rs` runs `website/test_build.py` (22 tests), and `cargo xtask website` runs it on its
  own. Coordinator note (owner 12-02): `affected` puts `website/` in the docs class and selects only
  `cargo xtask website` and `static` for it. Unit test `website_paths_select_the_site_check_only`. Decision D-X.187.
* Plants: `handoff/WEBSITE-LIBNIJI-ORG-plants.txt` (16: 14 on build.py, 2 on affected.rs). plants-3: 15 CAUGHT, and list-loose-type SURVIVED (equivalent: the delimiter test beside it already separates bullet from ordered lists); replanted on the delimiter as list-loose-delim; plants-4 showed that one survived too (the type test beside it separates bullet from ordered lists, so the delimiter test matters only between two bullet characters, which no test had), so test_nested_lists_and_code gained that case; the final runs are precheck-4, gate-3 and plants-5.

## Proof of "try it"

Script `~/work/WEBSITE-LIBNIJI-ORG/tryit.sh` on mei (job website-libniji-org-tryit-2). It builds a clean trixie root
with mmdebstrap --mode=unshare from the local mirror (gcc, binutils, libc6-dev and linux-libc-dev preinstalled), then
runs `unshare -n chroot` (only `lo` present). The packages were niji6 and niji6-dev of snapshot 2026-12-01.3, under
their published names (`.` for `~`). These all returned rc 0: apt install of both debs, niji-gcc of a dynamic hello
(prints "Hello from libniji!"), the readelf interpreter line `/usr/lib/niji/lib64/ld-linux-x86-64.so.2`, a static
hello, and apt purge. The first attempt (tryit) used `apt install --no-download` (my addition), which apt rejects
with local files. The page shows the docs' form without it.

## Not done, and why

* PNG fallback for the mascot: no converter on chisato, mei or keke (no dwebp, cwebp, ImageMagick, PIL or ffmpeg).
* Screenshots: no headless browser on those hosts.
* `sha256sum -c SHA256SUMS` is described in words, not shown as a command: it was not run in the root.
* Source issues, rendered as the source has them: `glibc-functional-spec.md` links an anchor `...linux-x8664` where
  the heading is `x86_64` (the build links to the page instead). `plan/09-open-decisions-and-review-log.md` §9.1
  has a blank line inside its table, so GitHub and this site both end the table there.

## Next step

None for this story. Upload `target/website/` (after `python3 website/build.py`) to the web host.
The main.rs change (the `website` subcommand) gives this landing one FULL train run ("FULL: the train's"). After
that, a website/ change selects only `cargo xtask website`.
