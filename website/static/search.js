// SPDX-License-Identifier: LGPL-2.1-or-later
// The site's search: matches every word of the query against page titles, headings and decision ids from
// search-index.js (window.NIJI_SEARCH: [title, path, [[heading, anchor]...], [[id text, anchor]...]] per page).
(function () {
  "use strict";
  var index = window.NIJI_SEARCH || [];
  var params = new URLSearchParams(window.location.search);
  var query = (params.get("q") || "").trim();
  var input = document.getElementById("q2");
  var status = document.getElementById("search-status");
  var list = document.getElementById("search-results");
  if (!input || !status || !list) return;
  input.value = query;
  if (!query) { status.textContent = "Type a word or two above."; return; }
  var words = query.toLowerCase().split(/\s+/).filter(Boolean);
  function score(text) {
    var t = text.toLowerCase(), s = 0;
    for (var i = 0; i < words.length; i++) {
      var k = t.indexOf(words[i]);
      if (k < 0) return 0;
      s += (k === 0 ? 3 : 1);
    }
    return s;
  }
  var hits = [];
  index.forEach(function (p) {
    var title = p[0], path = p[1];
    var s = score(title + " " + path);
    if (s) hits.push({ s: s + 10, text: title, where: path, href: path });
    [p[2], p[3]].forEach(function (group, g) {
      group.forEach(function (h) {
        var hs = score(h[0]);
        if (hs) hits.push({ s: hs + (g ? 6 : 0), text: h[0], where: title, href: path + "#" + encodeURIComponent(h[1]) });
      });
    });
  });
  hits.sort(function (a, b) { return b.s - a.s || a.text.length - b.text.length; });
  var shown = hits.slice(0, 100);
  status.textContent = hits.length ? (hits.length + " result" + (hits.length === 1 ? "" : "s") +
    (hits.length > shown.length ? ", the first " + shown.length + " shown" : "") + ".") : "No results.";
  shown.forEach(function (h) {
    var li = document.createElement("li");
    var a = document.createElement("a");
    a.href = h.href;
    a.textContent = h.text;
    var small = document.createElement("span");
    small.className = "note";
    small.textContent = " " + h.where;
    li.appendChild(a);
    li.appendChild(small);
    list.appendChild(li);
  });
})();
