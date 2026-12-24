#!/usr/bin/env python3
"""The manor's own things, as stations for assets/data/crafting.ron: the
harpsichord in the musicians' gallery, the hook the vault's key hangs on
(with it, without it), the bell in the tower.

    tools/manor_art.py            all of them, as RON
    tools/manor_art.py out.png    a picture to look at

Lit from the upper left, as the rest of the furniture is.
"""
import sys

PAL = {
    'o': (20, 16, 24), 'k': (32, 23, 27), 'd': (53, 32, 35), 'b': (82, 48, 39), 'w': (119, 70, 53), 'g': (147, 96, 59),
    'G': (197, 149, 83), 'Y': (244, 212, 151), 'r': (70, 26, 34), 'R': (112, 40, 48), 't': (120, 110, 96), 'p': (204, 197, 180),
    'm': (56, 62, 76), 'M': (96, 104, 122), 'n': (150, 160, 176), 'N': (212, 220, 228), 'e': (74, 58, 40), 'E': (116, 92, 54), 'F': (168, 138, 80),
}


class Pic:
    def __init__(s, w, h):
        s.w, s.h, s.g = w, h, [['.'] * w for _ in range(h)]

    def put(s, x, y, c):
        if 0 <= x < s.w and 0 <= y < s.h:
            s.g[y][x] = c

    def box(s, x0, y0, x1, y1, c):
        for y in range(y0, y1):
            for x in range(x0, x1):
                s.put(x, y, c)

    def outlined(s):
        o = [r[:] for r in s.g]
        for y in range(s.h):
            for x in range(s.w):
                if s.g[y][x] == '.' and any(0 <= x + a < s.w and 0 <= y + b < s.h and s.g[y + b][x + a] not in '.o' for a, b in ((1, 0), (-1, 0), (0, 1), (0, -1))):
                    o[y][x] = 'o'
        s.g = o
        return s

    def rows(s):
        return [''.join(r) for r in s.g]


def harpsichord():
    p = Pic(62, 46)
    # Its lid, up on its prop: painted inside, gilt at the edge.
    for x in range(14, 58):
        y = 3 + (57 - x) * 15 // 44
        for d in range(4):
            p.put(x, y + d, 'G' if d == 0 else 'R' if d < 3 else 'r')
        if x % 9 == 4:
            p.put(x, y + 1, 'Y')
            p.put(x + 1, y + 2, 'G')
    for i in range(16):
        p.put(46 - i // 6, 9 + i, 'g')
    # Its case, long and narrow to the right.
    for y in range(24, 33):
        right = 59 - max(0, y - 30)
        for x in range(3 if y >= 27 else 13, right):
            c = 'b' if y > 29 else 'w'
            if y in (24, 32):
                c = 'G' if y == 24 else 'd'
            p.put(x, y, c)
    for x in range(15, 57, 7):
        p.box(x, 27, x + 4, 28, 'g')
        p.put(x + 1, 29, 'G')
        p.put(x + 2, 29, 'G')
    # Its keys, and the board over them.
    p.box(4, 26, 13, 28, 'p')
    for x in range(5, 13, 2):
        p.put(x, 26, 'k')
    p.box(3, 28, 14, 29, 'g')
    p.box(11, 21, 14, 26, 'd')
    # A sheet of music.
    p.box(6, 17, 12, 25, 'p')
    for y in (19, 21, 23):
        p.box(7, y, 11, y + 1, 't')
    # Its legs, turned; a rail between.
    for x in (6, 32, 54):
        for y in range(33, 45):
            wide = 2 if y in (34, 38, 43) else 1
            p.box(x - wide + 1, y, x + wide + 1, y + 1, 'g' if y in (34, 38) else 'b')
            p.put(x - wide + 1, y, 'w')
        p.box(x - 1, 44, x + 3, 45, 'd')
    p.box(8, 40, 54, 41, 'd')
    return p.outlined()


def hook(key):
    p = Pic(13, 22)
    p.box(3, 1, 10, 6, 'b')
    p.box(3, 1, 10, 2, 'w')
    p.box(3, 5, 10, 6, 'd')
    p.box(6, 3, 7, 8, 'G')
    p.put(7, 8, 'G')
    p.put(8, 7, 'Y')
    if key:
        # A key as long as a hand, iron, its bow a rose.
        for x, y in ((5, 7), (6, 7), (7, 7), (4, 8), (8, 8), (4, 9), (8, 9), (4, 10), (8, 10), (5, 11), (6, 11), (7, 11)):
            p.put(x, y, 'n')
        p.put(4, 8, 'N')
        p.put(5, 7, 'N')
        for y in range(12, 20):
            p.put(6, y, 'M')
            p.put(5, y, 'N' if y % 3 else 'n')
        p.box(7, 16, 10, 17, 'n')
        p.box(7, 18, 9, 19, 'n')
        p.put(9, 17, 'M')
    return p.outlined()


def bell():
    p = Pic(40, 41)
    # Its yoke, the wheel's rope; the bell, its mouth, its clapper.
    p.box(4, 2, 36, 6, 'b')
    p.box(4, 2, 36, 3, 'w')
    p.box(4, 5, 36, 6, 'd')
    for x in (9, 30):
        p.box(x, 1, x + 2, 9, 'm')
    for y in range(6, 34):
        t = (y - 6) / 27
        half = 6 + 5 * min(1, t * 2.2) + (4 * ((t - .7) / .3) ** 2 if t > .7 else 0)
        for x in range(int(20 - half), int(20 + half) + 1):
            u = (x - 20) / half
            c = 'E' if u < .35 else 'e'
            if -.72 < u < -.4:
                c = 'F'
            if y in (12, 13, 27):
                c = 'F' if u < .3 else 'E'
            if y == 33:
                c = 'e'
            p.put(x, y, c)
    p.box(19, 34, 22, 37, 'm')
    p.box(18, 36, 23, 39, 'M')
    for y in range(6, 40):
        p.put(35, y, 't' if y % 3 else 'g')
    p.box(34, 37, 37, 40, 'R')
    return p.outlined()


def clock():
    p = Pic(17, 25)
    # A wedding present: a gilt case, an enamel face; it's stopped, at four.
    p.box(3, 6, 14, 22, 'e')
    p.box(3, 6, 5, 22, 'E')
    p.box(5, 3, 12, 6, 'E')
    p.box(7, 1, 10, 3, 'F')
    p.box(1, 21, 16, 24, 'e')
    p.box(1, 21, 16, 22, 'F')
    for y in range(7, 17):
        for x in range(3, 14):
            if (x - 8) ** 2 + (y - 11.5) ** 2 < 24:
                p.put(x, y, 'N')
    for y in range(8, 12):
        p.put(8, y, 'k')
    for x, y in ((9, 12), (10, 13)):
        p.put(x, y, 'k')
    p.put(8, 12, 'k')
    p.box(7, 18, 10, 21, 'k')
    p.put(8, 19, 'F')
    return p.outlined()


def groom():
    p = Pic(26, 22)
    # Sat against the wall of the shaft, his knees up; frozen, snowed on; a
    # hand held shut.
    p.box(3, 9, 11, 21, 'm')
    p.box(4, 9, 8, 20, 'M')
    for i in range(9):
        p.box(9 + i, 19 - i, 13 + i, 21 - i, 'k')
        p.put(9 + i, 18 - i, 'm')
    p.box(17, 11, 20, 21, 'k')
    p.box(17, 11, 18, 20, 'm')
    p.box(16, 19, 23, 21, 'd')
    p.box(9, 13, 16, 15, 'M')
    p.box(15, 12, 18, 15, 'b')
    p.put(17, 12, 'w')
    p.box(4, 2, 11, 9, 'n')
    p.box(8, 4, 11, 9, 'N')
    p.box(3, 1, 9, 4, 'd')
    p.box(3, 2, 5, 7, 'd')
    p.box(8, 5, 10, 6, 'k')
    p.put(10, 7, 'k')
    for x, y in ((4, 0), (5, 0), (6, 0), (7, 0), (3, 8), (4, 8), (5, 8), (6, 9), (11, 12), (12, 12), (13, 12), (17, 10), (18, 10), (19, 10), (20, 18), (21, 18)):
        p.put(x, y, 'N')
    return p.outlined()


ALL = [
    ('harpsichord', 'A harpsichord', '', harpsichord()),
    ('key_hook', 'A key on a hook', ' mount: Wall,', hook(True)),
    ('key_hook_bare', 'A bare hook', ' mount: Wall,', hook(False)),
    ('tower_bell', 'The bell', ' mount: Wall,', bell()),
    ('gift_clock', 'A clock, a present', ' mount: Wall,', clock()),
    ('groom', 'Somebody who came by the well', '', groom()),
]


def ron():
    out = []
    for i, name, how, p in ALL:
        used = sorted({c for r in p.g for c in r if c != '.'})
        pal = ', '.join(f"'{c}': {PAL[c]}" for c in used)
        rows = '\n'.join(f'                "{r}",' for r in p.rows())
        out.append(f'        (id: "{i}", name: "{name}", fixed: true,{how}\n            palette: {{{pal}}},\n            art: [\n{rows}\n            ]),')
    return '\n'.join(out)


if __name__ == '__main__':
    if len(sys.argv) > 1:
        from PIL import Image
        im = Image.new('RGB', (150, 48), (60, 58, 66))
        x = 2
        for _, _, _, p in ALL:
            for v, r in enumerate(p.g):
                for u, c in enumerate(r):
                    if c != '.':
                        im.putpixel((x + u, v + 1), PAL[c])
            x += p.w + 4
        im.resize((im.width * 7, im.height * 7), 0).save(sys.argv[1])
    else:
        print(ron())
