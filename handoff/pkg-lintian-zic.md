# PKG-LINTIAN-ZIC

Branch task/pkg-lintian-zic. Done: zic.8/zdump.8 (tools/deb/, gzip rows in manifest for libc-bin); libc6.lintian-overrides gains 8 lacks-unversioned-link-to-shared-library overrides (libc.so, libm.so linker scripts in libc6-dev; others have no dev link), each with a reason.
Lintian (pedantic, system debs, keke ~/work/PKG-LINTIAN-ZIC/{after,final}/lintian.txt): that tag 8 -> 0; no new tags. Other pedantic tags remain (no-manual-page for other tools, changelog lines, shared-library-lacks-prerequisites): not in scope, candidates for follow-ups.
Gate pkg-lintian-zic-gate green (802 passed). No plants: no code changed.
Next: none.
