#!/usr/bin/env python3
"""Draw the preview of the Kōon OS Deepin global theme.

Usage: deepin-preview.py <wallpaper.png> <output.png>
Needs Pillow. Called by render.sh with the KoonAurora wallpaper.

The theme is Kōon Dark under glass: a dark, rounded window and a floating,
translucent 46 px dock with the wallpaper blurred behind it, and a compact
Kickoff menu opened above the dock.
"""

import sys

from PIL import Image, ImageDraw, ImageFilter

W, H = 1280, 720
CELL = 3  # supersampling for smooth corners

# KoonDark.colors
WINDOW = (32, 35, 46)
HEADER = (24, 27, 37)
VIEW = (20, 23, 32)
LINE = (58, 63, 84)
VIOLET = (143, 107, 255)
CYAN = (63, 212, 232)

DOCK_HEIGHT = 46


def main():
    wallpaper = Image.open(sys.argv[1]).convert("RGB").resize((W * CELL, H * CELL), Image.LANCZOS)
    base = wallpaper.convert("RGBA")

    def box(values):
        return [round(v * CELL) for v in values]

    def glass(area, radius, tint, edge):
        """Blur the picture under a rounded area and tint it, like KWin's blur."""
        nonlocal base
        crop = base.crop(box(area)).filter(ImageFilter.GaussianBlur(14 * CELL))
        mask = Image.new("L", crop.size, 0)
        ImageDraw.Draw(mask).rounded_rectangle([0, 0, crop.size[0] - 1, crop.size[1] - 1],
                                               radius=radius * CELL, fill=255)
        base.paste(crop, box(area)[:2], mask)
        layer = Image.new("RGBA", base.size, (0, 0, 0, 0))
        ImageDraw.Draw(layer).rounded_rectangle(box(area), radius=radius * CELL, fill=tint,
                                                outline=edge, width=CELL)
        base = Image.alpha_composite(base, layer)

    def solid(draw, area, radius, fill, outline=None):
        draw.rounded_rectangle(box(area), radius=radius * CELL, fill=fill,
                               outline=outline, width=CELL if outline else 0)

    # A Kōon Dark window with rounded corners and the Deepin button order
    # (close, maximise, minimise on the left), with a soft shadow.
    shadow = Image.new("RGBA", base.size, (0, 0, 0, 0))
    ImageDraw.Draw(shadow).rounded_rectangle(box((292, 124, 968, 482)), radius=16 * CELL,
                                             fill=(0, 0, 0, 120))
    base = Image.alpha_composite(base, shadow.filter(ImageFilter.GaussianBlur(12 * CELL)))
    layer = Image.new("RGBA", base.size, (0, 0, 0, 0))
    draw = ImageDraw.Draw(layer)
    solid(draw, (300, 110, 960, 470), 12, WINDOW + (255,), LINE + (255,))
    solid(draw, (301, 111, 959, 156), 12, HEADER + (255,))
    solid(draw, (301, 140, 959, 156), 0, HEADER + (255,))
    for i, color in enumerate(((255, 95, 87), (254, 188, 46), (40, 200, 64))):
        cx = 328 + i * 24
        draw.ellipse(box((cx - 6, 133 - 6, cx + 6, 133 + 6)), fill=color + (255,))
    solid(draw, (316, 170, 944, 454), 8, VIEW + (255,))
    widths = (420, 360, 300, 240)
    for row, width in enumerate(widths):
        accent = VIOLET if row == 0 else LINE
        solid(draw, (336, 192 + row * 62, 336 + width, 212 + row * 62), 6, accent + (255,))
    base = Image.alpha_composite(base, layer)

    # The floating glass dock, centred at the bottom, with a gap to the edge.
    count = 7
    icon, gap = 30, 10
    width = count * icon + (count + 1) * gap + 70  # icons, tray and clock
    left = (W - width) / 2
    top = H - 10 - DOCK_HEIGHT
    glass((left, top, left + width, top + DOCK_HEIGHT), 14, (24, 27, 37, 140),
          (255, 255, 255, 40))

    # A compact Kickoff menu above the dock, also glass.
    menu = (left, top - 12 - 300, left + 280, top - 12)
    glass(menu, 12, (24, 27, 37, 170), (255, 255, 255, 40))

    layer = Image.new("RGBA", base.size, (0, 0, 0, 0))
    draw = ImageDraw.Draw(layer)
    # Search field and entries in the menu.
    solid(draw, (menu[0] + 12, menu[1] + 12, menu[2] - 12, menu[1] + 40), 8, (255, 255, 255, 30))
    for row in range(6):
        y = menu[1] + 54 + row * 38
        draw.ellipse(box((menu[0] + 16, y, menu[0] + 40, y + 24)),
                     fill=(VIOLET if row % 2 else CYAN) + (255,))
        solid(draw, (menu[0] + 52, y + 7, menu[0] + 52 + 150 - row * 12, y + 17), 4,
              (220, 224, 236, 170))

    colors = (VIOLET, (0, 129, 255), CYAN, (255, 170, 60), (72, 200, 120), (230, 90, 120),
              (160, 170, 190))
    icon_top = top + (DOCK_HEIGHT - icon) / 2
    for i in range(count):
        x = left + gap + i * (icon + gap)
        solid(draw, (x, icon_top, x + icon, icon_top + icon), 8, colors[i] + (255,))
    # The launcher is open: a dot under its icon.
    dot = left + gap + icon / 2
    draw.ellipse(box((dot - 2, top + DOCK_HEIGHT - 6, dot + 2, top + DOCK_HEIGHT - 2)),
                 fill=CYAN + (255,))
    # Tray and clock.
    tray = left + gap + count * (icon + gap)
    solid(draw, (tray, top + 18, tray + 14, top + 28), 3, (220, 224, 236, 200))
    solid(draw, (tray + 22, top + 17, tray + 60, top + 29), 4, (220, 224, 236, 200))
    base = Image.alpha_composite(base, layer)

    base.convert("RGB").resize((W, H), Image.LANCZOS).save(sys.argv[2], optimize=True)


if __name__ == "__main__":
    main()
