# PLANTS-TREND-1213: why story plants jobs [no products] went from 3.9 to 5.5 min

Branch `task/plants-trend-1213`. Findings only: no code changed, so no gate or plants jobs.
Data: the ops.db jobs table (kind named, plants_kind no-products, recent window
2026-12-12T18:20 to 12-13T18:20, baseline the 7 days before it) and the xtask plants logs in
~/logs on keke, mei, shiki and kanon (all 111 logs were still there).

## Cause: host mix. Plants did not get slower on any host.

The table has n=27 recent and n=84 baseline jobs now; the alert counted 25 and 77 before
some plants_kind values were recorded.

| host  | baseline n | baseline median | recent n | recent median |
|-------|-----------:|----------------:|---------:|--------------:|
| keke  | 31 (37%)   | 8.1 min         | 16 (59%) | 6.0 min       |
| mei   | 22         | 1.2 min         | 9        | 1.5 min       |
| shiki | 27 (32%)   | 2.3 min         | 2 (7%)   | 0.7 min       |
| kanon | 4          | 1.3 min         | 0        | -             |
| all   | 84         | 3.4 min         | 27       | 5.2 min       |

* I reweighted the baseline jobs to the recent host mix (keke 16, mei 9, shiki 2). Their median
  is **5.5 min**, the same as the alert's recent median. The mix shift alone accounts for all of
  the +41%.
* The jobs did not grow. Plants per job: median 5 in the baseline, 4 in the recent window.
* The jobs were working, not waiting. CPU/wall was 3.0 in the baseline and 2.7 recently.
* The cost per plant is set by the host. Median seconds per plant (plants that built something):

  | crate         | keke | mei | shiki | kanon |
  |---------------|-----:|----:|------:|------:|
  | xtask         |   88 |  12 |    24 |     9 |
  | niji-boundary |   87 |  16 |    12 |    26 |
  | niji          |  119 |  15 |    36 |     - |

  Same plants on two hosts: gate-affected-order (xtask, 6 plants) took 75 to 87 s per plant
  and 24 CPU-min on keke. gate-affected-order-2 took 19 to 22 s per plant and 4 CPU-min on
  mei. keke does about 7x the CPU work per build.
* Why keke costs more: keke's `~/.cargo/config.toml` has `[build] incremental = false`
  (BUILD-IN-RAM, owner 10-21, so that gate targets in the RAM tmpfs do not grow about 1.6 GB per
  edit). mei, shiki and kanon have incremental builds on. A plant edits one file and rebuilds
  its crate, so without incremental builds keke recompiles the whole crate for every plant.
  keke's cores are also slower (EPYC 7551 against mei's Xeon 8151 at 3.4 GHz). I did not
  separate how much of the 4 to 7x comes from each, because I ran no builds on keke (my build
  role is shiki).
* Why the mix moved: in infra #27 (12-12 22:19, SLOTS-PIN-SPREAD batch), shiki threads went
  from 12 to 6 (N 4) and keke N went from 8 to 10. Shiki ran 2 plants jobs in the recent window,
  against 27 in the baseline. keke's share of all named jobs went from 42% to 50%.
* Ruled out:
  * Pinning itself: keke per-plant times before and after 22:19 are 75 to 87 s and 75 to 124 s,
    and shiki's are 13 to 14 s both times.
  * PLANTS-BUILD-WHAT-IS-READ-4: it landed 12-13, and the 12-13 daily median is 1.5 min, the
    lowest of the window.
  * The story mix: plants per job fell, and the crate mix is mostly xtask in both windows.

## Proposed stories (need a ruling; not done here)
1. **PLANTS-KEKE-INCREMENTAL** (recommended): run xtask plants with `CARGO_INCREMENTAL=1` in
   the plants copies only. Those warm copies sit in /dev/shm/claude/plants-warm, and a plant
   rebuilds one crate repeatedly, which is the case incremental builds are for. Measure on keke:
   seconds per plant for one xtask plants file with it on and off, and the peak size of
   /dev/shm (39 GB tmpfs on keke). Expected: close to mei/shiki per-plant times. This changes
   the 10-21 BUILD-IN-RAM owner ruling for plants copies, so it needs the owner's yes.
2. Fallback, placement: prefer mei/shiki for plants jobs when a slot is free, or place by
   expected cost per plant.
3. Tooling, systemic: the plants trend series compares medians across hosts whose costs per
   plant differ by 4 to 7x, so a shift in placement looks like a regression. The fix is to
   normalise per host (median ratio to the host's own baseline) or to print the alert's host
   mix and its mix-adjusted median next to it. Without that, this alert will fire again every
   time the placement moves.

The trend anchor does not need to move. The alert can close as a mix shift once (1) or (2) is
decided.

## What not to redo
The scripts and data are in /home/claude/w/.scratch/PLANTS-TREND-1213/ (np.tsv, scan.tsv,
split.py, mix.py, logscan.sh). Logs are cleaned off the hosts within days; scan.tsv keeps the
fields that matter.
