# STATIC-ARCHIVE-NODEBUG handoff

Branch task/static-archive-nodebug. Finding: debian/ (tools/deb/build.sh strip_rows, `archive` rows) already strips
libc.a in the packages; only target/niji/libc.a (build tree, kit) carried the DWARF. Change: xtask/src/so.rs
`strip_archive_debug` runs after the utilities are linked (libc.so.6 and utilities are linked from the unstripped
archive, so their debug info is untouched), before the layout contracts; fails the build if a `.debug_*` section is left.
Not done: an unstripped archive in libc6-dbg (packages never shipped debug in libc.a; no demand shown).
Plants: handoff/static-archive-nodebug.plants.
