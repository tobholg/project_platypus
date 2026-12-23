#!/usr/bin/env python3
"""Reads PLATYPUS_GAITLOG files (crates/game/src/scenario/gait.rs): how
smoothly a legged creature moves, as it's drawn. A row a file:

steps  steps a second, each leg, while it's going
slide  how far a foot that's down slides (cells a second)
pops   knees jumping over 10 cells in a frame against the body (a second)
sets   legs lifting in the same frame as another (share of steps)
shake  the body's jolts in the world (thousands of cells/s/s): the middling
       one, and the worst in ten (on its feet, a
       blow's hit-stop left out)
flick  its turned frame going there and back within 0.3 s (a second)
"""
import sys
from itertools import permutations
from math import hypot

def rows(path):
    by = {}
    for line in open(path):
        p = line.split()
        if len(p) < 12 or (len(p) - 12) % 5:
            continue
        by.setdefault(p[1], []).append([float(x) for x in p])
    return by.values()

def legs(a, b):
    """Its legs in one frame and the next. Turning round, two may trade feet
    (nothing moves as it's drawn): then each side's four are matched by where
    they're drawn."""
    of = lambda r: [r[k : k + 5] for k in range(12, len(r), 5)]
    old, new = of(a), of(b)
    far = lambda p, q: hypot(p[2] - q[2], p[3] - q[3]) + hypot(p[0] - q[0], p[1] - q[1])
    if a[11] or len(old) != 8 or sum(far(p, q) > 25 for p, q in zip(old, new)) < 2:
        return list(zip(old, new))
    out = []
    for k in (0, 4):
        best = min(permutations(range(4)), key=lambda o: sum(far(old[k + i], new[k + j]) for i, j in enumerate(o)))
        out += [(old[k + i], new[k + j]) for i, j in enumerate(best)]
    return out

def read(path):
    s = dict(time=0, going=0, steps=0, together=0, slid=0, downs=0, pops=0, acc=[], flick=0, legs=8)
    for r in rows(path):
        turns, before = [], None
        for a, b in zip(r, r[1:]):
            dt = b[0] - a[0]
            if not 0.004 < dt < 0.06 or len(a) != len(b) or a[11] != b[11]:
                before = None
                continue
            s["time"] += dt
            going = hypot(b[4], b[5]) > 20
            s["going"] += dt * going
            n = s["legs"] = (len(b) - 12) // 5
            lifts = 0
            for ka, kb in legs(a, b):
                if ka[4] and not kb[4]:
                    lifts += 1
                if ka[4] and kb[4]:
                    s["slid"] += hypot(kb[2] - ka[2], kb[3] - ka[3])
                    s["downs"] += dt
                if hypot(kb[0] - b[7] - ka[0] + a[7], kb[1] - b[8] - ka[1] + a[8]) > 10:
                    s["pops"] += 1
            if going:
                s["steps"] += lifts
                s["together"] += lifts if lifts > 1 else 0
            v = ((b[7] - a[7]) / dt, (b[8] - a[8]) / dt)
            if before and going and a[6] and b[6]:
                s["acc"].append(hypot(v[0] - before[0], v[1] - before[1]) / dt)
            before = v
            if a[9] != b[9] and a[10] == b[10]:
                turns = [t for t in turns if b[0] - t[0] < 0.3]
                s["flick"] += any(t[1] == b[9] for t in turns)
                turns.append((b[0], a[9]))
    return s

def jolt(acc, share):
    return sorted(acc)[int(len(acc) * share)] / 1000 if acc else 0

if __name__ == "__main__":
    print(f"{'':28}{'secs':>6}{'going':>6}{'steps':>7}{'slide':>7}{'pops':>7}{'sets':>6}{'shake':>13}{'flick':>7}")
for path in sys.argv[1:] if __name__ == "__main__" else []:
    s = read(path)
    t, go = max(s["time"], 0.01), max(s["going"], 0.01)
    print(f"{path.split('/')[-1][:27]:28}{t:6.1f}{go:6.1f}{s['steps'] / go / s['legs']:7.2f}{s['slid'] / max(s['downs'], 0.01):7.1f}{s['pops'] / t:7.2f}"
          f"{s['together'] / max(s['steps'], 1):6.0%}{jolt(s['acc'], 0.5):6.2f}/{jolt(s['acc'], 0.9):6.2f}{s['flick'] / t:7.2f}")
