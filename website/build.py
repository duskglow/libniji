#!/usr/bin/env python3
# SPDX-License-Identifier: LGPL-2.1-or-later
"""Build the libniji.org website: a front page and a documentation tree generated from this repository.

Usage: python3 website/build.py [--out DIR] [--check | --no-check]

Writes plain files (HTML, CSS, the mascot, two small JS files for the search) to DIR (default target/website, which
git ignores), then checks the result: every page has a title, every internal link and anchor resolves, every image
has alt text, nothing is loaded from another site, and every file that is not a page has a content-hashed name.
Python standard library only; no network. See website/README.md.
"""

import hashlib
import html
import os
import posixpath
import re
import shutil
import sys
from html.parser import HTMLParser
from urllib.parse import unquote, urlsplit

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
GITHUB = "https://github.com/duskglow/libniji"
SITE_NAME = "libniji"

# The Markdown sources the documentation tree renders, by repository path: the top-level files, then whole
# directories. handoff/ (working notes), results/ (raw measurements) and records/ (the decision records' data, shown
# through the generated views under plan/07-decisions) are not rendered; links into them go to GitHub.
TOP_FILES = ["README.md", "CONTRIBUTING.md", "SECURITY.md", "AI_POLICY.md", "CODE_OF_CONDUCT.md",
             "glibc-functional-spec.md", "implementation-plan.md"]
TREES = ["docs", "spec", "plan", "benchmarks", "validation", "conformance", "tools", "crates"]
SKIP_DIRS = {"target", ".git", "build", "__pycache__", "node_modules"}

# The clean-room filter: a source that carries one of these is not rendered (the build reports it). The repository's
# own checks keep such text out of the tree; this is the site's own guard on top of them.
CLEAN_ROOM_MARKERS = ["This file is part of the GNU C Library", "The GNU C Library is free software"]

# The navigation: (label, output path of the section's index page).
SECTIONS = [("Home", "index.html"), ("Docs", "docs/index.html"), ("Specification", "spec/index.html"),
            ("Decisions", "plan/07-decisions/index.html"), ("Release notes", "docs/RELEASE-NOTES.html"),
            ("Project", "project.html"), ("Search", "search.html")]

# The documents the Docs index puts first, with one line each (new text).
DOCS_START = [
    ("docs/architecture.md", "How the pieces fit together."),
    ("docs/differences-from-glibc.md", "Every deliberate difference from glibc, with its reason."),
    ("docs/compat-flags.md", "The options that restore glibc's behaviour where libniji differs."),
    ("docs/tunables.md", "Run-time tunables."),
    ("docs/testing.md", "How libniji is tested."),
    ("docs/clean-room.md", "The clean-room rules and the record of how they were kept."),
    ("docs/PRINCIPLES.md", "The design principles and why."),
    ("docs/toolchain.md", "Build parameters and commands."),
    ("docs/install-packages.md", "The Debian packages: installing, building programs, the system flavour."),
    ("docs/interfaces.md", "The ways a program can use libniji."),
    ("docs/RELEASE-NOTES.md", "What changed in each snapshot, and the known limitations."),
]


# --------------------------------------------------------------------------------------------------------------
# Markdown to HTML (the subset the repository uses: ATX and setext headings, paragraphs, fenced and indented code,
# block quotes, nested lists, pipe tables, rules; code spans, links, images, autolinks, emphasis, strike-through).
# Raw HTML in a source is shown as text, except <br>.

FENCE = re.compile(r"^( {0,3})(`{3,}|~{3,})\s*([^`\s]*)[^`]*$")
ATX = re.compile(r"^ {0,3}(#{1,6})(?:\s+(.*?))?(?:\s+#+)?\s*$")
HR = re.compile(r"^ {0,3}([-*_])(?:\s*\1){2,}\s*$")
LIST = re.compile(r"^( {0,3})([-*+]|\d{1,9}[.)])( +|$)(.*)$")
TABLE_SEP = re.compile(r"^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$")
SETEXT = re.compile(r"^ {0,3}(=+|-+)\s*$")
REF_DEF = re.compile(r"^ {0,3}\[([^\]]+)\]:\s*<?(\S+?)>?(?:\s+\"[^\"]*\")?\s*$")
ROW_ID = re.compile(r"^(D-[A-Za-z0-9]+\.\d+[a-z]?|COMPAT-\d+)$")


# Every file the site writes that is not a page is named after a hash of its bytes (style.<hash>.css): a changed
# file always gets a new URL, so no cache, whatever its headers, serves an old copy under the new pages.
HASH_LEN = 8
HASHED = re.compile(r"^(.+)\.([0-9a-f]{%d})(\.[A-Za-z0-9]+)$" % HASH_LEN)


def content_hash(data):
    return hashlib.sha256(data).hexdigest()[:HASH_LEN]


def hashed_name(path, data):
    """`path` (posix, relative to the site's root) renamed for content `data`: dir/name.<hash>.ext."""
    stem, ext = posixpath.splitext(path)
    return f"{stem}.{content_hash(data)}{ext}"


def slug(text):
    """A heading's anchor, as GitHub makes it: lower case, punctuation other than '-' and '_' dropped, spaces
    to '-'."""
    s = text.strip().lower()
    s = re.sub(r"[^\w\- ]", "", s)
    return s.replace(" ", "-")


def plain(fragment):
    """The text of an HTML fragment."""
    return html.unescape(re.sub(r"<[^>]+>", "", fragment))


def split_row(line):
    """The cells of a pipe-table row; a '|' inside a code span or escaped as '\\|' does not split."""
    s = line.strip()
    if s.startswith("|"):
        s = s[1:]
    if s.endswith("|") and not s.endswith("\\|"):
        s = s[:-1]
    cells, cur, i, tick = [], [], 0, 0
    while i < len(s):
        c = s[i]
        if c == "\\" and i + 1 < len(s) and s[i + 1] == "|":
            cur.append("|")
            i += 2
            continue
        if c == "`":
            n = len(s[i:]) - len(s[i:].lstrip("`"))
            if tick == 0:
                tick = n
            elif tick == n:
                tick = 0
            cur.append(s[i:i + n])
            i += n
            continue
        if c == "|" and tick == 0:
            cells.append("".join(cur).strip())
            cur = []
        else:
            cur.append(c)
        i += 1
    cells.append("".join(cur).strip())
    return cells


class Page:
    """One page: where it comes from, where it goes, and what rendering found (anchors, headings, links)."""

    def __init__(self, src, out, title=None):
        self.src = src          # repository path ("" for a page of the site's own)
        self.out = out          # output path, relative to the site root
        self.title = title
        self.ids = set()
        self.headings = []      # (level, text, id)
        self.rows = []          # (id, text): table rows that carry a decision or compat id
        self.links = []         # (target page out path or None, fragment, external url)
        self.body = ""


class Renderer:
    """Renders one Markdown source of the repository. Links are left as placeholders (\\x01n\\x01) and resolved
    once every page's anchors are known (Site.resolve_links)."""

    def __init__(self, site, page):
        self.site = site
        self.page = page
        self.refs = {}
        self.ph = []
        self.used = {}

    # ---- blocks
    def render(self, text):
        text = text.replace("\r\n", "\n").replace("\x00", "").replace("\x01", "").replace("\t", "    ")
        text = re.sub(r"<!--.*?-->", "", text, flags=re.S)
        lines = []
        in_fence = None
        for line in text.split("\n"):
            m = FENCE.match(line)
            if in_fence is None and m:
                in_fence = m.group(2)[0]
            elif in_fence is not None and m and m.group(2)[0] == in_fence and not m.group(3):
                in_fence = None
            elif in_fence is None:
                d = REF_DEF.match(line)
                if d:
                    self.refs.setdefault(d.group(1).lower(), d.group(2))
                    continue
            lines.append(line)
        return self.blocks(lines, tight=False)

    def blocks(self, lines, tight):
        out = []
        i, n = 0, len(lines)
        while i < n:
            line = lines[i]
            if not line.strip():
                i += 1
                continue
            m = FENCE.match(line)
            if m:
                indent, fence, lang = len(m.group(1)), m.group(2), m.group(3)
                body = []
                i += 1
                while i < n:
                    c = FENCE.match(lines[i])
                    if c and c.group(2)[0] == fence[0] and len(c.group(2)) >= len(fence) and not c.group(3):
                        i += 1
                        break
                    body.append(lines[i][indent:] if lines[i][:indent].strip() == "" else lines[i])
                    i += 1
                cls = f' class="language-{html.escape(lang, quote=True)}"' if lang else ""
                out.append(f"<pre><code{cls}>{html.escape(chr(10).join(body))}</code></pre>")
                continue
            m = ATX.match(line)
            if m:
                out.append(self.heading(len(m.group(1)), m.group(2) or ""))
                i += 1
                continue
            if HR.match(line):
                out.append("<hr>")
                i += 1
                continue
            if "|" in line and i + 1 < n and TABLE_SEP.match(lines[i + 1]) and "-" in lines[i + 1]:
                i = self.table(lines, i, out)
                continue
            if re.match(r"^ {0,3}>", line):
                quote = []
                while i < n and lines[i].strip() and (re.match(r"^ {0,3}>", lines[i]) or quote):
                    quote.append(re.sub(r"^ {0,3}> ?", "", lines[i]))
                    i += 1
                out.append(f"<blockquote>\n{self.blocks(quote, tight=False)}\n</blockquote>")
                continue
            if LIST.match(line):
                i = self.list(lines, i, out)
                continue
            if line.startswith("    "):
                body = []
                while i < n and (lines[i].startswith("    ") or not lines[i].strip()):
                    body.append(lines[i][4:])
                    i += 1
                while body and not body[-1].strip():
                    body.pop()
                out.append(f"<pre><code>{html.escape(chr(10).join(body))}</code></pre>")
                continue
            para = [line.strip()]
            i += 1
            while i < n and lines[i].strip() and not self.starts_block(lines, i):
                if len(para) >= 1 and SETEXT.match(lines[i]) and lines[i].strip()[0] in "=-":
                    break
                para.append(lines[i].strip() if not lines[i].endswith("  ") else lines[i].strip() + "  ")
                i += 1
            if i < n and SETEXT.match(lines[i]) and lines[i].strip()[0] in "=-" and len(para) == 1:
                out.append(self.heading(1 if lines[i].strip()[0] == "=" else 2, para[0]))
                i += 1
                continue
            text = self.inline("\n".join(para))
            out.append(text if tight else f"<p>{text}</p>")
        return "\n".join(out)

    def starts_block(self, lines, i):
        line = lines[i]
        if FENCE.match(line) or ATX.match(line) or re.match(r"^ {0,3}>", line):
            return True
        if HR.match(line) and not re.match(r"^ {0,3}-+\s*$", line):
            return True
        m = LIST.match(line)
        if m and m.group(4).strip() and (not m.group(2)[0].isdigit() or m.group(2)[:-1] == "1"):
            return True
        return "|" in line and i + 1 < len(lines) and TABLE_SEP.match(lines[i + 1]) is not None and "-" in lines[i + 1]

    def list(self, lines, i, out):
        first = LIST.match(lines[i])
        ordered = first.group(2)[0].isdigit()
        delim = first.group(2)[-1]
        base = len(first.group(1))
        items, loose = [], False
        n = len(lines)
        while i < n:
            m = LIST.match(lines[i])
            if not m or len(m.group(1)) > base + 1 or m.group(2)[0].isdigit() != ordered or m.group(2)[-1] != delim:
                break
            spaces = len(m.group(3))
            content = len(m.group(1)) + len(m.group(2)) + (spaces if 1 <= spaces <= 4 else 1)
            body = [m.group(4) if spaces <= 4 else " " * (spaces - 1) + m.group(4)]
            i += 1
            while i < n:
                line = lines[i]
                if not line.strip():
                    j = i
                    while j < n and not lines[j].strip():
                        j += 1
                    if j < n and len(lines[j]) - len(lines[j].lstrip()) >= content:
                        body.extend([""] * (j - i))
                        i = j
                        continue
                    if j < n and LIST.match(lines[j]) and len(LIST.match(lines[j]).group(1)) <= base + 1:
                        nxt = LIST.match(lines[j])
                        if nxt.group(2)[0].isdigit() == ordered and nxt.group(2)[-1] == delim:
                            loose = True
                    break
                ind = len(line) - len(line.lstrip())
                if ind >= content:
                    body.append(line[content:])
                    i += 1
                    continue
                if LIST.match(line) and ind <= base + 1:
                    break
                if body[-1].strip() and not FENCE.match(line) and not ATX.match(line) and not HR.match(line):
                    body.append(line.strip())  # lazy continuation of the item's paragraph
                    i += 1
                    continue
                break
            if any(not b.strip() for b in body[:-1]) and any(b.strip() for b in body[1:]):
                inner = [k for k, b in enumerate(body) if not b.strip()]
                if inner and inner[0] < len(body) - 1:
                    loose = True
            items.append(body)
            while i < n and not lines[i].strip():
                j = i
                while j < n and not lines[j].strip():
                    j += 1
                nxt = LIST.match(lines[j]) if j < n else None
                if (nxt and len(nxt.group(1)) <= base + 1 and nxt.group(2)[0].isdigit() == ordered
                        and nxt.group(2)[-1] == delim):
                    i = j
                    loose = True
                break
        tag = "ol" if ordered else "ul"
        start = ""
        if ordered:
            num = int(first.group(2)[:-1])
            if num != 1:
                start = f' start="{num}"'
        parts = [f"<{tag}{start}>"]
        for body in items:
            parts.append(f"<li>{self.blocks(body, tight=not loose)}</li>")
        parts.append(f"</{tag}>")
        out.append("\n".join(parts))
        return i

    def table(self, lines, i, out):
        head = split_row(lines[i])
        aligns = []
        for cell in split_row(lines[i + 1]):
            c = cell.strip()
            aligns.append("center" if c.startswith(":") and c.endswith(":") else "right" if c.endswith(":")
                          else "left" if c.startswith(":") else "")
        i += 2
        rows = []
        while i < len(lines) and lines[i].strip() and "|" in lines[i]:
            rows.append(split_row(lines[i]))
            i += 1

        def cell(tag, k, text):
            a = aligns[k] if k < len(aligns) and aligns[k] else ""
            style = f' style="text-align:{a}"' if a else ""
            return f"<{tag}{style}>{self.inline(text)}</{tag}>"

        parts = ['<div class="table-wrap"><table>', "<thead><tr>"]
        parts += [cell("th", k, t) for k, t in enumerate(head)]
        parts.append("</tr></thead><tbody>")
        for r in rows:
            r = (r + [""] * len(head))[:max(len(head), 1)]
            rid = ""
            key = re.sub(r"[`*]", "", r[0]).strip()
            if ROW_ID.match(key) and key not in self.page.ids:
                self.page.ids.add(key)
                rid = f' id="{html.escape(key, quote=True)}"'
                self.page.rows.append((key, plain(self.inline(r[-1]))[:140]))
            parts.append(f"<tr{rid}>" + "".join(cell("td", k, t) for k, t in enumerate(r)) + "</tr>")
        parts.append("</tbody></table></div>")
        out.append("".join(parts))
        return i

    def heading(self, level, text):
        inner = self.inline(text.strip())
        label = plain(self.finish(inner))
        base = slug(label) or "section"
        hid, k = base, self.used.get(base, 0)
        while hid in self.page.ids:
            k += 1
            hid = f"{base}-{k}"
        self.used[base] = k
        self.page.ids.add(hid)
        self.page.headings.append((level, label, hid))
        if level == 1 and self.page.title is None:
            self.page.title = label
        return (f'<h{level} id="{html.escape(hid, quote=True)}">{inner}'
                f' <a class="anchor" href="#{html.escape(hid, quote=True)}" aria-label="Link to this section">#</a>'
                f"</h{level}>")

    # ---- inline
    def hold(self, fragment):
        self.ph.append(fragment)
        return f"\x00{len(self.ph) - 1}\x00"

    def finish(self, s):
        while "\x00" in s:
            s = re.sub(r"\x00(\d+)\x00", lambda m: self.ph[int(m.group(1))], s)
        return s

    def link(self, href, label_html, image=False, alt=""):
        """A link or image to `href` as written in the source; returns HTML with a link placeholder."""
        href = href.strip()
        if image:
            target = self.site.target(self.page, href)
            if target and target[2] and re.search(r"^https?://", target[2]):
                # An image the site would have to load from elsewhere: shown as a link instead.
                return self.link(href, html.escape(alt or href))
            if not target or target[0] is None:
                return html.escape(f"![{alt}]({href})")
        self.page.links.append(self.site.target(self.page, href))
        idx = len(self.page.links) - 1
        ext = self.page.links[idx][2]
        rel = ' rel="noopener"' if ext and ext.startswith("http") else ""
        if image:
            return f'<img src="\x01{idx}\x01" alt="{html.escape(alt, quote=True)}">'
        return f'<a href="\x01{idx}\x01"{rel}>{label_html}</a>'

    def inline(self, text):
        s = text
        # backslash escapes
        s = re.sub(r"\\([\\`*_{}\[\]()#+\-.!|<>~])", lambda m: self.hold(html.escape(m.group(1))), s)
        # code spans
        s = re.sub(r"(?<!`)(`+)(?!`)(.+?)(?<!`)\1(?!`)",
                   lambda m: self.hold("<code>" + html.escape(re.sub(r"^ (.*) $", r"\1", m.group(2).replace("\n", " ")))
                                       + "</code>"), s, flags=re.S)
        # autolinks
        s = re.sub(r"<((?:https?|mailto):[^\s<>]+)>", lambda m: self.hold(self.link(m.group(1), html.escape(m.group(1)))), s)
        # line breaks
        s = re.sub(r"<br\s*/?>", lambda m: self.hold("<br>"), s, flags=re.I)
        s = re.sub(r"  \n", lambda m: self.hold("<br>") + "\n", s)
        # images and links
        link_re = re.compile(r"(!?)\[((?:[^\[\]]|\[[^\[\]]*\])*)\]\(\s*<?([^\s<>()]*(?:\([^\s()]*\)[^\s<>()]*)*)>?"
                             r"(?:\s+\"[^\"]*\")?\s*\)")

        def do_link(m):
            if m.group(1):
                return self.hold(self.link(m.group(3), "", image=True, alt=plain(self.finish(m.group(2)))))
            return self.hold(self.link(m.group(3), self.inline_text(m.group(2))))

        s = link_re.sub(do_link, s)

        def do_ref(m):
            key = (m.group(2) or m.group(1)).lower()
            if key in self.refs:
                return self.hold(self.link(self.refs[key], self.inline_text(m.group(1))))
            return m.group(0)

        s = re.sub(r"(?<!\!)\[([^\[\]]+)\](?:\[([^\[\]]*)\])?(?!\()", do_ref, s)
        # bare URLs
        s = re.sub(r"(?<![\w\"'=/<])(https?://[^\s<>()\x00]*[^\s<>().,;:!?'\"*_\x00])",
                   lambda m: self.hold(self.link(m.group(1), html.escape(m.group(1)))), s)
        s = html.escape(s, quote=False)
        s = self.emphasis(s)
        return self.finish(s)

    def inline_text(self, text):
        """Link text: inline markup, but no nested links (bare URLs stay text)."""
        s = re.sub(r"\\([\\`*_{}\[\]()#+\-.!|<>~])", lambda m: self.hold(html.escape(m.group(1))), text)
        s = re.sub(r"(?<!`)(`+)(?!`)(.+?)(?<!`)\1(?!`)",
                   lambda m: self.hold("<code>" + html.escape(m.group(2).strip()) + "</code>"), s, flags=re.S)
        return self.emphasis(html.escape(s, quote=False))

    @staticmethod
    def emphasis(s):
        s = re.sub(r"\*\*(?=\S)(.+?)(?<=\S)\*\*", r"<strong>\1</strong>", s, flags=re.S)
        s = re.sub(r"(?<!\w)__(?=\S)(.+?)(?<=\S)__(?!\w)", r"<strong>\1</strong>", s, flags=re.S)
        s = re.sub(r"(?<![\*\w])\*(?=[^\s*])(.+?)(?<=[^\s*])\*(?![\*\w])", r"<em>\1</em>", s, flags=re.S)
        s = re.sub(r"(?<![\w_])_(?=[^\s_])(.+?)(?<=[^\s_])_(?![\w_])", r"<em>\1</em>", s, flags=re.S)
        s = re.sub(r"~~(?=\S)(.+?)(?<=\S)~~", r"<del>\1</del>", s, flags=re.S)
        return s


# --------------------------------------------------------------------------------------------------------------
# The site

def is_external(href):
    return re.match(r"^[a-zA-Z][a-zA-Z0-9+.-]*:", href) is not None


class Site:
    def __init__(self, repo, out):
        self.repo = repo
        self.out = out
        self.pages = {}         # out path -> Page
        self.by_src = {}        # repo path -> Page
        self.excluded = []      # (repo path, why)
        self.dropped_anchors = []  # (page out path, href) whose anchor does not exist: linked to the page
        self.assets = {}        # non-page file as named in the tree -> its content-hashed out path

    # ---- the sources
    def sources(self):
        found = [f for f in TOP_FILES if os.path.isfile(os.path.join(self.repo, f))]
        for tree in TREES:
            for dirpath, dirnames, filenames in os.walk(os.path.join(self.repo, tree)):
                dirnames[:] = sorted(d for d in dirnames if d not in SKIP_DIRS and not d.startswith("."))
                for f in sorted(filenames):
                    if f.endswith(".md"):
                        found.append(os.path.relpath(os.path.join(dirpath, f), self.repo).replace(os.sep, "/"))
        return found

    def add(self, page):
        self.pages[page.out] = page
        if page.src:
            self.by_src[page.src] = page

    # ---- links
    def target(self, page, href):
        """Where a source link goes: (target page out path, fragment, None) inside the site, or
        (None, None, url) outside it."""
        if is_external(href):
            return (None, None, href)
        parts = urlsplit(href)
        path, frag = unquote(parts.path), unquote(parts.fragment) if parts.fragment else None
        if not path:
            return (page.out, frag, None)
        if path.startswith("/"):
            repo_path = posixpath.normpath(path.lstrip("/"))
        else:
            repo_path = posixpath.normpath(posixpath.join(posixpath.dirname(page.src or page.out), path))
        if repo_path.startswith("../") or repo_path == "..":
            return (None, None, f"{GITHUB}")
        if repo_path in self.by_src:
            return (self.by_src[repo_path].out, frag, None)
        if repo_path == "LICENSE":
            return ("LICENSE.html", frag, None)
        abs_path = os.path.join(self.repo, repo_path)
        if os.path.isdir(abs_path):
            for name in ("README.md", "index.md"):
                if posixpath.join(repo_path, name) in self.by_src:
                    return (self.by_src[posixpath.join(repo_path, name)].out, frag, None)
            if posixpath.join(repo_path, "index.html") in self.pages:
                return (posixpath.join(repo_path, "index.html"), frag, None)
            return (None, None, f"{GITHUB}/tree/main/{repo_path}")
        if re.search(r"\.(webp|png|svg|jpe?g|gif)$", repo_path) and os.path.isfile(abs_path):
            return (repo_path, None, None)  # copied into the site by build()
        suffix = f"#{parts.fragment}" if parts.fragment else ""
        return (None, None, f"{GITHUB}/blob/main/{repo_path}{suffix}")

    def href(self, page, t):
        target, frag, ext = t
        if ext is not None:
            return ext
        target = self.assets.get(target, target)
        rel = posixpath.relpath(target, posixpath.dirname(page.out) or ".")
        if target == page.out:
            rel = ""
        if frag:
            tp = self.pages.get(target)
            if tp is not None and frag not in tp.ids:
                self.dropped_anchors.append((page.out, f"{target}#{frag}"))
                frag = None
        if frag:
            return f"{rel}#{frag}"
        return rel or posixpath.basename(page.out)

    def resolve_links(self, page):
        page.body = re.sub(r"\x01(\d+)\x01", lambda m: html.escape(self.href(page, page.links[int(m.group(1))]), quote=True),
                           page.body)


def root_rel(page_out):
    depth = page_out.count("/")
    return "../" * depth


def layout(page, body, section, crumbs=(), assets=None):
    """The whole HTML document for a page; `assets` maps a static file name to its hashed name."""
    r = root_rel(page.out)
    assets = assets or {}
    style, mascot = r + assets.get("style.css", "style.css"), r + assets.get("mascot.webp", "mascot.webp")
    nav = []
    for label, target in SECTIONS:
        cur = ' aria-current="page"' if label == section else ""
        nav.append(f'<li><a href="{r}{target}"{cur}>{label}</a></li>')
    crumb_html = ""
    if crumbs:
        items = [f'<a href="{r}{t}">{html.escape(label)}</a>' for label, t in crumbs]
        crumb_html = f'<nav class="crumbs" aria-label="Breadcrumb">{" › ".join(items)}</nav>'
    src = ""
    if page.src:
        src = (f'<p>Generated from <a href="{GITHUB}/blob/main/{html.escape(page.src)}" rel="noopener">'
               f"<code>{html.escape(page.src)}</code></a> in the libniji repository; licensed as that file is "
               f'(the repository\'s licence is <a href="{r}LICENSE.html">LGPL-2.1-or-later</a>).</p>')
    else:
        src = (f'<p>libniji is free software under the <a href="{r}LICENSE.html">GNU Lesser General Public License, '
               f'version 2.1 or later</a>. Source: <a href="{GITHUB}" rel="noopener">github.com/duskglow/libniji</a>.</p>')
    title = page.title or SITE_NAME
    full_title = title if title == SITE_NAME else f"{title} · {SITE_NAME}"
    return f"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{html.escape(full_title)}</title>
<link rel="stylesheet" href="{style}">
<link rel="icon" href="{mascot}" type="image/webp">
</head>
<body>
<a class="skip" href="#main">Skip to content</a>
<header class="site">
<a class="brand" href="{r}index.html"><span class="logo"><img src="{mascot}" alt="" width="2000" height="1116"></span>libniji</a>
<nav aria-label="Site"><ul>{"".join(nav)}</ul></nav>
<form class="search" action="{r}search.html" role="search"><label class="vh" for="q">Search the documentation</label><input id="q" name="q" type="search" placeholder="Search"></form>
</header>
<div class="rainbow" aria-hidden="true"></div>
<main id="main">
{crumb_html}
{body}
</main>
<footer class="site">
{src}
</footer>
</body>
</html>
"""


def section_of(src):
    if src.startswith("plan/07-decisions/"):
        return "Decisions", [("Decisions", "plan/07-decisions/index.html")]
    if src == "docs/RELEASE-NOTES.md" or src.startswith("docs/release-notes.d/"):
        return "Release notes", [("Docs", "docs/index.html")]
    if src.startswith("spec/") or src == "glibc-functional-spec.md":
        return "Specification", [("Specification", "spec/index.html")]
    if src.startswith("docs/"):
        return "Docs", [("Docs", "docs/index.html")]
    return "Project", [("Project", "project.html")]


def page_list(site, srcs, describe=None):
    items = []
    for s in srcs:
        p = site.by_src.get(s)
        if p is None:
            continue
        note = f" <span class=\"note\">{html.escape(describe[s])}</span>" if describe and s in describe else ""
        items.append(f'<li><a href="\x02{p.out}\x02">{html.escape(p.title or s)}</a> <code>{html.escape(s)}</code>{note}</li>')
    return "<ul class=\"pages\">\n" + "\n".join(items) + "\n</ul>"


def grouped(site, srcs):
    groups = {}
    for s in srcs:
        groups.setdefault(posixpath.dirname(s) or ".", []).append(s)
    parts = []
    for d in sorted(groups):
        parts.append(f"<h3 id=\"{html.escape(slug(d) or 'top', quote=True)}\"><code>{html.escape(d)}/</code></h3>")
        parts.append(page_list(site, groups[d]))
    return "\n".join(parts)


def generated_page(site, out, title, body, section, crumbs=()):
    p = Page("", out, title)
    for m in re.finditer(r'id="([^"]+)"', body):
        p.ids.add(html.unescape(m.group(1)))
    for m in re.finditer(r"<h([1-3]) id=\"([^\"]+)\">(.*?)</h\1>", body):
        p.headings.append((int(m.group(1)), plain(m.group(3)), html.unescape(m.group(2))))
    p.body = body
    p.section = section
    p.crumbs = crumbs
    site.add(p)
    return p


def decision_counts(repo):
    counts = {}
    base = os.path.join(repo, "records", "decisions")
    if os.path.isdir(base):
        for series in os.listdir(base):
            d = os.path.join(base, series)
            if os.path.isdir(d):
                counts[series] = sum(1 for f in os.listdir(d) if f.endswith(".toml"))
    return counts


def build_indexes(site):
    srcs = sorted(site.by_src)
    docs = [s for s in srcs if s.startswith("docs/")]
    start = [s for s, _ in DOCS_START]
    pending = [s for s in docs if s.startswith("docs/release-notes.d/")]
    rest = [s for s in docs if s not in start and s not in pending]
    body = ("<h1 id=\"documentation\">Documentation</h1>\n"
            "<p>Everything here is generated from the <code>docs/</code> directory of the libniji repository, so it says "
            "what the repository says today. Start with the first list; the rest is grouped by directory.</p>\n"
            "<h2 id=\"start-here\">Start here</h2>\n" + page_list(site, start, dict(DOCS_START)) +
            "\n<h2 id=\"all-documents\">All documents</h2>\n" + grouped(site, rest) +
            "\n<h2 id=\"pending-release-notes\">Release notes for the next snapshot</h2>\n"
            "<p>Notes written for changes that have landed but are not in a snapshot yet.</p>\n" + page_list(site, pending))
    generated_page(site, "docs/index.html", "Documentation", body, "Docs")

    spec = [s for s in srcs if s.startswith("spec/")]
    body = ("<h1 id=\"specification\">Specification</h1>\n"
            "<p>libniji is written from a functional specification of the glibc 2.39 interface, not from glibc's code. "
            "The specification is the contract; the behaviour notes record what black-box probes of an installed glibc "
            "observed, where the specification needed more detail.</p>\n"
            "<h2 id=\"the-contract\">The contract</h2>\n" + page_list(site, ["glibc-functional-spec.md", "spec/ERRATA.md"]) +
            "\n<p>The ABI data (symbols, versions, layouts) and the probes' recorded outputs are data files; browse them "
            f"in the repository: <a href=\"{GITHUB}/tree/main/spec\" rel=\"noopener\"><code>spec/</code> on GitHub</a>.</p>\n"
            "<h2 id=\"all-documents\">All documents</h2>\n" + grouped(site, [s for s in spec if s != "spec/ERRATA.md"]))
    generated_page(site, "spec/index.html", "Specification", body, "Specification")

    views = [s for s in srcs if s.startswith("plan/07-decisions/")]
    counts = decision_counts(site.repo)
    total = sum(counts.values())
    rows = "".join(f"<tr><td><code>{html.escape(k)}</code></td><td style=\"text-align:right\">{v}</td></tr>"
                   for k, v in sorted(counts.items()))
    body = ("<h1 id=\"decisions\">Decisions</h1>\n"
            "<p>Every design decision is a record in <code>records/decisions/</code> (one TOML file each); the pages "
            "below are the generated views of those records, one per specification section. Each decision row has its "
            "own anchor, so a decision id such as <code>D-4.42</code> can be found with the search.</p>\n"
            "<h2 id=\"views\">Decision views</h2>\n" + page_list(site, views) +
            f"\n<h2 id=\"records\">Records</h2>\n<p>{total} decision records in {len(counts)} series "
            f"(<a href=\"{GITHUB}/tree/main/records/decisions\" rel=\"noopener\"><code>records/decisions/</code> on "
            "GitHub</a>).</p>\n<div class=\"table-wrap\"><table><thead><tr><th>Series</th><th>Records</th></tr></thead>"
            f"<tbody>{rows}</tbody></table></div>")
    generated_page(site, "plan/07-decisions/index.html", "Decisions", body, "Decisions")

    top = ["README.md", "CONTRIBUTING.md", "SECURITY.md", "AI_POLICY.md", "CODE_OF_CONDUCT.md", "implementation-plan.md"]
    plan = [s for s in srcs if s.startswith("plan/") and not s.startswith("plan/07-decisions/")]
    other = [s for s in srcs if s not in top and not s.startswith(("docs/", "spec/", "plan/")) and "/" in s]
    body = ("<h1 id=\"project\">Project</h1>\n"
            "<h2 id=\"working-on-libniji\">Working on libniji</h2>\n" + page_list(site, top) +
            "\n<ul class=\"pages\"><li><a href=\"LICENSE.html\">The licence</a> <code>LICENSE</code></li></ul>\n"
            "<h2 id=\"plan\">The plan</h2>\n<p>Ground rules, architecture, the phases and the reviews.</p>\n" +
            grouped(site, plan) + "\n<h2 id=\"more\">Benchmarks, validation and tools</h2>\n" + grouped(site, other))
    generated_page(site, "project.html", "Project", body, "Project")


def static_refs(body):
    """A hand-written page's references to the static files (src="mascot.webp") as root-path placeholders, which
    build() replaces with the files' hashed names relative to the page."""
    names = set(os.listdir(os.path.join(HERE, "static"))) | {"search-index.js"}
    return re.sub(r'\b(src|href)="([^"]+)"',
                  lambda m: f'{m.group(1)}="\x02{m.group(2)}\x02"' if m.group(2) in names else m.group(0), body)


def front_page(site):
    with open(os.path.join(HERE, "pages", "home.html"), encoding="utf-8") as f:
        body = f.read()
    body = static_refs(re.sub(r"<!--.*?-->", "", body, flags=re.S).strip())
    p = generated_page(site, "index.html", SITE_NAME, body, "Home")
    p.title = SITE_NAME
    with open(os.path.join(HERE, "pages", "search.html"), encoding="utf-8") as f:
        body = static_refs(re.sub(r"<!--.*?-->", "", f.read(), flags=re.S).strip())
    generated_page(site, "search.html", "Search", body, "Search")
    with open(os.path.join(site.repo, "LICENSE"), encoding="utf-8") as f:
        lic = f.read()
    generated_page(site, "LICENSE.html", "Licence", "<h1 id=\"licence\">Licence</h1>\n<pre class=\"licence\">"
                   + html.escape(lic) + "</pre>", "Project", [("Project", "project.html")])
    site.pages["LICENSE.html"].src = "LICENSE"


def search_index(site):
    """search-index.js: per page its title, path and headings, and the decision and compat ids of its tables.
    A script (not JSON) so the search works from file:// too."""
    def js(s):
        return '"' + s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", " ").replace("<", "\\u003c") + '"'
    entries = []
    for out in sorted(site.pages):
        p = site.pages[out]
        if out == "search.html":
            continue
        heads = ",".join(f"[{js(t)},{js(i)}]" for lvl, t, i in p.headings if lvl <= 3)
        rows = ",".join(f"[{js(i + ' ' + t)},{js(i)}]" for i, t in p.rows)
        entries.append(f"[{js(p.title or out)},{js(out)},[{heads}],[{rows}]]")
    return "window.NIJI_SEARCH=[\n" + ",\n".join(entries) + "\n];\n"


def build(repo, out):
    site = Site(repo, out)
    for src in site.sources():
        with open(os.path.join(repo, src), encoding="utf-8", errors="replace") as f:
            text = f.read()
        marker = next((m for m in CLEAN_ROOM_MARKERS if m in text), None)
        if marker:
            site.excluded.append((src, f"carries {marker!r}"))
            continue
        site.add(Page(src, src[:-3] + ".html"))
    for p in list(site.by_src.values()):
        with open(os.path.join(repo, p.src), encoding="utf-8", errors="replace") as f:
            text = f.read()
        p.body = Renderer(site, p).render(text)
        if p.title is None:
            p.title = p.headings[0][1] if p.headings else posixpath.basename(p.src)
        p.section, p.crumbs = section_of(p.src)
    front_page(site)
    build_indexes(site)

    # The files that are not pages, by the name the tree gives them: the static ones, the search index and the
    # repository images a page shows. Each is written only under its content-hashed name, which every page uses.
    files = {}
    for name in sorted(os.listdir(os.path.join(HERE, "static"))):
        with open(os.path.join(HERE, "static", name), "rb") as f:
            files[name] = f.read()
    files["search-index.js"] = search_index(site).encode("utf-8")
    for p in site.pages.values():
        for t in p.links:
            if t[0] and not t[0].endswith(".html") and t[0] not in files:
                with open(os.path.join(repo, t[0]), "rb") as f:
                    files[t[0]] = f.read()
    site.assets = {name: hashed_name(name, data) for name, data in files.items()}

    if os.path.isdir(out):
        shutil.rmtree(out)
    os.makedirs(out)
    for p in site.pages.values():
        site.resolve_links(p)
        body = re.sub(r"\x02([^\x02]+)\x02", lambda m: posixpath.relpath(site.assets.get(m.group(1), m.group(1)),
                                                                          posixpath.dirname(p.out) or "."), p.body)
        crumbs = p.crumbs if p.out not in [t for _, t in p.crumbs] else ()
        doc = layout(p, body, p.section, crumbs, site.assets)
        dest = os.path.join(out, p.out)
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        with open(dest, "w", encoding="utf-8") as f:
            f.write(doc)
    for name in sorted(files):
        dest = os.path.join(out, site.assets[name])
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        with open(dest, "wb") as f:
            f.write(files[name])
    return site


# --------------------------------------------------------------------------------------------------------------
# The check

class _Scan(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.ids, self.refs, self.title, self.in_title, self.imgs_without_alt = set(), [], "", False, 0

    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        if "id" in a:
            self.ids.add(a["id"])
        if tag == "title":
            self.in_title = True
        for key in ("href", "src"):
            if key in a and a[key] is not None:
                self.refs.append((tag, a[key]))
        if tag == "img" and not a.get("alt") and a.get("alt") != "":
            self.imgs_without_alt += 1
        if tag == "form" and a.get("action"):
            self.refs.append((tag, a["action"]))

    def handle_endtag(self, tag):
        if tag == "title":
            self.in_title = False

    def handle_data(self, data):
        if self.in_title:
            self.title += data


def check_site(out):
    """Check a built site. Returns (pages, internal links checked, errors)."""
    scans = {}
    for dirpath, _, files in os.walk(out):
        for f in files:
            if f.endswith(".html"):
                path = os.path.join(dirpath, f)
                s = _Scan()
                with open(path, encoding="utf-8") as fh:
                    s.feed(fh.read())
                scans[os.path.relpath(path, out).replace(os.sep, "/")] = s
    errors, checked = [], 0
    for page, s in sorted(scans.items()):
        if not s.title.strip():
            errors.append(f"{page}: no title")
        if s.imgs_without_alt:
            errors.append(f"{page}: {s.imgs_without_alt} image(s) without alt text")
        for tag, ref in s.refs:
            parts = urlsplit(ref)
            if parts.scheme or ref.startswith("//"):
                if tag in ("img", "script", "link") and parts.scheme in ("http", "https", ""):
                    errors.append(f"{page}: loads {ref} from another site")
                continue
            if ref.startswith("/"):
                errors.append(f"{page}: absolute link {ref} (links must be relative)")
                continue
            checked += 1
            target = posixpath.normpath(posixpath.join(posixpath.dirname(page), unquote(parts.path))) if parts.path else page
            hashed = HASHED.match(posixpath.basename(target))
            if not target.endswith(".html") and not hashed:
                errors.append(f"{page}: {ref} is not a content-hashed name (a cache may serve an old copy)")
                continue
            if target.startswith("../") or not os.path.isfile(os.path.join(out, target)):
                errors.append(f"{page}: link {ref} does not resolve")
                continue
            if hashed and not target.endswith(".html"):
                with open(os.path.join(out, target), "rb") as fh:
                    if content_hash(fh.read()) != hashed.group(2):
                        errors.append(f"{page}: {ref}: the hash in its name is not that of its contents")
            if parts.fragment and target.endswith(".html"):
                frag = unquote(parts.fragment)
                if frag not in scans[target].ids:
                    errors.append(f"{page}: link {ref}: no anchor {frag!r} in {target}")
    return len(scans), checked, errors


def tree_size(out):
    total, files = 0, 0
    for dirpath, _, fs in os.walk(out):
        for f in fs:
            total += os.path.getsize(os.path.join(dirpath, f))
            files += 1
    return total, files


def main(argv):
    out = os.path.join(REPO, "target", "website")
    check = True
    args = list(argv)
    while args:
        a = args.pop(0)
        if a == "--out" and args:
            out = os.path.abspath(args.pop(0))
        elif a.startswith("--out=") and len(a) > 6:
            out = os.path.abspath(a[6:])
        elif a == "--check":
            check = True
        elif a == "--no-check":
            check = False
        else:
            print(__doc__.strip(), file=sys.stderr)
            return 2
    site = build(REPO, out)
    size, files = tree_size(out)
    print(f"website: {len(site.pages)} pages, {files} files, {size} bytes ({size / 1048576:.1f} MiB) in {out}")
    for src, why in site.excluded:
        print(f"website: left out {src} ({why})")
    if site.dropped_anchors:
        print(f"website: {len(site.dropped_anchors)} source links name an anchor their target lacks; they link to the page")
        for page, href in site.dropped_anchors[:20]:
            print(f"website:   {page}: {href}")
    if not check:
        return 0
    pages, checked, errors = check_site(out)
    for e in errors[:50]:
        print(f"website: CHECK {e}")
    print(f"website: check: {pages} pages, {checked} internal links and anchors checked, {len(errors)} errors")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
