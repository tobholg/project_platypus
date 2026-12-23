#!/usr/bin/env python3
"""Writes the skeletons' sprites (assets/art/skeleton.ron, skeleton_archer.ron,
skeleton_mage.ron): hunched, the head carried low and forward, an angry
skull with lit eyes; the fighter with a shoulder plate and a loincloth, the
archer a quiver and a mantle, the mage a hood, a shawl and a skirt.

Drawn here facing left (as the sketches were), written mirrored: the game's
sprites face right. Their legs aren't drawn: they're each creature file's
`legs` (legs.rs, `rig`).

    python3 tools/skeleton_art.py
"""
import math
import os

FLOOR = 53
MIRROR = 53  # x' = MIRROR - x: the hips come to the frame's middle (21.5)


class Canvas:
    def __init__(self):
        self.g = {}

    def part(self, pixels, rim=True):
        """A piece over what's there: a dark rim round it first, then it."""
        if rim:
            for (x, y) in pixels:
                for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                    q = (x + dx, y + dy)
                    if q not in pixels and q in self.g:
                        self.g[q] = 'o'
        self.g.update(pixels)

    def rows(self, x0, y0, x1, y1):
        """The window, mirrored: rows of the part as the game reads them."""
        out = []
        for y in range(y0, y1 + 1):
            out.append(''.join(self.g.get((x, y), '.') for x in range(x1, x0 - 1, -1)))
        return out


def grid(x, y, rs):
    return {(x + i, y + j): c for j, r in enumerate(rs) for i, c in enumerate(r) if c != '.'}


def limb(pts, a, b, thick=2):
    out = {}
    for (x0, y0), (x1, y1) in zip(pts, pts[1:]):
        n = int(max(abs(x1 - x0), abs(y1 - y0))) or 1
        steep = abs(y1 - y0) >= abs(x1 - x0)
        for i in range(n + 1):
            x = round(x0 + (x1 - x0) * i / n)
            y = round(y0 + (y1 - y0) * i / n)
            out[(x, y)] = a
            if thick > 1:
                out.setdefault((x + 1, y) if steep else (x, y + 1), b)
    return out


SKULL = [
    "....HjjhH...",
    "..hHjjjjhHG.",
    ".hjjjjjhhHGG",
    ".hjjjhhhHGGd",
    ".hhHhhkkHGGd",
    ".kHkkHkkkHGd",
    ".kkkkHkkkGGd",
    ".kekHkkekGGd",
    ".HkkHkkkkGd.",
    ".hhkkhHGdd..",
    ".jkhkhkjG...",
    ".kkkkkkkG...",
    "..hkhkhHG...",
    "..HGGGGG....",
    "...ddGG.....",
]
BLINK = [r.replace('e', 'k') for r in SKULL]
# Its jaw dropped (its rattle, its run): the teeth's lower row and the jaw
# two rows down, black between.
ROAR = SKULL[:12] + [
    ".kkkkkkkG...",
    "..kkkkkkG...",
    "..hkhkhHG...",
    "..HGGGGG....",
    "...ddGG.....",
]

SH, HIP = (27, 22), (32, 35)
HEAD = (14, 8)


def trunk(c):
    """Neck, spine, ribs, pelvis."""
    (sx, sy), (hx, hy) = SH, HIP
    n = hy - sy
    neck = {}
    for i, (x, y) in enumerate([(24, 20), (25, 21), (26, 22)]):
        neck[(x, y)] = 't' if i % 2 == 0 else 'D'
        neck[(x + 1, y)] = 'T' if i % 2 == 0 else 'd'
    c.part(neck)
    spine = {}
    for i in range(n + 1):
        x = round(sx + (hx - sx) * i / n)
        spine[(x, sy + i)] = 't' if i % 2 == 0 else 'D'
        spine[(x + 1, sy + i)] = 'D' if i % 2 == 0 else 'd'
    c.part(spine)
    ribs, dark = {}, {}
    for i, w in enumerate([6, 7, 7, 6, 4]):
        y = sy + 1 + i * 2
        x = round(sx + (hx - sx) * (y - sy) / n)
        for k in range(w):
            ribs[(x - k, y)] = 'L' if k in (2, 3) else ('t' if k < w - 1 else 'T')
            dark[(x - k, y + 1)] = 'k'
        ribs[(x - w + 1, y + 1)] = 'T'
    c.part(dark, rim=False)
    c.part(ribs, rim=False)
    c.part(grid(hx - 4, hy, [".tLttT.", "tLt.tTD", ".t...TD"]))


def fighter_torso():
    c = Canvas()
    trunk(c)
    c.part(grid(28, 37, ["wWwWwWw.", ".cCccCc.", ".cccCcc.", ".cCccC..", "..ccCc..", "..cC.c..", "..c..c..", ".....C.."]))
    c.part(grid(30, 37, ["m"]), rim=False)
    c.part(limb([(21, 31), (30, 23)], 'w', 'w', 1), rim=False)
    c.part(grid(27, 17, ["..mnnm..", ".mnnmmM.", "mnmmmMMM", "mmmMmMMM", ".MMMMMM."]))
    return c


def archer_torso():
    c = Canvas()
    c.part(grid(31, 11, ["n.m.n.", "o.o.o.", "WwWwW.", ".WwWwW", ".WwWwW", "..WwWw", "..WwWw", "...WwW", "...WwW", "....Ww"]))
    trunk(c)
    c.part(grid(28, 37, ["wWwWwWw.", ".vVvvVv.", ".vvvVvv.", ".vVvvV..", "..vvVv..", "..vV.v..", "..v..v..", ".....V.."]))
    c.part(grid(30, 37, ["m"]), rim=False)
    c.part(limb([(21, 31), (31, 22)], 'w', 'w', 1), rim=False)
    c.part(grid(20, 18, [
        ".....vvvvvVV..",
        "...vvvvvVvvVVV",
        ".vvvvVvvvVvVVV",
        "vvv.vvvVvvvVVV",
        "vv...vv.vv.VVV",
        "v.....v..v..VV",
        ".............V",
    ]))
    return c


def mage_torso():
    c = Canvas()
    trunk(c)
    c.part(grid(27, 37, [
        "wWwWwWwWw.",
        "cCccCccCcc",
        "ccCcccCccC",
        "cCccCcccCc",
        ".ccCccCcc.",
        ".cC.ccC.c.",
        ".c..cC..c.",
        "....c.....",
    ]))
    c.part(grid(29, 37, ["yy", "yz"]))
    c.part(grid(24, 17, [
        "...ccccCC....",
        "..cccCccCCC..",
        ".ccc.cCcccCC.",
        ".cc...ccCccCC",
        ".c....cCccCCC",
        "......ccCcCC.",
        "......cCccC..",
        ".......cC.C..",
        ".......c..C..",
    ]))
    return c


HOOD = [
    "...cccccCC....",
    "..cccccCcCC...",
    ".ccc.....CCC..",
    ".............C",
    "............CC",
    "...........cCC",
    "...........cCC",
    "..........ccCC",
    "..........cCCC",
    ".........ccCC.",
    ".........cCCC.",
    "........ccCCC.",
    "........cCC.C.",
    ".......ccC....",
    ".......c.C....",
]


def head(skull, hood=False):
    c = Canvas()
    c.part(grid(HEAD[0], HEAD[1], skull))
    if hood:
        c.part(grid(HEAD[0], HEAD[1] - 1, HOOD))
        c.part(grid(HEAD[0] + 1, HEAD[1] + 5, ["EyyyyyyyyY".replace('Y', 'z')]), rim=False)
        c.part(grid(HEAD[0] + 1, HEAD[1] + 4, ["E"]), rim=False)
    return c


def arm(a1, a2, rags=False):
    """An arm from its shoulder at (0, 0): upper bone at `a1`, forearm at
    `a2` (degrees from straight down, toward the front), claws past the
    hand. Drawn facing left; its pivot and hand given mirrored."""
    L1, L2 = 8, 8
    d = lambda a: (-math.sin(math.radians(a)), math.cos(math.radians(a)))
    (ux, uy), (fx, fy) = d(a1), d(a2)
    elbow = (round(ux * L1), round(uy * L1))
    hand = (elbow[0] + round(fx * L2), elbow[1] + round(fy * L2))
    px = limb([(0, 0), elbow], 't', 'T')
    for k, v in limb([elbow, hand], 's', 'S').items():
        px[k] = v
    # claws: three strokes on past the hand
    for spread in (-28, 0, 28):
        cx, cy = d(a2 + spread)
        for r in (2, 3):
            px[(hand[0] + round(cx * r), hand[1] + round(cy * r))] = 's'
    if rags:
        mid = (elbow[0] // 2, elbow[1] // 2)
        for i, row in enumerate(["cC", "cC", "c.", "C."]):
            for j, ch in enumerate(row):
                if ch != '.':
                    px[(mid[0] + j + 1, mid[1] + i)] = ch
    x0 = min(x for x, _ in px)
    x1 = max(x for x, _ in px)
    y0 = min(y for _, y in px)
    y1 = max(y for _, y in px)
    rows = [''.join(px.get((x, y), '.') for x in range(x1, x0 - 1, -1)) for y in range(y0, y1 + 1)]
    pivot = (x1 - 0, 0 - y0)
    grip = (x1 - hand[0], hand[1] - y0)
    return rows, pivot, grip


ARMS = {
    "arm": (-6, 14),
    "arm_fwd": (30, 62),
    "arm_back": (-34, -12),
    "arm_up": (150, 174),
    "arm_reach": (108, 140),
    "arm_lift": (68, 112),
    # Stalking: the sword arm hangs back, dragging; the other lolls. Rushing:
    # one hand out for you. Its rattle: arms spread, claws out.
    "arm_drag": (-30, -16),
    "arm_drag_b": (-24, -20),
    "arm_loll": (4, 26),
    "arm_loll_b": (12, 42),
    "arm_claw": (74, 98),
    "arm_claw_b": (62, 112),
    "arm_wide": (-52, 8),
    "arm_flare": (38, 100),
}
AIMS = [(-90, "aimm90"), (-60, "aimm60"), (-30, "aimm30"), (0, "aim0"), (30, "aim30"), (60, "aim60"), (90, "aim90")]

PALETTE = [
    ('j', (226, 220, 202), "skull, lit"),
    ('h', (196, 188, 170), "skull"),
    ('H', (146, 138, 126), "skull, shade"),
    ('G', (102, 94, 88), "skull, deep shade"),
    ('L', (226, 220, 202), "bone, lit (ribs)"),
    ('t', (196, 188, 170), "bone (ribs, spine, the upper arm)"),
    ('T', (146, 138, 126), "bone, shade"),
    ('D', (102, 94, 88), "bone, deep shade"),
    ('d', (66, 60, 58), "bone, deepest"),
    ('s', (196, 188, 170), "bone (the forearm, the hand)"),
    ('S', (146, 138, 126), "the forearm, shade"),
    ('k', (12, 10, 14), "sockets, the gaps between ribs and teeth"),
    ('o', (38, 32, 34), "a rim inside the figure"),
    ('e', (160, 255, 220), "its eyes, lit"),
    ('c', (68, 56, 54), "rags"),
    ('C', (44, 36, 38), "rags, shade"),
    ('w', (88, 68, 52), "leather, wood"),
    ('W', (62, 46, 34), "leather, shade"),
    ('m', (92, 98, 106), "steel"),
    ('M', (58, 62, 70), "steel, shade"),
    ('n', (138, 146, 156), "steel, lit"),
    ('v', (76, 86, 62), "a green mantle"),
    ('V', (48, 56, 42), "the mantle, shade"),
    ('E', (48, 216, 122), "a green stone"),
    ('x', (38, 174, 145), "the stone, shade"),
    ('y', (192, 150, 78), "gold"),
    ('z', (155, 94, 61), "gold, shade"),
]

# (Windows of the drawing, as drawn facing left: x0, y0, x1, y1.)
STAFF = [".EEE.", "EnEEx", "EEEEx", "EEExx", "wExxW", ".wWW."] + ["..wW."] * 31
STAFF_GRIP = (2, 16)
TORSO_WIN = (14, 10, 40, 46)
HEAD_WIN = (14, 8, 25, 22)
HOOD_WIN = (13, 7, 28, 22)
JAW = 2  # rows more, its jaw dropped
FRONT, BACK = (25, 23), (30, 23)


def at(win):
    return (MIRROR - win[2], win[1])


def part(name, rows, extra="", comment=None):
    out = []
    if comment:
        out += [f"        // {line}" for line in comment]
    out.append(f'        "{name}": ({extra}rows: [')
    out += [f'            "{r}",' for r in rows]
    out.append("        ]),")
    return out


def write(path, header, torso, hooded, rags):
    head_win = HOOD_WIN if hooded else HEAD_WIN
    lines = [f"// {line}".rstrip() for line in header]
    lines += [
        "// Written by tools/skeleton_art.py: change it there.",
        "(",
        "    size: (44, 53),",
        "    feet: (21.5, 53),",
        "    outline: (22, 18, 20),",
        "    palette: {",
    ]
    palette_at = len(lines)
    lines += ["    },", "    parts: {"]
    lines += part("head", head(SKULL, hooded).rows(*head_win))
    lines += part("blink", head(BLINK, hooded).rows(*head_win))
    roar_win = head_win[:3] + (head_win[3] + JAW,)
    lines += part("head_roar", head(ROAR, hooded).rows(*roar_win))
    lines += part("torso", torso.rows(*TORSO_WIN), comment=["Bent forward from the hips: the neck, a narrow ribcage on the spine,", "the pelvis (the legs hang from it), what it wears."])
    for name, (a1, a2) in ARMS.items():
        rows, pivot, grip = arm(a1, a2, rags)
        lines += part(name, rows, f'pivot: {pivot}, points: {{ "hand": {grip} }}, ')
    for angle, name in AIMS:
        rows, pivot, grip = arm(90 + angle - 5, 90 + angle + 5, rags)
        lines += part(name, rows, f'pivot: {pivot}, points: {{ "hand": {grip} }}, ')
    staff_hand = None
    if hooded:
        rows, pivot, grip = arm(50, 78, rags)
        lines += part("arm_staff", rows, f'pivot: {pivot}, points: {{ "hand": {grip} }}, ', comment=["Its staff arm, held out to the staff (it doesn't swing), and the staff:", "gnarled wood, a green stone in its fork."])
        staff_hand = (grip[0] - pivot[0], grip[1] - pivot[1])
        lines += part("staff", STAFF, f"pivot: {STAFF_GRIP}, ")
    used = set(''.join(l for l in lines[palette_at:] if l.startswith('            "')))
    lines[palette_at:palette_at] = [f"        '{c}': {rgb},".ljust(32) + f"// {what}" for c, rgb, what in PALETTE if c in used]
    lines += ["    },", "    poses: {"]
    hx, hy = at(head_win)
    tx, ty = at(TORSO_WIN)
    fx, fy = MIRROR - FRONT[0], FRONT[1]
    bx, by = MIRROR - BACK[0], BACK[1]

    def pose(name, back, front, head_part="head", dx=0, dy=0, comment=None, staff=(0, 0), skull=(0, 0)):
        out = [f"        // {comment}"] if comment else []
        out += [
            f'        "{name}": [',
            f'            (part: "{back}", at: ({bx + dx}, {by + dy}), shade: 0.78, tag: "back_arm"),',
            f'            (part: "torso", at: ({tx + dx}, {ty + dy})),',
            f'            (part: "{head_part}", at: ({hx + dx + skull[0]}, {hy + dy + skull[1]})),',
        ]
        if staff_hand:
            # (The staff in its front hand, whatever the pose: that arm holds it.)
            ax, ay = fx + dx + staff[0], fy + dy + staff[1]
            out += [
                f'            (part: "staff", at: ({ax + staff_hand[0]}, {ay + staff_hand[1]}), outline: true),',
                f'            (part: "arm_staff", at: ({ax}, {ay}), outline: true, tag: "front_arm"),',
            ]
        else:
            out.append(f'            (part: "{front}", at: ({fx + dx}, {fy + dy}), outline: true, tag: "front_arm"),')
        out.append("        ],")
        return out

    lines += pose("stand", "arm", "arm", comment="Standing; breathing in (a pixel up); a blink.")
    lines += pose("breathe", "arm", "arm", dy=-1)
    lines += pose("blink", "arm", "arm", head_part="blink")
    # (Each a cycle in eight, in step with its legs (`in_step`): the near
    # foot comes down at the first, the bad far one about the fourth.)
    for i, (back, front, dx, dy, skull) in enumerate([
        ("arm_claw", "arm_drag", 1, 1, (0, 0)),
        ("arm_claw", "arm_drag", 1, 0, (0, 1)),
        ("arm_claw_b", "arm_drag_b", 2, -1, (0, 1)),
        ("arm_claw_b", "arm_drag_b", 2, 0, (0, 0)),
        ("arm_claw_b", "arm_drag_b", 1, 1, (0, 0)),
        ("arm_claw_b", "arm_drag", 1, 0, (0, 1)),
        ("arm_claw", "arm_drag", 2, -1, (0, 1)),
        ("arm_claw", "arm_drag", 2, 0, (0, 0)),
    ]):
        lines += pose(f"run_{i}", back, front, head_part="head_roar", dx=dx, dy=dy, skull=skull, comment=None if i else "Running at you: bent low into it, a hand out, the other trailing its\n        // blade, its jaw open.")
    for i, (back, front, dx, dy, skull) in enumerate([
        ("arm_loll", "arm_drag", 0, 0, (0, 0)),
        ("arm_loll", "arm_drag", 0, -1, (0, 1)),
        ("arm_loll_b", "arm_drag_b", 1, -1, (0, 1)),
        ("arm_loll_b", "arm_drag_b", 1, 0, (0, 0)),
        ("arm_loll_b", "arm_drag_b", 1, 1, (0, -1)),
        ("arm_loll", "arm_drag", 1, 2, (0, -1)),
        ("arm_loll", "arm_drag", 0, 2, (1, -1)),
        ("arm_loll", "arm_drag", 0, 1, (0, 0)),
    ]):
        lines += pose(f"stalk_{i}", back, front, dx=dx, dy=dy, skull=skull, comment=None if i else "Stalking: up on its good leg, sinking over its bad one; its skull all\n        // but still, on you.")
    lines += pose("rattle_a", "arm_flare", "arm_wide", head_part="head_roar", dx=-1, dy=-1, skull=(0, -1), comment="Its rattle: reared up, jaw dropped, arms out, shaking.")
    lines += pose("rattle_b", "arm_flare", "arm_wide", head_part="head_roar", dx=-1, dy=-1, skull=(1, 0))
    lines += pose("rise", "arm", "arm_lift", comment="Rising: an arm thrown up. Falling: arms out.")
    lines += pose("drop", "arm_up", "arm_fwd")
    lines += pose("dash", "arm_back", "arm_back", dx=2, dy=1, comment="Dashing: further in, arms back.")
    lines += pose("wall", "arm", "arm_reach", comment="Sliding down a wall: a hand on it.")
    if hooded:
        lines += pose("gather", "arm_up", "arm", staff=(0, -3), comment="Casting: the staff lifted, its stone flaring (the tell); then thrust out.")
        lines += pose("gather_b", "arm_up", "arm", staff=(0, -4))
        lines += pose("throw", "arm_back", "arm", staff=(4, 1))
    lines += [
        "    },",
        "    // The front arm at angles, shown instead of the pose's own while aiming.",
        "    fans: {",
        '        "front_arm": [',
    ]
    lines += [f'            (angle: {angle}, part: "{name}"),' for angle, name in AIMS]
    lines += [
        "        ],",
        "    },",
        "    derived: {",
        '        "hurt": (from: "drop", shift: (-1, 0)),',
        "    },",
        "    clips: {",
        '        "idle": (frames: ["stand", "stand", "breathe", "breathe", "stand", "stand", "breathe", "breathe", "stand", "blink", "stand", "breathe", "breathe"], fps: 5),',
        '        "run": (frames: [' + ", ".join(f'"run_{i}"' for i in range(8)) + '], fps: 20),',
        '        "stalk": (frames: [' + ", ".join(f'"stalk_{i}"' for i in range(8)) + '], fps: 10),',
        '        "rattle": (frames: ["rattle_a", "rattle_b"], fps: 18),',
        '        "jump": (frames: ["rise"], fps: 5),',
        '        "fall": (frames: ["drop"], fps: 5),',
        '        "dash": (frames: ["dash"], fps: 5),',
        '        "wall": (frames: ["wall"], fps: 5),',
        '        "hurt": (frames: ["hurt"], fps: 5),',
    ]
    if hooded:
        lines += [
            '        "gather": (frames: ["gather", "gather_b"], fps: 8),',
            '        "throw": (frames: ["throw"], fps: 5),',
        ]
    lines += ["    },", ")"]
    with open(path, "w") as f:
        f.write("\n".join(lines) + "\n")
    print("wrote", path)


def main():
    art = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "assets", "art")
    legs = "Its legs aren't drawn here: they're its creature file's `legs` (legs.rs, `rig`). Facing right; the game mirrors it."
    write(os.path.join(art, "skeleton.ron"), [
        "A skeleton: hunched, bent forward from the hips, its skull carried low",
        "and forward, angry, its eyes lit; a steel plate on its far shoulder, a",
        "strap across its ribs, a torn loincloth; long arms that end in claws.",
        legs,
    ], fighter_torso(), False, False)
    write(os.path.join(art, "skeleton_archer.ron"), [
        "A skeleton archer: the skeleton's bones (skeleton.ron), a quiver on its",
        "back, a torn green mantle over its shoulders and a green loincloth.",
        legs,
    ], archer_torso(), False, False)
    write(os.path.join(art, "skeleton_mage.ron"), [
        "A skeleton mage: the skeleton's bones (skeleton.ron) under a hood with a",
        "gold band and a green stone on its brow, a ragged shawl, a torn skirt,",
        "an amber pouch at its belt, rags on its arms.",
        legs,
    ], mage_torso(), True, True)


main()
