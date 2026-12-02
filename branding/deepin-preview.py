#!/usr/bin/env python3
"""Draw the preview of the Kōon OS Deepin global theme.

Usage: deepin-preview.py <wallpaper.png> <output.png>
Needs Pillow. Called by render.sh with the KoonAurora wallpaper.
"""

import sys

from PIL import Image, ImageDraw

W, H = 1280, 720
CELL = 3  # supersampling for smooth corners


def main():
    wallpaper = Image.open(sys.argv[1]).convert("RGB").resize((W * CELL, H * CELL), Image.LANCZOS)
    layer = Image.new("RGBA", wallpaper.size, (0, 0, 0, 0))
    draw = ImageDraw.Draw(layer)

    def rounded(box, radius, fill, outline=None):
        draw.rounded_rectangle([v * CELL for v in box], radius=radius * CELL, fill=fill,
                               outline=outline, width=CELL if outline else 0)

    # A light window with the Deepin button order (close, maximise, minimise on the left).
    rounded((300, 120, 960, 470), 14, (246, 247, 250, 255))
    rounded((300, 120, 960, 168), 14, (232, 234, 240, 255))
    rounded((300, 150, 960, 168), 0, (232, 234, 240, 255))
    for i, color in enumerate(((255, 95, 87), (254, 188, 46), (40, 200, 64))):
        cx = 330 + i * 26
        draw.ellipse([(cx - 7) * CELL, (144 - 7) * CELL, (cx + 7) * CELL, (144 + 7) * CELL],
                     fill=color + (255,))
    for row in range(4):
        rounded((330, 200 + row * 58, 330 + 420 - row * 40, 224 + row * 58), 8, (210, 214, 224, 255))

    # The floating dock, centred at the bottom.
    count = 6
    size, gap = 44, 12
    width = count * size + (count + 1) * gap
    left = (W - width) / 2
    rounded((left, 626, left + width, 626 + size + 16), 22, (255, 255, 255, 70),
            (255, 255, 255, 110))
    colors = ((0, 129, 255), (63, 212, 232), (143, 107, 255), (255, 170, 60),
              (72, 200, 120), (230, 90, 120))
    for i in range(count):
        x = left + gap + i * (size + gap)
        rounded((x, 634, x + size, 634 + size), 12, colors[i] + (255,))

    out = Image.alpha_composite(wallpaper.convert("RGBA"), layer).convert("RGB")
    out.resize((W, H), Image.LANCZOS).save(sys.argv[2], optimize=True)


if __name__ == "__main__":
    main()
