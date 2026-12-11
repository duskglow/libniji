"""Medians of run_counts.sh's counts: one markdown row per count.c row (argv[1]: the work directory)."""
import pathlib
import statistics
import sys

w = pathlib.Path(sys.argv[1])
builds = ["ref-dyn", "ref-static", "niji-head", "niji-proto"]
rows: dict[str, dict[str, list[float]]] = {}
order: list[str] = []
for b in builds:
    for r in (1, 2, 3):
        for line in (w / f"counts.{b}.{r}").read_text().splitlines():
            name, v = line.split("\t")
            if name not in order:
                order.append(name)
            rows.setdefault(name, {}).setdefault(b, []).append(float(v))
print("| row | reference dyn | reference static | libniji head | libniji prototype | prototype - head | prototype / ref dyn | max spread |")
print("|---|---|---|---|---|---|---|---|")
for name in order:
    m = {b: statistics.median(rows[name][b]) for b in builds}
    spread = max(max(v) - min(v) for v in rows[name].values())
    ratio = m["niji-proto"] / m["ref-dyn"] if m["ref-dyn"] else float("nan")
    print(f"| {name} | {m['ref-dyn']:.1f} | {m['ref-static']:.1f} | {m['niji-head']:.1f} | {m['niji-proto']:.1f} "
          f"| {m['niji-proto'] - m['niji-head']:+.1f} | {ratio:.2f}x | {spread:.1f} |")
