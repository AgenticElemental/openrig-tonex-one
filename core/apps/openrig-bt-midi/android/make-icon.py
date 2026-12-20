"""Draws OpenRig BT Midi's icon: four glowing pads on a dark OpenRig squircle, with a Bluetooth
badge. Writes the launcher mipmaps (res/mipmap-*/ic_launcher.png), icon-512.png (README, store)
and icon-128.rgba (raw RGBA the app's About screen embeds).

    python make-icon.py        (needs Pillow; run from anywhere)
"""

import math
import os

from PIL import Image, ImageDraw, ImageFilter

HERE = os.path.dirname(os.path.abspath(__file__))
S = 1024  # drawn at this size, then scaled down

PADS = [(75, 215, 235), (242, 177, 60), (76, 209, 122), (232, 80, 190)]  # cyan, amber, green, magenta
BT_BLUE = (30, 120, 255)


def lerp(a, b, t):
    return tuple(int(round(x + (y - x) * t)) for x, y in zip(a, b))


def squircle_mask(size, inset, radius):
    m = Image.new("L", (size, size), 0)
    ImageDraw.Draw(m).rounded_rectangle([inset, inset, size - inset, size - inset], radius=radius, fill=255)
    return m


def vertical_gradient(size, top, bottom):
    g = Image.new("RGB", (1, size))
    for y in range(size):
        g.putpixel((0, y), lerp(top, bottom, y / (size - 1)))
    return g.resize((size, size))


def draw():
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))

    # The tile: OpenRig's dark navy, lighter at the top, a faint rim.
    inset, radius = 56, 210
    tile = vertical_gradient(S, (52, 64, 84), (14, 18, 26)).convert("RGBA")
    mask = squircle_mask(S, inset, radius)
    shadow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(shadow).rounded_rectangle([inset, inset + 18, S - inset, S - inset + 18], radius=radius, fill=(0, 0, 0, 150))
    img.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(22)))
    img.paste(tile, (0, 0), mask)
    rim = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(rim).rounded_rectangle([inset + 3, inset + 3, S - inset - 3, S - inset - 3], radius=radius - 3, outline=(255, 255, 255, 38), width=5)
    img.alpha_composite(rim)

    # The controller body: a dark glass panel holding the pads.
    body = [196, 220, 828, 852]
    panel = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    pd = ImageDraw.Draw(panel)
    pd.rounded_rectangle(body, radius=70, fill=(10, 12, 17, 255), outline=(70, 80, 98, 255), width=6)
    img.alpha_composite(panel)

    # Four pads, 2 x 2, each glowing in its colour.
    gap = 36
    x0, y0, x1, y1 = body[0] + 54, body[1] + 54, body[2] - 54, body[3] - 54
    w = (x1 - x0 - gap) / 2
    h = (y1 - y0 - gap) / 2
    for i, col in enumerate(PADS):
        cx = x0 + (i % 2) * (w + gap)
        cy = y0 + (i // 2) * (h + gap)
        r = [cx, cy, cx + w, cy + h]
        lit = i in (0, 3)  # two lit, two dim: it reads as a controller in use
        glow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
        ImageDraw.Draw(glow).rounded_rectangle(r, radius=40, fill=col + ((200 if lit else 70),))
        img.alpha_composite(glow.filter(ImageFilter.GaussianBlur(34 if lit else 18)))
        pad = Image.new("RGBA", (S, S), (0, 0, 0, 0))
        d = ImageDraw.Draw(pad)
        face = col if lit else lerp(col, (16, 18, 24), 0.62)
        d.rounded_rectangle(r, radius=40, fill=face + (255,))
        # A soft highlight across the top of each pad.
        hl = [r[0] + 22, r[1] + 14, r[2] - 22, r[1] + 34]
        d.rounded_rectangle(hl, radius=10, fill=(255, 255, 255, 90 if lit else 26))
        img.alpha_composite(pad)

    # The Bluetooth badge, top right, over the tile's corner.
    bc, br = (S - inset - 150, inset + 150), 112
    badge = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    bd = ImageDraw.Draw(badge)
    bd.ellipse([bc[0] - br - 10, bc[1] - br + 8, bc[0] + br + 10, bc[1] + br + 28], fill=(0, 0, 0, 120))
    badge = badge.filter(ImageFilter.GaussianBlur(14))
    bd = ImageDraw.Draw(badge)
    bd.ellipse([bc[0] - br - 10, bc[1] - br - 10, bc[0] + br + 10, bc[1] + br + 10], fill=(14, 18, 26, 255))
    bd.ellipse([bc[0] - br, bc[1] - br, bc[0] + br, bc[1] + br], fill=BT_BLUE + (255,))
    # The rune: a vertical stroke with two arrow heads, and the two crossing diagonals.
    u = br * 0.36
    cx, cy = bc
    top, bot = (cx, cy - 2.0 * u), (cx, cy + 2.0 * u)
    rt, rb = (cx + 1.15 * u, cy - 1.0 * u), (cx + 1.15 * u, cy + 1.0 * u)
    lt, lb = (cx - 1.15 * u, cy - 1.0 * u), (cx - 1.15 * u, cy + 1.0 * u)
    line = [lt, rb, bot, top, rt, lb]
    bd.line(line, fill=(255, 255, 255, 255), width=int(u * 0.42), joint="curve")
    for p in line:
        rr = u * 0.21
        bd.ellipse([p[0] - rr, p[1] - rr, p[0] + rr, p[1] + rr], fill=(255, 255, 255, 255))
    img.alpha_composite(badge)
    return img


def main():
    img = draw()
    sizes = {"mdpi": 48, "hdpi": 72, "xhdpi": 96, "xxhdpi": 144, "xxxhdpi": 192}
    for name, px in sizes.items():
        d = os.path.join(HERE, "res", f"mipmap-{name}")
        os.makedirs(d, exist_ok=True)
        img.resize((px, px), Image.LANCZOS).save(os.path.join(d, "ic_launcher.png"), optimize=True)
    img.resize((512, 512), Image.LANCZOS).save(os.path.join(HERE, "icon-512.png"), optimize=True)
    small = img.resize((128, 128), Image.LANCZOS)
    with open(os.path.join(HERE, "icon-128.rgba"), "wb") as f:
        f.write(small.tobytes())
    print("icons written")


if __name__ == "__main__":
    main()
