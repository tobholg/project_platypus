#!/usr/bin/env python3
"""The bride's tomb, as stations for assets/data/crafting.ron: sealed, open
(her bones in it), burnt out.

    tools/tomb_art.py            the three of them, as RON
    tools/tomb_art.py out.png    a picture to look at

A tomb in a wall's shape: a carved chest, an arched niche over it, a slab
across the niche. Lit from its upper left.
"""
import math
import sys

W, H = 66, 46
# The niche: its middle, half its width, its foot, where its arch springs.
CX, HALF, FOOT, SPRING = 33, 25, 30, 17
PAL = {
    'o': (19, 17, 26), 'a': (38, 36, 48), 'b': (58, 56, 68), 'c': (82, 80, 90), 'd': (108, 106, 112), 'e': (138, 135, 136), 'f': (170, 165, 158),
    'm': (52, 64, 50), 'M': (76, 90, 62),
    'n': (11, 9, 16), 'N': (21, 18, 28), 'q': (32, 27, 38),
    'k': (92, 80, 72), 'l': (146, 130, 110), 'p': (196, 181, 152), 'P': (229, 219, 193),
    'g': (74, 80, 102), 'G': (112, 120, 142), 'h': (154, 162, 176), 'i': (192, 197, 202),
    'r': (92, 26, 38), 'R': (140, 44, 54),
    's': (28, 22, 24), 't': (62, 56, 58), 'u': (96, 90, 90), 'U': (134, 127, 124),
    'w': (214, 84, 30), 'x': (255, 176, 74),
}
STONE = "oabcdef"


def rnd(x, y, s=0):
    n = (x * 374761393 + y * 668265263 + s * 1442695040888963407) & 0xFFFFFFFF
    n = ((n ^ (n >> 13)) * 1274126177) & 0xFFFFFFFF
    return ((n ^ (n >> 16)) & 0xFFFF) / 65535


def arch(x):
    """The top of the niche over x: a low pointed arch."""
    u = abs(x + 0.5 - CX) / HALF
    return SPRING - 11 * (1 - u ** 1.7) if u < 1 else 99


def inside(x, y):
    return arch(x) <= y < FOOT


def stone(k):
    return STONE[max(1, min(6, int(round(k))))]


def shell():
    g = [['.'] * W for _ in range(H)]
    for y in range(H):
        for x in range(W):
            u = abs(x + 0.5 - CX)
            k = None
            if y >= H - 3:                                  # its plinth
                if u < 33: k = 4.4 if y == H - 3 else 2.4
            elif y >= FOOT + 2:                             # the chest
                if u < 30:
                    k = 3.0 - 0.05 * (x - CX) * 0.6
                    v, bay = y - (FOOT + 2), (x + 0.5 - CX) / 10.0
                    f = abs(bay - round(bay)) * 10
                    if v in (0,): k = 1.8
                    elif 2 <= v <= 9:                       # carved: quatrefoils in panels
                        r = math.hypot(f, v - 5.5)
                        if f > 4.4: k += 0.9 if (x % 2) else -0.6
                        elif r < 3.6: k = 1.5 if abs(f) < 1.1 or abs(v - 5.5) < 1.1 or r < 1.6 else 2.3
                        elif r < 4.4: k += 1.0
            elif y >= FOOT:                                 # the shelf's lip
                if u < 32: k = 5.4 if y == FOOT else 3.2
            elif not inside(x, y):                          # the frame
                top = arch(x) - 6.0 if u < HALF else SPRING - 6
                if u < 30 and y >= SPRING - 2 and u >= HALF:
                    k = 4.2 if int(u - HALF) in (0, 3) else 2.8 # shafts either side
                    if y in (SPRING - 2, SPRING - 1, FOOT - 2, FOOT - 1): k = 4.8 if y % 2 else 3.4
                elif u < HALF + 5 and y >= top and y < SPRING + 1:
                    far = arch(x) - y if u < HALF else (u - HALF)
                    k = {0: 1.6, 1: 4.6, 2: 3.4, 3: 2.4, 4: 4.4, 5: 5.4}.get(int(far), 3)
                # A cross-flower on its point.
                if u < 1.2 and 0 <= y < 3: k = 5
                if u < 3 and y == 1: k = 4.6
            if k is not None:
                k += (rnd(x, y) - 0.5) * 0.9 + (0.45 if x < CX else -0.35)
                if rnd(x // 3, y // 2, 5) > 0.93: k -= 0.9
                g[y][x] = stone(k)
                if y > 5 and rnd(x // 2, y // 2, 8) > 0.965 or (y >= H - 4 and rnd(x // 2, 0, 9) > 0.6):
                    g[y][x] = 'm' if rnd(x, y, 3) > 0.4 else 'M'
    return g


def outline(g):
    for y in range(H):
        for x in range(W):
            if g[y][x] == '.' and any(0 <= x + i < W and 0 <= y + j < H and g[y + j][x + i] not in '.o' for i, j in ((1, 0), (-1, 0), (0, 1), (0, -1))):
                g[y][x] = 'o'
    return g


def put(g, x, y, c):
    if 0 <= y < H and 0 <= x < W and c != ' ':
        g[y][x] = c


def sealed():
    g = shell()
    for y in range(H):
        for x in range(W):
            if inside(x, y):
                k = 3.9 + (rnd(x, y, 2) - 0.5) * 0.8 - 0.03 * (x - CX)
                if not inside(x - 1, y) or not inside(x, y - 1): k = 1.4
                g[y][x] = stone(k)
    # Carved on it: her, lying as they lay them, her hands together; words.
    she = [
        "      .eff.                             ",
        "     .effffe..                          ",
        "    .effdffeeee....    ....             ",
        "    .edffffeeffffeeeefffffeeeeee....    ",
        "    .deeeeddefeedeefeeedeeedeeefefee.   ",
        "  .ffffffddeeddeedeeedeeedeeedeeedeed.  ",
    ]
    for j, row in enumerate(she):
        for i, c in enumerate(row):
            put(g, 13 + i, 14 + j, {'.': 'b'}.get(c, c))
    for x in range(14, 53):
        put(g, x, 20, 'b')
    for (y, a, b) in ((23, 18, 48), (26, 22, 44)):
        for x in range(a, b):
            if rnd(x, y, 4) > 0.24:
                put(g, x, y, 'a')
                if rnd(x, y, 6) > 0.45: put(g, x, y + 1, 'b')
    # A crack, from the corner.
    x = 45
    for y in range(9, 21):
        put(g, x, y, 'o')
        x += 1 if rnd(y, 1, 7) > 0.45 else (-1 if rnd(y, 2, 7) > 0.6 else 0)
    return outline(g)


def hollow(g, burnt):
    for y in range(H):
        for x in range(W):
            if inside(x, y):
                deep = min(y - arch(x), 6) / 6
                g[y][x] = 'n' if deep < 0.45 or rnd(x, y, 1) > 0.5 + 0.4 * deep else 'N'
                if not burnt and y > 24 and rnd(x, y, 12) > 0.62: g[y][x] = 'q'
    return g


def slab(g):
    # What's left of the slab, down against the chest.
    for (x0, y0, w, h, lean) in ((41, 33, 15, 11, 0.35), (7, 38, 10, 6, -0.3)):
        for j in range(h):
            for i in range(w):
                x = int(x0 + i + lean * (h - j) * 0.6)
                if rnd(i // 2, j // 2, x0) > 0.9 and (i in (0, 1, w - 1) or j in (0, 1)): continue
                k = 4.4 - 0.08 * i + (rnd(x, y0 + j, 2) - 0.5)
                if j == 0 or i == 0: k = 5.6
                if j == h - 1 or i == w - 1: k = 1.6
                put(g, x, y0 + j, stone(k))
                if j in (4, 7) and 2 < i < w - 3 and rnd(i, j, x0) > 0.3: put(g, x, y0 + j, 'a')


def opened():
    g = hollow(shell(), False)
    # She lies there in her gown, her head to the left, her flowers on her.
    bones = [
        "    rRr                                         ",
        "  rRPPPPr                                       ",
        "  RPPPPPPh                                      ",
        "  PPnnPPPhh      RrR                            ",
        "  PnnPPPpiihh   rRrRRr      hhii                ",
        "  lPPnPPphiiihPpRprRpp  hhiiiiiihhii            ",
        "  lPPPPpl.gPlPlPlpPpPhiiihhiihhGhhiiihhh        ",
        "  .PnPnl.glPnPnPnPphhiihGGhhGGhhhGGhhiiihhplk   ",
        " hhllllghhGlnlnlnlGhhGGgGhGgGhhGgGGhhGGhhhPpplk ",
        "ihhGghhhGGgGGgGGgGGgGGggGGgggGGgggGGggGGhhGplPpl",
        "hGGggGhGGggGGgggGGgggGGgggGGggggGGggggGGggGGgllk",
    ]
    for j, row in enumerate(bones):
        for i, c in enumerate(row):
            if c not in ' .':
                put(g, 9 + i, FOOT - len(bones) + j, c)
    # Her gown over the edge, in rags; an arm come down with it.
    for x in range(16, 50):
        long = int(1 + 6 * rnd(x // 3, 1, 21) * (0.4 + 0.6 * math.sin((x - 16) / 34 * math.pi)))
        for j in range(long):
            put(g, x, FOOT + j, "hGGggg"[min(j + (x % 3 == 0), 5)])
    slab(g)
    return outline(g)


def ashes():
    g = hollow(shell(), True)
    # Soot, up the stone over it and out over the lip.
    for y in range(H):
        for x in range(W):
            if g[y][x] in STONE and g[y][x] != 'o':
                near = 0
                if y < FOOT:
                    near = 1 - max(0.0, (arch(x) if abs(x - CX) < HALF else SPRING) - y) / 7 if abs(x - CX) < HALF + 2 else 0.3
                elif y < FOOT + 6:
                    near = 0.8 - (y - FOOT) / 7
                if near > rnd(x, y, 31) * 1.1:
                    g[y][x] = 's' if near > 0.75 + 0.3 * rnd(x, y, 32) else STONE[max(1, STONE.index(g[y][x]) - 2)]
    for x in range(CX - HALF + 3, CX + HALF - 3):
        u = (x - CX) / (HALF - 3)
        high = 1 + 4.2 * (1 - u * u) * (0.6 + 0.5 * rnd(x // 3, 2, 33))
        for j in range(int(high)):
            y = FOOT - 1 - j
            r = rnd(x, y, 34)
            c = 'U' if j + 1 >= int(high) and r > 0.35 else 'u' if r > 0.5 else 't'
            if j <= 1 and r < 0.13: c = 'w'
            if j == 0 and r > 0.95: c = 'x'
            put(g, x, y, c)
    slab(g)
    return outline(g)


ALL = (("bride_tomb", "A sealed tomb", sealed), ("bride_tomb_open", "Her tomb, open", opened), ("bride_tomb_ash", "Her tomb, burnt out", ashes))


def main():
    if len(sys.argv) > 1:
        from PIL import Image
        z = 9
        im = Image.new("RGB", ((W * z + 8) * 3, H * z), (44, 40, 44))
        for n, (_, _, f) in enumerate(ALL):
            for y, row in enumerate(f()):
                for x, c in enumerate(row):
                    if c != '.':
                        im.paste(PAL[c], (n * (W * z + 8) + x * z, y * z, n * (W * z + 8) + x * z + z, y * z + z))
        im.save(sys.argv[1])
        return
    for id, name, f in ALL:
        rows = [''.join(r) for r in f()]
        used = sorted(set(''.join(rows)) - {'.'})
        print(f'        (id: "{id}", name: "{name}", fixed: true,' + (' light: (0.42, 0.17, 0.06), light_offset: (0, -4), flicker: 0.5,' if id.endswith("ash") else ''))
        print('            palette: {')
        for i in range(0, len(used), 5):
            print('                ' + ', '.join(f"'{c}': {PAL[c]}" for c in used[i:i + 5]) + ',')
        print('            },')
        print('            art: [')
        for r in rows:
            print(f'                "{r}",')
        print('            ]),')


main()
