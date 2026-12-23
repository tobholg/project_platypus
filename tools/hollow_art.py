"""Build the Hollow's authored pixel poses. Run from the checkout root.
Coordinates are cells from the feet, facing right. Rear limbs are in shadow.
"""
import math
from pathlib import Path

W, H = 76, 60
palette = {
    'k': (28, 22, 33), 'd': (53, 43, 58), 'v': (78, 64, 80),
    's': (111, 93, 107), 'm': (147, 128, 137), 'p': (184, 165, 163),
    'l': (210, 195, 182), 'i': (232, 222, 203), 'r': (104, 42, 55),
    'g': (158, 68, 69),
}
ramp = 'kdvsmpli'
frames = {}


def dot(x, y, c):
    u, v = W // 2 + round(x), H - 2 - round(y)
    assert 0 <= u < W and 0 <= v < H, (x, y)
    pixels[v][u] = c


def bone(a, b, r, end, tone=5):
    """Tapered form with a broken top highlight and an underside shadow."""
    x, y = a
    dx, dy = b[0] - x, b[1] - y
    reach = max(r, end)
    for j in range(math.floor(min(y, b[1])-reach), math.ceil(max(y, b[1])+reach)+1):
        for i in range(math.floor(min(x, b[0])-reach), math.ceil(max(x, b[0])+reach)+1):
            u = min(1, max(0, ((i-x)*dx+(j-y)*dy) / max(.01, dx*dx+dy*dy)))
            w = r + u*(end-r)
            xx, yy = (i-x-dx*u)/w, (j-y-dy*u)/w
            if xx*xx+yy*yy <= 1:
                light = yy - .53*xx
                level = 1 if light > .46 else 0 if light > -.05 else -1 if light > -.56 else -2
                dot(i, j, ramp[max(0, min(7, tone+level))])


def line(a, b, color):
    n = max(1, math.ceil(math.dist(a, b)))
    for i in range(n+1):
        dot(a[0]+(b[0]-a[0])*i/n, a[1]+(b[1]-a[1])*i/n, color)


def leg(hip, foot, far, fly):
    x, y = hip
    fx, fy = foot
    t = 3 if far else 5
    knee = (x - 5, y - 2) if fly else (x + 7, max(6, y-6))
    heel = (fx-4, fy+3)
    bone(knee, heel, 2.2, 1.45, t-1)
    bone(heel, foot, 1.4, .95, t)
    bone((x-1, y-1), knee, 3.85, 2.15, t)
    line((fx-1, fy), (fx+4, fy), ramp[t-1])
    dot(fx+4, fy+1, ramp[t])


def arm(shoulder, hand, far, fly):
    x, y = shoulder
    hx, hy = hand
    t = 3 if far else 6
    bend = (2 if far else -5) if y > 24 else (-4 if far else -8)
    elbow = ((x+hx)*.5 + (0 if fly else bend), (y+hy)*.5-1)
    bone(elbow, hand, 1.99, 1.25, t-1)
    bone(shoulder, elbow, 3.0, 1.7, t)
    bone((hx-1, hy+1), (hx+2, hy), 1.55, 1.14, t-1)
    for i in range(3):
        x1, y1 = hx+i*2+1, hy-1+i
        line((hx+1, hy), (x1+1, y1), ramp[t-1])
        line((x1+1, y1), (x1+2, hy-2), ramp[t])
        dot(x1+2, hy-3, ramp[t-2])


def head(at, angle, gape, ear):
    # Rotate skull, jaw and ear together around the joint at the neck.
    a = math.radians(angle)
    def pt(x, y):
        return (at[0]+x*math.cos(a)-y*math.sin(a), at[1]+x*math.sin(a)+y*math.cos(a))
    bone(pt(0, 1), pt(4, 1), 5.45, 4.55, 5)
    bone(pt(0, 2), pt(6, 1), 4.55, 3.15, 6)
    bone(pt(5, 1), pt(9, -1), 3.55, 1.3, 6)
    for x in range(1, 11):
        base = -2 + (1 if x<4 else 0)
        low = base - 1 - int(gape*x/10)
        line(pt(x, base), pt(x, low), 'k' if x<5 else 'r')
        if x>5 and x%2 and gape:
            dot(*pt(x, base), 'i')
        if gape > 3 and x > 4:
            dot(*pt(x, low), 'g')
            if x % 2 == 0:
                dot(*pt(x, low-1), 'i')
        if x<10:
            dot(*pt(x, low-1), 'p')
            dot(*pt(x, low-2), 's')
    line(pt(0,-2), pt(2,-4), 'v')
    if ear:
        # The pinna fans above the neck even when it turns its face up.
        for tx, ty in [(-10, 2), (-11, 7), (-8, 13), (-4, 15)]:
            bone(pt(-3, 0), pt(tx+1, ty-1), 2.7, 1.5, 3)
        for tx, ty in [(-10, 2), (-11, 7), (-8, 13), (-4, 15)]:
            line(pt(-3, 1), pt(tx, ty), 'p')
            line(pt(-4, 0), pt(tx+1, ty-1), 'v')
        line(pt(-2, 2), pt(-4, 15), 'i')
    line(pt(-3, 1), pt(-2, -2), 'd')
    dot(*pt(-2, 1), 'v')


def pose(name, hip, shoulder, skull, tilt, hands, feet, gape=0, ear=False, fly=False):
    global pixels
    pixels = [['.']*W for _ in range(H)]
    leg(hip, feet[1], True, fly)
    arm(shoulder, hands[1], True, fly)
    x, y = shoulder
    # Pelvis and hunched rib cage, a hollow below the last rib.
    bone(hip, (x-4, y), 3.6, 6.7, 4)
    bone((x-3, y), shoulder, 6.6, 5.8, 5)
    bone(shoulder, skull, 4.2, 3.6, 4)
    for i in range(3):
        rx, ry = x-3-i*3, y-i
        line((rx, ry+3), (rx-1, ry-1), 's')
        line((rx-1, ry-1), (rx+1, ry-5), 'v')
        line((rx, ry-1), (rx+1, ry-3), 'p')
    # Knuckles along the spine are deliberately separated by dark pixels.
    for i in range(5):
        u = i/4
        lift = 4 + 4.75 * math.sin(u*2.4)
        rear = .72 if y > 24 else .28
        sx = hip[0]*(1-u)+x*u-lift*rear
        sy = hip[1]*(1-u)+y*u+lift*(1-rear*.52)
        bone((sx+1,sy-2), (sx,sy), 1.8, 1.65, 4)
        line((sx-1, sy), (sx, sy+1), 'i')
        dot(sx+1,sy,'p')
    leg(hip, feet[0], False, fly)
    arm(shoulder, hands[0], False, fly)
    bone((x-3, y+4), (x+2, y-2), 2.35, 1.6, 6)
    head(skull, tilt, gape, ear)
    frames[name] = [''.join(row) for row in pixels]


rest = ((6,3),(19,3))
toes = ((-14,0),(-7,0))
pose('curled', (-10,8),(2,14),(12,8),-12,rest,toes)
pose('breathe', (-10,8),(2,15),(12,9),-12,rest,toes)
pose('hear', (-10,10),(3,18),(12,14),3,rest,toes,1,True)
pose('turn', (-9,12),(4,22),(13,22),17,rest,toes,1,True)
pose('rise', (-8,14),(2,28),(10,31),27,((9,6),(15,4)),toes,1,True)
pose('up', (-7,16),(0,35),(6,44),40,((7,7),(16,11)),toes,2,True)
pose('cock', (-7,16),(0,34),(7,43),56,((6,8),(16,11)),toes,1,True)
pose('tap', (-8,11),(3,19),(11,16),4,((14,9),(19,3)),toes,0,True)
pose('strike', (-8,10),(3,16),(12,13),-2,((14,3),(19,3)),toes,0,True)
pose('spring', (-11,12),(1,15),(11,11),8,((5,3),(20,3)),toes,4)
pose('tense', (-10,10),(0,13),(10,10),12,((3,3),(23,3)),toes,7)
pose('leap', (-12,13),(3,14),(14,14),18,((29,8),(24,4)),((-30,6),(-24,3)),9,False,True)
pose('land', (-12,11),(3,10),(13,8),5,((19,3),(24,3)),((-21,0),(-16,0)),3)
for i in range(8):
    phase = math.pi*i/4
    def step(x, a, front):
        # Stance is a long backwards sweep, recovery folds the limb up.
        lift = max(0, math.sin(a))
        return (x - math.cos(a)*7, (3 if front else 0)+lift*5)
    bob = math.sin(2*phase)
    pose('crawl'+str(i), (-11,10-bob), (4,17+bob), (13,12+bob), -5,
         (step(13, phase, True), step(13, phase+math.pi, True)),
         (step(-13, phase+math.pi, False), step(-13, phase, False)), 1)

clips = {
    'idle': (3, 'curled curled breathe breathe curled'),
    'low': (3, 'hear'),
    'listen': (12, 'hear turn rise up up cock cock cock up'),
    'knock': (14, 'rise tap strike tap strike hear'),
    'crawl': (20, ' '.join('crawl'+str(i) for i in range(8))),
    'coil': (11, 'hear spring spring tense tense'),
    'leap': (1, 'leap'),
    'recover': (9, 'land land spring curled breathe'),
}
out = ['// Generated by tools/hollow_art.py. Edit the poses there.', '(',
       f'    size: ({W}, {H}), feet: ({W//2}, {H-1}), outline: (22, 17, 27),', '    palette: {']
for k, c in palette.items():
    out.append(f"        '{k}': {c},")
out.extend(['    },', '    frames: {'])
for name, rows in frames.items():
    out.append(f'        "{name}": [')
    out.extend(f'            "{row}",' for row in rows)
    out.append('        ],')
out.extend(['    },', '    clips: {'])
for name, (fps, sequence) in clips.items():
    names = ', '.join(f'"{n}"' for n in sequence.split())
    loop = 'true' if name in ('idle', 'crawl') else 'false'
    out.append(f'        "{name}": (frames: [{names}], fps: {fps}, looping: {loop}),')
out.extend(['    },', ')'])
Path('assets/art/hollow.ron').write_text('\n'.join(out)+'\n')
