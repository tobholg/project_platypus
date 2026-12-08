#!/usr/bin/env python3
"""The player's run legs (assets/art/player.ron, `legs_run_1` .. `_8`), made:
two-bone legs from the hips reaching where the feet go through a stride.
And his swim: its legs (`legs_swim_*`) and its poses (`swim_*`).

    python3 tools/player_legs.py            print the parts and the poses' `at`
    python3 tools/player_legs.py --write    put them in assets/art/player.ron

A foot is on the ground four tenths of the stride (going back under the
body), then kicks up behind, swings through with the knee up and reaches
out ahead: both feet are off the ground between. The near leg is drawn over
the far (lit; the far in shade), tall boots, soles dark.
"""
import math, re, sys

FRAMES = 8
HIP_Y = [33, 34, 33, 32, 33, 34, 33, 32]   # the hips' row in the frame, a frame each (the body's bounce)
GROUND = 48                                # the soles' row on the ground
MID = 12                                   # the part's column under the hips' middle
W, H = 26, 18
THIGH, SHIN = 7.6, 7.2
STANCE = 0.4
REACH, BACK = 8.0, 7.0
# The swing, from leaving the ground to landing: (how far through, across, lift).
SWING = [(0.0, -BACK, 0.0), (0.22, -BACK - 2.5, 5.5), (0.5, -1.0, 6.5), (0.8, REACH - 1.0, 3.5), (1.0, REACH, 0.0)]


def foot(p):
    """Where a foot is at `p` of its stride (across from the hips, lift), and its toes' pitch."""
    p %= 1.0
    if p < STANCE:
        return REACH - (REACH + BACK) * p / STANCE, 0.0, 0.0
    u = (p - STANCE) / (1 - STANCE)
    for (u0, x0, l0), (u1, x1, l1) in zip(SWING, SWING[1:]):
        if u <= u1:
            k = (u - u0) / (u1 - u0)
            k = k * k * (3 - 2 * k)
            # (Toes down as it kicks back, up as it reaches out.)
            pitch = 0.9 * math.sin(math.pi * min(u / 0.5, 1.0)) if u < 0.5 else -0.35 * math.sin(math.pi * (u - 0.5) / 0.5)
            return x0 + (x1 - x0) * k, l0 + (l1 - l0) * k, pitch
    return REACH, 0.0, 0.0


def knee(hip, ankle):
    dx, dy = ankle[0] - hip[0], ankle[1] - hip[1]
    d = min(math.hypot(dx, dy), THIGH + SHIN - 0.01)
    a = math.acos(max(-1, min(1, (THIGH * THIGH + d * d - SHIN * SHIN) / (2 * THIGH * d))))
    base = math.atan2(dy, dx)
    # (Bent forward: the knee ahead of the line from hip to ankle.)
    return hip[0] + THIGH * math.cos(base - a), hip[1] + THIGH * math.sin(base - a)


def stroke(grid, a, b, wide, lit, shade):
    """A limb from a to b: `lit` along its front, `shade` behind."""
    for y in range(H):
        for x in range(W):
            px, py = x + 0.5, y + 0.5
            vx, vy = b[0] - a[0], b[1] - a[1]
            t = max(0, min(1, ((px - a[0]) * vx + (py - a[1]) * vy) / (vx * vx + vy * vy + 1e-6)))
            ox, oy = px - a[0] - vx * t, py - a[1] - vy * t
            if ox * ox + oy * oy <= (wide / 2) ** 2:
                grid[y][x] = lit if ox >= -0.2 else shade


def leg(grid, hip, p, ground, near):
    x, lift, pitch = foot(p)
    sole = ground - lift
    ankle = (hip[0] + x, sole - 2.0)
    k = knee(hip, ankle)
    lit, shade, boot, cuff = ("P", "p", "B", "U") if near else ("q", "Q", "C", "C")
    stroke(grid, hip, k, 4.4, lit, shade)
    stroke(grid, k, ankle, 3.6, lit, shade)
    # The boot: from mid shin down, its cuff a row.
    mid = (k[0] + (ankle[0] - k[0]) * 0.5, k[1] + (ankle[1] - k[1]) * 0.5)
    stroke(grid, mid, ankle, 3.8, boot, boot)
    cx, cy = int(mid[0]), int(mid[1])
    for dx in (-1, 0, 1):
        if 0 <= cy < H and 0 <= cx + dx < W and grid[cy][cx + dx] == boot:
            grid[cy][cx + dx] = cuff
    # The foot: heel to toe, pitched; its sole under it on the ground.
    toe = (ankle[0] + 4.2 * math.cos(pitch), ankle[1] + 1.0 + 4.2 * math.sin(pitch))
    heel = (ankle[0] - 1.2, ankle[1] + 1.0)
    stroke(grid, heel, toe, 2.4, boot, boot)
    tx, ty = int(toe[0]), int(toe[1])
    if near and 0 <= ty < H and 0 <= tx < W:
        grid[ty][tx] = "U"
    if lift < 0.5:
        row = int(sole)
        for sx in range(int(heel[0]) - 1, int(toe[0]) + 1):
            if 0 <= row < H and 0 <= sx < W:
                grid[row][sx] = "o"
    return int(round(ankle[0] + 1)), int(min(sole, H - 1))


def frame(k):
    grid = [["."] * W for _ in range(H)]
    ground = GROUND - HIP_Y[k]
    far = leg(grid, (MID - 1.0, 0.5), k / FRAMES + 0.5, ground, False)
    near = leg(grid, (MID + 1.0, 0.5), k / FRAMES, ground, True)
    rows = ["".join(r) for r in grid]
    while rows and set(rows[-1]) == {"."}:
        rows.pop()
    left = min(len(r) - len(r.lstrip(".")) for r in rows)
    right = max(len(r.rstrip(".")) for r in rows)
    rows = [r[left:right] for r in rows]
    return rows, (near[0] - left, near[1]), (far[0] - left, far[1]), (22 - MID + left, HIP_Y[k])


# Swimming (a breaststroke, lying forward, the hips at SWIM_HIP in the frame):
# the legs trailing straight in the glide, drawn up under him (heels to
# his seat, knees down) before the kick, whipped out and apart in it.
SWIM_HIP = (17, 31)
SWIM = {
    #            near ankle     far ankle   (from the hips: back is -x, down +y)
    "glide": ((-13.2, 1.2), (-12.9, -0.4)),
    "tuck": ((-6.5, -1.0), (-5.5, -2.4)),
    "kick": ((-11.4, 4.4), (-12.6, -2.4)),
}
SW, SH, SOX, SOY = 28, 16, 22, 7


def swim_leg(grid, hip, ankle, near):
    global W, H
    W, H = SW, SH
    k = knee(hip, ankle)
    lit, shade, boot, cuff = ("P", "p", "B", "U") if near else ("q", "Q", "C", "C")
    # (Lit along its top: `stroke` lights the right of a limb going down.)
    stroke(grid, hip, k, 4.2, lit, shade)
    stroke(grid, k, ankle, 3.4, lit, shade)
    mid = (k[0] + (ankle[0] - k[0]) * 0.5, k[1] + (ankle[1] - k[1]) * 0.5)
    stroke(grid, mid, ankle, 3.6, boot, boot)
    cx, cy = int(mid[0]), int(mid[1])
    for dy in (-1, 0, 1):
        if 0 <= cy + dy < H and 0 <= cx < W and grid[cy + dy][cx] == boot:
            grid[cy + dy][cx] = cuff
    # (Toes trailing.)
    stroke(grid, (ankle[0] + 0.8, ankle[1]), (ankle[0] - 3.0, ankle[1] + 0.6), 2.4, boot, boot)
    return int(ankle[0] - 2), int(ankle[1])


def swim_frame(name):
    near_at, far_at = SWIM[name]
    grid = [["."] * SW for _ in range(SH)]
    hip = (SOX + 0.5, SOY + 0.5)
    far = swim_leg(grid, (hip[0], hip[1] - 0.8), (hip[0] + far_at[0], hip[1] + far_at[1]), False)
    near = swim_leg(grid, (hip[0], hip[1] + 0.8), (hip[0] + near_at[0], hip[1] + near_at[1]), True)
    rows = ["".join(r) for r in grid]
    top = next(i for i, r in enumerate(rows) if set(r) != {"."})
    while set(rows[-1]) == {"."}:
        rows.pop()
    rows = rows[top:]
    left = min(len(r) - len(r.lstrip(".")) for r in rows)
    right = max(len(r.rstrip(".")) for r in rows)
    rows = [r[left:right] for r in rows]
    at = (SWIM_HIP[0] - SOX + left, SWIM_HIP[1] - SOY + top)
    body = "\n".join(f'            "{r}",' for r in rows)
    part = f'        "legs_swim_{name}": (points: {{ "foot_near": ({near[0] - left}, {near[1] - top}), "foot_far": ({far[0] - left}, {far[1] - top}) }}, rows: [\n{body}\n        ]),\n'
    return part, at


# The swim's poses: (far arm, its turn, near arm, its turn, legs, the head's lift).
LEAN = -68
SWIM_POSES = [
    ("swim_glide", "arm_far", 92, "arm_near", 97, "glide", 0),
    ("swim_pull_1", "arm_far", 52, "arm_near", 58, "glide", 0),
    ("swim_pull_2", "arm_far", 6, "arm_near", 12, "glide", 1),
    ("swim_tuck", "arm_pump_fwd", None, "arm_pump_fwd", None, "tuck", 1),
    ("swim_kick", "arm_far", 78, "arm_near", 84, "kick", 0),
]


def swim(s):
    ats = {}
    for name in SWIM:
        part, ats[name] = swim_frame(name)
        pat = rf'        "legs_swim_{name}": \(points: .*?\n        \]\),\n'
        if re.search(pat, s, flags=re.S):
            s = re.sub(pat, lambda _: part, s, count=1, flags=re.S)
        else:
            anchor = '        "legs_sprint_1": (points:'
            assert anchor in s
            s = s.replace(anchor, part + anchor, 1)
    hx, hy = SWIM_HIP
    poses = "        // SWIM (made: tools/player_legs.py). A breaststroke, lying forward,\n        // his head up, looking where he goes.\n"
    for name, far, ft, near, nt, legs, lift in SWIM_POSES:
        t = lambda v: "" if v is None else f" turn: {v},"
        poses += f'''        "{name}": [
            (part: "pack_hip", at: ({hx}, {hy}), turn: {LEAN}, tag: "pack"),
            (part: "{far}", at: (31, {27 - lift}),{t(ft)} shade: 0.72, tag: "back_arm"),
            (part: "legs_swim_{legs}", at: ({ats[legs][0]}, {ats[legs][1]})),
            (part: "hero_torso_hip", at: ({hx}, {hy}), turn: {LEAN}),
            (part: "hero_head", at: (27, {14 - lift})),
            (part: "{near}", at: (28, {28 - lift}),{t(nt)} outline: true, tag: "front_arm"),
        ],
'''
    poses += "        // END SWIM\n"
    if "        // SWIM (made" in s:
        s = re.sub(r"        // SWIM \(made.*?        // END SWIM\n", lambda _: poses, s, count=1, flags=re.S)
    else:
        anchor = '        "fly": [\n'
        assert anchor in s
        s = s.replace(anchor, poses + anchor, 1)
    return s


def main():
    parts, ats = [], []
    for k in range(FRAMES):
        rows, near, far, at = frame(k)
        body = "\n".join(f'            "{r}",' for r in rows)
        parts.append(f'        "legs_run_{k + 1}": (points: {{ "foot_near": ({near[0]}, {near[1]}), "foot_far": ({far[0]}, {far[1]}) }}, rows: [\n{body}\n        ]),\n')
        ats.append(at)
    if "--write" not in sys.argv:
        print("".join(parts))
        print(ats)
        return
    path = "assets/art/player.ron"
    s = open(path).read()
    for k in range(FRAMES):
        s, n = re.subn(rf'        "legs_run_{k + 1}": \(points: .*?\n        \]\),\n', lambda _: parts[k], s, count=1, flags=re.S)
        assert n == 1, k
        s, n = re.subn(rf'\(part: "legs_run_{k + 1}", at: \(\d+, \d+\)\)', f'(part: "legs_run_{k + 1}", at: ({ats[k][0]}, {ats[k][1]}))', s, count=1)
        assert n == 1, k
    s = swim(s)
    open(path, "w").write(s)


main()
