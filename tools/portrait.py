#!/usr/bin/env python3
"""A painting made a speaker's portrait (assets/portraits/NAME.png).

    tools/portrait.py painting.png NAME

Scaled to 512 across, and its edges brushed away: strokes of its own paint
run out past them, thinning, so it lies over the world as paint does and
not as a card. Any painting two wide to three high will do.
"""
import random
import sys

from PIL import Image, ImageChops, ImageDraw, ImageFilter

W, H = 512, 768


def brushed(seed):
    """How much of the painting shows (0..255): whole inside, strokes at its
    edges. Its foot is left whole: it stands on the edge of the screen."""
    rng = random.Random(seed)
    m = Image.new("L", (W, H), 0)
    d = ImageDraw.Draw(m)
    d.rounded_rectangle((74, 84, W - 74, H + 200), 60, fill=255)
    # Strokes: across at the sides, slantwise over the top. Each is a slab of
    # paint, its end ragged, and a few bristles that ran on past it.
    def stroke(x, y, dx, dy, wide, share=1.0):
        reach = rng.uniform(26, 92) * rng.uniform(0.6, 1.0) * share
        n = max(5, int(wide / 3))
        near, far = [], []
        for i in range(n + 1):
            across = wide * (i / n - 0.5)
            long = reach * (1.0 - 0.55 * abs(2 * i / n - 1) ** 2) * rng.uniform(0.72, 1.0)
            near.append((x - dy * across, y + dx * across))
            far.append((x - dy * across + dx * long, y + dx * across + dy * long))
        d.polygon(near + far[::-1], fill=rng.randint(196, 255))
        for _ in range(int(wide / 7)):
            i = rng.randrange(n + 1)
            (x0, y0), run = far[i], rng.uniform(6, 26)
            d.line((x0 - dx * 8, y0 - dy * 8, x0 + dx * run, y0 + dy * run), fill=rng.randint(90, 190), width=rng.choice((1, 2)))

    y = 128
    while y < H + 60:
        # (Short at its shoulders: no ledge there.)
        share = min(1.0, (y - 60) / 260)
        stroke(100, y, -0.985, rng.uniform(-0.25, 0.1), rng.uniform(30, 78), share)
        stroke(W - 100, y, 0.985, rng.uniform(-0.25, 0.1), rng.uniform(30, 78), share)
        y += rng.uniform(26, 52)
    x = 70
    while x < W - 60:
        a = rng.uniform(-0.35, 0.35)
        stroke(x, 108, a, -0.94, rng.uniform(30, 78))
        x += rng.uniform(26, 52)
    m = m.filter(ImageFilter.GaussianBlur(0.8))
    # Nothing right at the picture's edge, whatever the strokes did.
    edge = Image.new("L", (W, H), 0)
    ImageDraw.Draw(edge).rectangle((9, 9, W - 10, H + 20), fill=255)
    return ImageChops.multiply(m, edge.filter(ImageFilter.GaussianBlur(5)))


def main():
    src, name = sys.argv[1:3]
    im = Image.open(src).convert("RGB")
    w, h = im.size
    want = min(w, h * W // H)
    im = im.crop(((w - want) // 2, 0, (w + want) // 2, want * H // W)).resize((W, H), Image.LANCZOS)
    im.putalpha(brushed(name))
    im.save(f"assets/portraits/{name}.png", optimize=True)
    print(f"assets/portraits/{name}.png")


main()
