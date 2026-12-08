# TIME-TZ-FOLLOWUPS (spin-up #11, #110, #115)

Branch `task/time-tz-followups`, based on `origin/next` d5ddf0e4d. Role shiki:~/w/sh2.
Jobs: `time-tz-followups-gate` (direct tier), `time-tz-followups-plants` (`handoff/TIME-TZ-FOLLOWUPS-plants.txt`).

## Per item: probe (glibc 2.39 programs, black-box), libniji before, after

| Item | Reference | libniji before | Now |
|---|---|---|---|
| #11 strptime `%Ey` | NULL on every input in `C`/`C.UTF-8` (`"24"` too), not only invalid dates | reads as `%y` (D-23.7, POSIX) | kept; behaviour row + COMPAT-47 (registered) |
| #110 zic, a directory symlink below `-d` | writes through it | refuses (D-31.18) | kept; utilities row, no compat flag (security-relevant, compat-flags.md rule) |
| #110 zic, a file symlink at the name | replaced by the file, victim untouched | same | already matches |
| #110 zic `-t /abs/path` | link made at the path (dirs made; symlink to `<-d>/<zone>` across file systems) | made below `-d` | fixed (zic.c `make_link`), test `zic_makes_the_t_link_where_its_path_says` |
| #110 zic `-t rel/path` | below `-d` | below `-d` | already matches (tested) |
| #110 zic `-v` | extra warnings (on tzdata.zi: 708 `"Su" is ambiguous in pre-2017c zic`, 33 `rule goes past start/end of month`, `file name '...' contains byte '.'`, `pre-2013 clients may mishandle distant timestamps`) | accepted, prints nothing | NOT DONE: next step below |
| #115 EET/WET type 0 indicators | std/UT = first rule's (1/1); only these two zones, fat only | 0/0 | KNOWN_FAT with reason; corpus now compares type 0's indicators |
| #115 zdump warnings | once per run (plain; per zone with -v), first shown abbreviation: <3 (empty not checked), >6, chars outside [A-Za-z0-9+-] | <3 only, empty included, once per abbreviation per zone | fixed (zdump.c `check_abbr`), tz_tools test extended |

Type 0 indicator model probed (sources in scratch): a zone starting on rules takes the first transition's rule
time suffix (wall 0/0, `s` 1/0, `u` 1/1); a zone starting with a plain line keeps 0/0. Slim output: no difference.

## Decisions in force
D-31.18 unchanged (no symlink followed below `-d`); D-23.7 unchanged. COMPAT-48 was reserved and is unused.

## Next step
zic `-v`: implement the warnings tzdata.zi triggers (messages above; byte rule seen: digits and `+` reported,
`-` not), then the other zic(8) `-v` items with a probe each; compare stderr of `zic -v` on tzdata.zi.

## Plants
`handoff/TIME-TZ-FOLLOWUPS-plants.txt`: 6 plants, run as two jobs (plants-5: the five code plants; plants-6: the KNOWN_FAT plant alone). Run in a shared copy after a C-code plant, the corpus test skips: the reset leaves `target/niji-test/libc-by-path.so` missing and `cargo xtask so` does not relink it (SKIPPED line, plants-4).
