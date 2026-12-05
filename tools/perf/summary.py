#!/usr/bin/env python3
"""The benchmark's results summed up: per run, the median over its repeats
(and lowest to highest). With two labels: before against after.

    tools/perf/summary.py <label> [<label>]
"""
import os, re, statistics, sys
from pathlib import Path

HOME = Path(os.environ.get("PERF_RESULTS", Path(os.environ.get("PERF_HOME", Path.home() / "Projects/platypus-perf")) / "results"))
KEYS = ["fps", "avg", "p50", "p99", "max", "over8.3", "over16.7", "tick avg", "cells avg", "other p50", "save first", "save max", "way n", "way max", "win avg", "win max", "win >8.3", "gone at", "load"]


def read(label):
    runs = {}
    for f in sorted((HOME / label).glob("*.txt")):
        if f.name.startswith("built-from"):
            continue
        reps = {}
        for line in f.read_text().splitlines():
            i, kind, rest = line.split(" ", 2)
            r = reps.setdefault(i, {})
            if kind == "SURVEY":
                for k, pat in [("fps", r"fps=([\d.]+)"), ("avg", r" avg=([\d.]+)"), ("p50", r" p50=([\d.]+)"), ("p99", r" p99=([\d.]+)"), ("max", r" max=([\d.]+)"), ("over8.3", r"over8.3=([\d.]+)"), ("over16.7", r"over16.7=(\d+)"), ("tick avg", r"tick avg=([\d.]+)"), ("cells avg", r"cells avg=([\d.]+)"), ("other p50", r"other p50=([\d.]+)")]:
                    m = re.search(pat, rest)
                    if m:
                        r[k] = float(m.group(1))
            elif kind == "SAVE":
                ms = float(re.search(r"\(([\d.]+) ms in the frame", rest).group(1))
                r.setdefault("save first", ms)
                r["save max"] = max(ms, r.get("save max", 0))
            elif kind == "WAY":
                n, worst = rest.split()
                r["way n"], r["way max"] = float(n), float(worst)
            elif kind == "SURVEY-WINDOW":
                for k, pat in [("win avg", r" avg=([\d.]+)"), ("win max", r" max=([\d.]+)"), ("win >8.3", r"over8.3=(\d+)")]:
                    r[k] = float(re.search(pat, rest).group(1))
            elif kind == "GONE":
                r["gone at"] = float(rest)
            elif kind == "LOAD":
                r["load"] = float(rest)
            elif kind == "SURVEY-HITCH":
                r["hitch"] = rest
        runs[f.stem] = list(reps.values())
    return runs


def stat(reps, k):
    v = [r[k] for r in reps if k in r]
    return (statistics.median(v), min(v), max(v)) if v else None


def main():
    labels = sys.argv[1:]
    if not labels:
        sys.exit(__doc__)
    data = [read(l) for l in labels]
    for run in data[0]:
        print(f"\n{run}  ({len(data[0][run])} repeats; median [low … high])")
        for k in KEYS:
            cols = [stat(d.get(run, []), k) for d in data]
            if cols[0] is None:
                continue
            text = "   ".join(f"{c[0]:8.2f} [{c[1]:.2f} … {c[2]:.2f}]" if c else "       -" for c in cols)
            if len(cols) == 2 and cols[1]:
                text += f"   {cols[1][0] - cols[0][0]:+.2f}"
            print(f"  {k:<11}{text}")


main()
