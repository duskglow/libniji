# The libniji.org website

The static site for libniji.org: a front page, and a documentation tree generated from this repository so that it
says what the repository says.

## Building

```sh
python3 website/build.py                 # writes target/website/ and checks it
python3 website/build.py --out <dir>     # another output directory (it is replaced)
python3 -I website/test_build.py         # the generator's tests (the gate runs them: xtask/tests/website.rs)
```

It needs Python 3 and nothing else: the Markdown renderer is part of `build.py` (standard library only, no network).
A build takes a few seconds and ends with the check: every page has a title, every internal link and anchor resolves,
every image has alt text, and no page loads anything from another site. A failed check exits 1 and names the pages.
The summary lines give the page count, the output size, any source that was left out, and any source link whose
anchor does not exist (it links to the page instead).

## What goes to the web host

Everything in the output directory (`target/website/` by default; `target/` is ignored by git), as it is. Upload
the contents of that directory to the site's document root. The files are plain HTML, one stylesheet, the mascot
image, and two small scripts used only by the search page (`search.js` and its index `search-index.js`). There is
nothing to run on the server; there are no cookies, trackers, web fonts or scripts from other sites. Every link
between pages is relative, so the site also works from any directory and when opened from disk (`file://`).

## What the build reads

* `website/pages/home.html` (the front page) and `website/pages/search.html` (the search page): the site's own text.
* `website/static/`: `style.css`, `search.js` and `mascot.webp`, copied as they are.
* From the repository, every Markdown file of: the top level (`README.md`, `CONTRIBUTING.md`, `SECURITY.md`,
  `AI_POLICY.md`, `CODE_OF_CONDUCT.md`, `glibc-functional-spec.md`, `implementation-plan.md`), `docs/`, `spec/`,
  `plan/` (with the generated decision views in `plan/07-decisions/`), `benchmarks/`, `validation/`, `conformance/`,
  `tools/` and `crates/`, and `LICENSE`. The decision index counts the records in `records/decisions/`.
* Not rendered: `handoff/`, `results/` and `records/` (the decision records are shown through their generated
  views), and every file that is not Markdown. Links to them point to the file on GitHub.

Each generated page names its source file and carries that file's licence. A source that carries glibc's licence
header text is left out (the clean-room rules), and the build says so.

## Changing the site

* The front page's "Try it" commands were each run in a clean, offline Debian 13 (trixie) root with a snapshot's
  packages. Change one only after running the new form the same way.
* Colours come from the mascot's rainbow (`style.css`, top); text colours keep WCAG AA contrast in the light and the
  dark scheme.
* The navigation and the section index pages are in `build.py` (`SECTIONS`, `DOCS_START`, `build_indexes`).
