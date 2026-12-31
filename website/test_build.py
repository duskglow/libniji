#!/usr/bin/env python3
# SPDX-License-Identifier: LGPL-2.1-or-later
"""Tests of the website generator (website/build.py): the whole site builds from this tree and checks clean, the
checker catches what it must, and the Markdown renderer and link rewriting handle what the repository's documents
use. xtask/tests/website.rs runs this suite in the gate. Trace: no spec clause (project tooling)."""

import os
import shutil
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import build  # noqa: E402


def render(md, src="docs/x.md", others=()):
    """Render one Markdown text as repository file `src`; `others` are more page sources the site holds.
    Returns (page, body with links resolved)."""
    site = build.Site(build.REPO, "/nonexistent")
    for s in others:
        site.add(build.Page(s, s[:-3] + ".html"))
    page = build.Page(src, src[:-3] + ".html")
    site.add(page)
    page.body = build.Renderer(site, page).render(md)
    site.resolve_links(page)
    return page, page.body, site


class WholeSite(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.mkdtemp(prefix="niji-website-")
        cls.out = os.path.join(cls.tmp, "site")
        cls.site = build.build(build.REPO, cls.out)

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.tmp, ignore_errors=True)

    def test_checks_clean(self):
        pages, checked, errors = build.check_site(self.out)
        self.assertEqual(errors, [])
        self.assertGreater(pages, 200)
        self.assertGreater(checked, 3000)

    def test_required_sections_present(self):
        for p in [self.site.assets[a] for a in ("search-index.js", "search.js", "style.css", "mascot.webp")] + [
                  "index.html", "search.html", "LICENSE.html", "project.html", "docs/index.html", "spec/index.html", "glibc-functional-spec.html",
                  "plan/07-decisions/index.html", "docs/RELEASE-NOTES.html", "docs/differences-from-glibc.html",
                  "docs/compat-flags.html", "docs/tunables.html", "docs/testing.html", "docs/clean-room.html",
                  "docs/PRINCIPLES.html", "docs/toolchain.html", "docs/install-packages.html",
                  "docs/architecture.html", "CONTRIBUTING.html", "SECURITY.html", "AI_POLICY.html"]:
            self.assertTrue(os.path.isfile(os.path.join(self.out, p)), p)

    def test_decision_rows_are_anchored_and_indexed(self):
        with open(os.path.join(self.out, self.site.assets["search-index.js"]), encoding="utf-8") as f:
            idx = f.read()
        self.assertIn('"D-4.42"', idx)
        with open(os.path.join(self.out, "plan/07-decisions/s04-byte-arrays-and-strings.html"), encoding="utf-8") as f:
            self.assertIn('<tr id="D-4.42">', f.read())

    def test_no_page_titled_by_file_name(self):
        named = [p.out for p in self.site.pages.values() if p.title and p.title.endswith(".md")]
        self.assertEqual(named, [])

    def test_assets_are_content_hashed(self):
        # Defect: an asset written or referred to under its plain name, which a cache may keep serving.
        for name in ("style.css", "search.js", "search-index.js", "mascot.webp"):
            hashed = self.site.assets[name]
            m = build.HASHED.match(hashed)
            self.assertTrue(m, hashed)
            with open(os.path.join(self.out, hashed), "rb") as f:
                self.assertEqual(build.content_hash(f.read()), m.group(2), hashed)
            self.assertFalse(os.path.exists(os.path.join(self.out, name)), name)
        a = self.site.assets
        with open(os.path.join(self.out, "docs", "index.html"), encoding="utf-8") as f:
            self.assertIn(f'<link rel="stylesheet" href="../{a["style.css"]}">', f.read())
        with open(os.path.join(self.out, "index.html"), encoding="utf-8") as f:
            self.assertIn(f'<div class="hero-art"><img src="{a["mascot.webp"]}"', f.read())
        with open(os.path.join(self.out, "search.html"), encoding="utf-8") as f:
            page = f.read()
        self.assertIn(f'<script src="{a["search-index.js"]}"></script>', page)
        self.assertIn(f'<script src="{a["search.js"]}"></script>', page)

    def test_same_tree_builds_byte_identical(self):
        # Defect: anything in the output that varies from run to run (order, time, randomness) or a stale file.
        again = os.path.join(self.tmp, "again")
        build.build(build.REPO, again)
        self.assertEqual(tree_bytes(again), tree_bytes(self.out))


def tree_bytes(top):
    found = {}
    for dirpath, _, files in os.walk(top):
        for f in files:
            path = os.path.join(dirpath, f)
            with open(path, "rb") as fh:
                found[os.path.relpath(path, top)] = fh.read()
    return found


class AssetNames(unittest.TestCase):
    def test_changed_bytes_change_the_name(self):
        # Defect: a changed asset keeping its old name (the name not derived from the bytes), or pages not
        # following the new name.
        tmp = tempfile.mkdtemp(prefix="niji-website-assets-")
        old_here = build.HERE
        try:
            repo = os.path.join(tmp, "repo")
            os.makedirs(os.path.join(repo, "docs"))
            with open(os.path.join(repo, "docs", "ok.md"), "w", encoding="utf-8") as f:
                f.write("# OK\n")
            with open(os.path.join(repo, "LICENSE"), "w", encoding="utf-8") as f:
                f.write("licence\n")
            here = os.path.join(tmp, "website")
            for d in ("static", "pages"):
                shutil.copytree(os.path.join(old_here, d), os.path.join(here, d))
            build.HERE = here
            try:
                a = build.build(repo, os.path.join(tmp, "a"))
                with open(os.path.join(here, "static", "style.css"), "a", encoding="utf-8") as f:
                    f.write("/* changed */\n")
                b = build.build(repo, os.path.join(tmp, "b"))
            finally:
                build.HERE = old_here
            self.assertNotEqual(a.assets["style.css"], b.assets["style.css"])
            for name in ("search.js", "search-index.js", "mascot.webp"):
                self.assertEqual(a.assets[name], b.assets[name], name)
            with open(os.path.join(tmp, "b", "docs", "ok.html"), encoding="utf-8") as f:
                page = f.read()
            self.assertIn(f'href="../{b.assets["style.css"]}"', page)
            self.assertNotIn(a.assets["style.css"], page)
            # The tiny tree lacks pages the front page links to; only the asset references are judged here.
            errors = build.check_site(os.path.join(tmp, "b"))[2]
            self.assertEqual([e for e in errors if ".css" in e or ".js" in e or ".webp" in e or "hash" in e], [])
        finally:
            shutil.rmtree(tmp, ignore_errors=True)


class Checker(unittest.TestCase):
    def setUp(self):
        self.out = tempfile.mkdtemp(prefix="niji-website-check-")

    def tearDown(self):
        shutil.rmtree(self.out, ignore_errors=True)

    def write(self, name, body, title="T"):
        os.makedirs(os.path.dirname(os.path.join(self.out, name)), exist_ok=True)
        with open(os.path.join(self.out, name), "w", encoding="utf-8") as f:
            f.write(f"<html><head><title>{title}</title></head><body>{body}</body></html>")

    def errors(self):
        return build.check_site(self.out)[2]

    def test_clean(self):
        m = build.hashed_name("m.webp", b"RIFF")
        self.write("a.html", f'<h1 id="x">x</h1><a href="b/c.html#y">c</a><img src="{m}" alt="">')
        self.write("b/c.html", '<p id="y">y</p><a href="../a.html#x">a</a><a href="https://example.org/">e</a>')
        with open(os.path.join(self.out, m), "wb") as f:
            f.write(b"RIFF")
        self.assertEqual(self.errors(), [])

    def test_unhashed_asset(self):
        self.write("a.html", '<link rel="stylesheet" href="style.css">')
        with open(os.path.join(self.out, "style.css"), "wb") as f:
            f.write(b"p{}")
        self.assertTrue(any("style.css is not a content-hashed name" in e for e in self.errors()))

    def test_hash_mismatch(self):
        self.write("a.html", '<script src="s.00000000.js"></script>')
        with open(os.path.join(self.out, "s.00000000.js"), "wb") as f:
            f.write(b"x")
        self.assertTrue(any("not that of its contents" in e for e in self.errors()))

    def test_missing_file(self):
        self.write("a.html", '<a href="nope.html">n</a>')
        self.assertTrue(any("does not resolve" in e for e in self.errors()))

    def test_missing_anchor(self):
        self.write("a.html", '<a href="b.html#gone">n</a>')
        self.write("b.html", '<p id="here">h</p>')
        self.assertTrue(any("no anchor 'gone'" in e for e in self.errors()))

    def test_missing_title(self):
        self.write("a.html", "<p>x</p>", title="  ")
        self.assertTrue(any("no title" in e for e in self.errors()))

    def test_absolute_link(self):
        self.write("a.html", '<a href="/a.html">a</a>')
        self.assertTrue(any("absolute link" in e for e in self.errors()))

    def test_outside_the_site(self):
        self.write("a.html", '<a href="../x.html">a</a>')
        self.assertTrue(any("does not resolve" in e for e in self.errors()))

    def test_third_party_load(self):
        self.write("a.html", '<script src="https://cdn.example/x.js"></script>')
        self.assertTrue(any("from another site" in e for e in self.errors()))

    def test_image_without_alt(self):
        self.write("a.html", '<img src="a.html">')
        self.assertTrue(any("without alt" in e for e in self.errors()))


class Markdown(unittest.TestCase):
    def test_headings_get_github_anchors(self):
        page, body, _ = render("# Title\n\n## The system flavour (Yohane Linux)\n\n## Title\n")
        self.assertEqual(page.title, "Title")
        self.assertIn('id="the-system-flavour-yohane-linux"', body)
        self.assertIn('id="title-1"', body)

    def test_link_to_page_becomes_relative_html(self):
        _, body, _ = render("[a](../spec/ERRATA.md#e5) [b](toolchain.md)", others=["spec/ERRATA.md", "docs/toolchain.md"])
        self.assertIn('href="../spec/ERRATA.html"', body)  # #e5 is not an anchor there: dropped
        self.assertIn('href="toolchain.html"', body)

    def test_existing_anchor_kept(self):
        _, body, site = render("## Here\n\n[self](#here) [gone](#gone)")
        self.assertIn('href="#here"', body)
        self.assertIn('href="x.html"', body)
        self.assertEqual(len(site.dropped_anchors), 1)

    def test_non_page_file_goes_to_github(self):
        _, body, _ = render("[c](../xtask/src/main.rs) [d](../crates)")
        self.assertIn(f'href="{build.GITHUB}/blob/main/xtask/src/main.rs"', body)
        self.assertIn(f'href="{build.GITHUB}/tree/main/crates"', body)

    def test_html_is_escaped(self):
        _, body, _ = render("a <script>alert(1)</script> b<br>c\n\n<img src=x onerror=y>")
        self.assertNotIn("<script>", body)
        self.assertNotIn("<img", body)
        self.assertIn("&lt;script&gt;", body)
        self.assertIn("b<br>c", body)

    def test_table_with_pipe_in_code_and_row_id(self):
        page, body, _ = render("| ID | Decision |\n|---|---|\n| D-4.42 | `a|b` and **c** |\n| x | y |\n")
        self.assertIn('<tr id="D-4.42">', body)
        self.assertIn("<code>a|b</code>", body)
        self.assertIn("<strong>c</strong>", body)
        self.assertEqual(page.rows[0][0], "D-4.42")

    def test_nested_lists_and_code(self):
        md = "- one\n  - inner `x`\n- two\n\n1. first\n2. second\n\n```sh\na < b\n```\n"
        _, body, _ = render(md)
        self.assertIn("<ul>\n<li>one\n<ul>\n<li>inner <code>x</code></li>\n</ul></li>\n<li>two</li>\n</ul>", body)
        self.assertIn("<ol>", body)
        self.assertIn('<pre><code class="language-sh">a &lt; b</code></pre>', body)
        # Another bullet character starts another list; the blank line before it does not make the first loose.
        _, body, _ = render("- a\n- b\n\n* c\n")
        self.assertIn("<ul>\n<li>a</li>\n<li>b</li>\n</ul>\n<ul>\n<li>c</li>\n</ul>", body)

    def test_emphasis_leaves_snake_case(self):
        _, body, _ = render("a *b* _c_ snake_case_name **d**")
        self.assertIn("<em>b</em>", body)
        self.assertIn("<em>c</em>", body)
        self.assertIn("snake_case_name", body)
        self.assertIn("<strong>d</strong>", body)

    def test_bare_url_and_autolink(self):
        _, body, _ = render("see https://example.org/a. and <https://example.org/b>")
        self.assertIn('<a href="https://example.org/a" rel="noopener">', body)
        self.assertIn('<a href="https://example.org/b" rel="noopener">', body)

    def test_clean_room_marker_excludes_page(self):
        tmp = tempfile.mkdtemp(prefix="niji-website-cr-")
        try:
            repo = os.path.join(tmp, "repo")
            os.makedirs(os.path.join(repo, "docs"))
            with open(os.path.join(repo, "docs", "ok.md"), "w", encoding="utf-8") as f:
                f.write("# OK\n")
            with open(os.path.join(repo, "docs", "bad.md"), "w", encoding="utf-8") as f:
                f.write("# Bad\n\n" + build.CLEAN_ROOM_MARKERS[0] + "\n")
            with open(os.path.join(repo, "LICENSE"), "w", encoding="utf-8") as f:
                f.write("licence\n")
            site = build.build(repo, os.path.join(tmp, "out"))
            self.assertIn("docs/ok.md", site.by_src)
            self.assertNotIn("docs/bad.md", site.by_src)
            self.assertEqual([s for s, _ in site.excluded], ["docs/bad.md"])
            self.assertFalse(os.path.exists(os.path.join(tmp, "out", "docs", "bad.html")))
        finally:
            shutil.rmtree(tmp, ignore_errors=True)


class Cli(unittest.TestCase):
    def test_check_and_out_flags(self):
        # Trace: no spec clause (project tooling).
        import contextlib
        import io
        tmp = tempfile.mkdtemp(prefix="niji-website-cli-")
        old_repo, old_here = build.REPO, build.HERE
        try:
            repo = os.path.join(tmp, "repo")
            os.makedirs(os.path.join(repo, "docs"))
            with open(os.path.join(repo, "docs", "RELEASE-NOTES.md"), "w", encoding="utf-8") as f:
                f.write("# Release notes\n")
            with open(os.path.join(repo, "LICENSE"), "w", encoding="utf-8") as f:
                f.write("licence\n")
            here = os.path.join(tmp, "website")
            shutil.copytree(os.path.join(old_here, "static"), os.path.join(here, "static"))
            os.makedirs(os.path.join(here, "pages"))
            home_path = os.path.join(here, "pages", "home.html")
            with open(home_path, "w", encoding="utf-8") as f:
                f.write('<h1 id="home">Home</h1>\n')
            with open(os.path.join(here, "pages", "search.html"), "w", encoding="utf-8") as f:
                f.write('<h1 id="search">Search</h1>\n')
            build.REPO, build.HERE = repo, here
            out_ok = os.path.join(tmp, "out-ok")
            out_eq = os.path.join(tmp, "out-eq")
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(build.main(["--check", "--out", out_ok]), 0)
                self.assertTrue(os.path.isfile(os.path.join(out_ok, "index.html")))
                self.assertEqual(build.main([f"--out={out_eq}", "--check"]), 0)
                self.assertTrue(os.path.isfile(os.path.join(out_eq, "index.html")))
                with open(home_path, "w", encoding="utf-8") as f:
                    f.write('<h1 id="home">Home</h1><a href="missing.html">broken</a>\n')
                out_bad = os.path.join(tmp, "out-bad")
                self.assertEqual(build.main(["--no-check", f"--out={out_bad}"]), 0)
                self.assertEqual(build.main(["--no-check", "--check", f"--out={out_bad}"]), 1)
                self.assertEqual(build.main(["--unknown-flag"]), 2)
        finally:
            build.REPO, build.HERE = old_repo, old_here
            shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    unittest.main(verbosity=1)
