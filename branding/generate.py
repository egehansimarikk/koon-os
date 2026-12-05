#!/usr/bin/env python3
"""Generate the Kōon OS artwork as SVG, and the text logo for fastfetch.

Run branding/render.sh to rebuild the SVG files and render the PNG files.
All lettering is drawn as paths, so the result does not depend on any font.
"""

import json
import math
import pathlib
import random
import sys

VIOLET = "#8f6bff"
CYAN = "#3fd4e8"
INK = "#eef1fa"
NIGHT = "#0b0e17"


def svg(width, height, body, view=None):
    view = view or f"0 0 {width} {height}"
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" '
        f'viewBox="{view}">\n{body}\n</svg>\n'
    )


def gradient(ident, x1, y1, x2, y2, stops):
    inner = "".join(
        f'<stop offset="{o}" stop-color="{c}" stop-opacity="{a}"/>' for o, c, a in stops
    )
    return (
        f'<linearGradient id="{ident}" gradientUnits="userSpaceOnUse" '
        f'x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}">{inner}</linearGradient>'
    )


# --- logo mark: an "ō" (ring and macron) with a sound wave inside ------------

def mark_body(ident="mark"):
    """The mark on a 512 x 512 canvas."""
    parts = [
        "<defs>"
        + gradient(ident, 90, 460, 430, 60, [(0, VIOLET, 1), (1, CYAN, 1)])
        + "</defs>",
        f'<rect x="136" y="34" width="240" height="44" rx="22" fill="url(#{ident})"/>',
        f'<circle cx="256" cy="300" r="170" fill="none" stroke="url(#{ident})" stroke-width="44"/>',
    ]
    for x, height in zip((172, 214, 256, 298, 340), (52, 118, 188, 118, 52)):
        parts.append(
            f'<rect x="{x - 12}" y="{300 - height / 2}" width="24" height="{height}" '
            f'rx="12" fill="url(#{ident})"/>'
        )
    return "\n".join(parts)


# --- the mark as text, for fastfetch ------------------------------------------

def ascii_logo(columns=36):
    """mark_body() in half blocks: each cell is two square pixels, one above
    the other. $1 and $2 are fastfetch's logo colours (violet, cyan)."""
    left, top, size = 64, 34, 384          # the mark's bounding box and width
    unit = size / columns                  # canvas units per pixel
    rows = math.ceil((492 - top) / unit / 2)
    samples = [(i + 0.5) / 4 for i in range(4)]

    def solid(x, y):
        """The macron (a rounded bar) and the ring."""
        near_x = min(max(x, 158), 354)
        return (x - near_x) ** 2 + (y - 56) ** 2 <= 22 ** 2 or (
            148 <= math.hypot(x - 256, y - 300) <= 192
        )

    def bar(px, py):
        """The sound wave, snapped to whole pixels so the bars stay even."""
        offset = px - columns // 2 + 9
        if not 0 <= offset < 18 or offset % 4 > 1:
            return False
        height = (52, 118, 188, 118, 52)[offset // 4]
        return abs(top + (py + 0.5) * unit - 300) <= height / 2

    def filled(px, py):
        covered = sum(
            solid(left + (px + dx) * unit, top + (py + dy) * unit)
            for dx in samples for dy in samples
        )
        return covered >= len(samples) ** 2 / 2 or bar(px, py)

    lines = []
    for row in range(rows):
        line, colour = "", 0
        for column in range(columns):
            upper, lower = filled(column, 2 * row), filled(column, 2 * row + 1)
            glyph = {(0, 0): " ", (1, 0): "▀", (0, 1): "▄", (1, 1): "█"}[upper, lower]
            if glyph != " ":
                # The same diagonal as the gradient: violet below, cyan above.
                x = left + (column + 0.5) * unit
                y = top + (2 * row + 1) * unit
                wanted = 2 if 340 * (x - 90) - 400 * (y - 460) > 137800 else 1
                if wanted != colour:
                    line, colour = line + f"${wanted}", wanted
            line += glyph
        lines.append(line.rstrip())
    return "\n".join(lines) + "\n"


# --- wordmark "Kōon OS", cap height 140 --------------------------------------

def wordmark_body(color=INK):
    """Return (svg elements, width). Strokes extend 10 units past the geometry."""
    paths = [
        "M0 0 V140", "M76 0 L2 82", "M29 56 L80 140",              # K
        "M107 90 a50 50 0 1 0 100 0 a50 50 0 1 0 -100 0",          # o
        "M119 12 H195",                                            # macron
        "M233 90 a50 50 0 1 0 100 0 a50 50 0 1 0 -100 0",          # o
        "M361 40 V140", "M361 83 a41 43 0 0 1 82 0 V140",          # n
        "M521 70 a64 70 0 1 0 128 0 a64 70 0 1 0 -128 0",          # O
        "M761 21 C750 7 735 0 719 0 C697 0 682 14 682 35 C682 58 703 64 722 70 "
        "C746 77 765 86 765 106 C765 127 746 140 722 140 C704 140 689 132 679 118",  # S
    ]
    drawn = "".join(f'<path d="{d}"/>' for d in paths)
    body = (
        f'<g fill="none" stroke="{color}" stroke-width="19" stroke-linecap="round" '
        f'stroke-linejoin="round">{drawn}</g>'
    )
    return body, 765


def lockup(x, y, scale, color=INK):
    """Mark above wordmark, centred on x, top edge at y."""
    word, word_width = wordmark_body(color)
    mark_size = 360 * scale
    mark_scale = mark_size / 512
    word_scale = 0.62 * scale
    return (
        f'<g transform="translate({x - mark_size / 2} {y}) scale({mark_scale})">'
        f"{mark_body('lockupmark')}</g>"
        f'<g transform="translate({x - word_width * word_scale / 2} '
        f'{y + mark_size + 55 * scale}) scale({word_scale})">{word}</g>'
    )


# --- wallpaper: layered acoustic waves ---------------------------------------

W, H = 3840, 2160


def wave_path(layer, layers):
    """One strand. Strands share an envelope, so they bundle like a wave packet."""
    spread = (layer - (layers - 1) / 2) / layers
    centre = H * 0.615
    points = []
    for x in range(-40, W + 41, 24):
        u = x / W
        envelope = math.exp(-(((u - 0.60) / 0.235) ** 2))
        carrier = math.sin(2 * math.pi * (2.35 * u) + spread * 3.4)
        overtone = 0.32 * math.sin(2 * math.pi * (5.2 * u) - spread * 5.1)
        y = (
            centre
            + (carrier + overtone) * envelope * H * (0.155 - 0.07 * abs(spread))
            + spread * H * 0.085 * (0.25 + envelope)
        )
        points.append(f"{x} {y:.1f}")
    return "M" + " L".join(points)


def wallpaper(with_lockup=False):
    layers = 21
    body = [
        "<defs>",
        gradient("sky", 0, 0, W * 0.55, H,
                 [(0, "#070911", 1), (0.55, NIGHT, 1), (1, "#141a30", 1)]),
        gradient("strand", 0, 0, W, 0,
                 [(0, VIOLET, 0), (0.22, VIOLET, 0.75), (0.58, "#6d9bff", 1),
                  (0.82, CYAN, 0.75), (1, CYAN, 0)]),
        '<radialGradient id="glow" cx="0.5" cy="0.5" r="0.5">'
        f'<stop offset="0" stop-color="#4b3fa8" stop-opacity="0.30"/>'
        '<stop offset="1" stop-color="#4b3fa8" stop-opacity="0"/></radialGradient>',
        '<filter id="soft" x="-5%" y="-40%" width="110%" height="180%">'
        '<feGaussianBlur stdDeviation="16"/></filter>',
        "</defs>",
        f'<rect width="{W}" height="{H}" fill="url(#sky)"/>',
        f'<ellipse cx="{W * 0.60}" cy="{H * 0.615}" rx="{W * 0.36}" ry="{H * 0.34}" fill="url(#glow)"/>',
    ]
    middle = (layers - 1) // 2
    body.append(
        f'<path d="{wave_path(middle, layers)}" fill="none" stroke="url(#strand)" '
        'stroke-width="18" stroke-opacity="0.38" filter="url(#soft)"/>'
    )
    for layer in range(layers):
        distance = abs(layer - middle) / middle
        body.append(
            f'<path d="{wave_path(layer, layers)}" fill="none" stroke="url(#strand)" '
            f'stroke-width="{4.2 - 2.6 * distance:.2f}" '
            f'stroke-opacity="{0.92 - 0.74 * distance:.2f}"/>'
        )
    if with_lockup:
        # Lower right: clear of the login box and the buttons along the bottom.
        body.append(f'<g opacity="0.92">{lockup(W - 360, H - 520, 0.78)}</g>')
    return svg(W, H, "\n".join(body))


# --- more wallpapers ---------------------------------------------------------
#
# Each one is a KDE wallpaper package in usr/share/wallpapers. They stay flat
# and smooth on purpose: noise and photos would make the PNG files many times
# larger.

def radial(ident, stops, cx=0.5, cy=0.5, r=0.5):
    inner = "".join(
        f'<stop offset="{o}" stop-color="{c}" stop-opacity="{a}"/>' for o, c, a in stops
    )
    return f'<radialGradient id="{ident}" cx="{cx}" cy="{cy}" r="{r}">{inner}</radialGradient>'


def blur(ident, deviation):
    # The area covers the whole canvas. Sized from the shape instead, it would
    # leave out thick strokes and cut the blur off in straight lines.
    return (
        f'<filter id="{ident}" filterUnits="userSpaceOnUse" x="-500" y="-500" '
        f'width="{W + 1000}" height="{H + 1000}">'
        f'<feGaussianBlur stdDeviation="{deviation}"/></filter>'
    )


def stars(count, seed, bottom=0.72):
    """Small, mostly faint dots. The seed keeps every render identical."""
    pick = random.Random(seed)
    dots = []
    for _ in range(count):
        x, y = pick.uniform(0, W), pick.uniform(0, H * bottom) ** 1.04
        size = pick.choice((0.9, 1.1, 1.3, 1.6, 2.2))
        opacity = pick.uniform(0.18, 0.85) * (1 - y / (H * bottom)) ** 0.5
        dots.append(f'<circle cx="{x:.0f}" cy="{y:.0f}" r="{size}" opacity="{opacity:.2f}"/>')
    return f'<g fill="{INK}">{"".join(dots)}</g>'


def curve(y, amplitude, waves, phase, step=32):
    points = []
    for x in range(-200, W + 201, step):
        u = x / W
        dy = amplitude * math.sin(2 * math.pi * waves * u + phase)
        dy += amplitude * 0.35 * math.sin(2 * math.pi * waves * 2.3 * u - phase * 1.7)
        points.append(f"{x} {y + dy:.1f}")
    return "M" + " L".join(points)


def aurora():
    bands = [
        (H * 0.36, H * 0.08, 0.9, 0.4, 300, 0.55),
        (H * 0.48, H * 0.06, 1.3, 2.1, 220, 0.45),
        (H * 0.58, H * 0.05, 0.7, 4.0, 180, 0.35),
    ]
    body = [
        "<defs>",
        gradient("sky", 0, 0, 0, H, [(0, "#05070d", 1), (0.6, NIGHT, 1), (1, "#10152b", 1)]),
        gradient("band", 0, 0, W, 0,
                 [(0, VIOLET, 0), (0.25, VIOLET, 1), (0.55, "#6d9bff", 1),
                  (0.85, CYAN, 1), (1, CYAN, 0)]),
        blur("haze", 110),
        "</defs>",
        f'<rect width="{W}" height="{H}" fill="url(#sky)"/>',
        stars(160, 7, bottom=0.45),
    ]
    for y, amplitude, waves, phase, width, opacity in bands:
        body.append(
            f'<path d="{curve(y, amplitude, waves, phase)}" fill="none" stroke="url(#band)" '
            f'stroke-width="{width}" stroke-opacity="{opacity}" filter="url(#haze)"/>'
        )
    for y, amplitude, waves, phase, _, opacity in bands:
        body.append(
            f'<path d="{curve(y, amplitude, waves, phase)}" fill="none" stroke="url(#band)" '
            f'stroke-width="2.5" stroke-opacity="{opacity * 0.7:.2f}"/>'
        )
    return svg(W, H, "\n".join(body))


def horizon():
    cx, cy, r = W / 2, H * 2.05, H * 1.22
    body = [
        "<defs>",
        gradient("sky", 0, 0, 0, H, [(0, "#03050a", 1), (0.7, "#0a0e1c", 1), (1, "#18204a", 1)]),
        gradient("rim", 0, 0, W, 0,
                 [(0.1, VIOLET, 0), (0.35, VIOLET, 1), (0.65, CYAN, 1), (0.9, CYAN, 0)]),
        radial("air", [(0.80, "#4b3fa8", 0), (0.93, "#4b3fa8", 0.35), (1, "#4b3fa8", 0)]),
        blur("glow", 40),
        "</defs>",
        f'<rect width="{W}" height="{H}" fill="url(#sky)"/>',
        stars(520, 45),
        f'<circle cx="{cx}" cy="{cy}" r="{r * 1.12:.0f}" fill="url(#air)"/>',
        f'<circle cx="{cx}" cy="{cy}" r="{r:.0f}" fill="#06080f"/>',
        f'<circle cx="{cx}" cy="{cy}" r="{r:.0f}" fill="none" stroke="url(#rim)" '
        'stroke-width="70" stroke-opacity="0.55" filter="url(#glow)"/>',
        f'<circle cx="{cx}" cy="{cy}" r="{r:.0f}" fill="none" stroke="url(#rim)" stroke-width="5"/>',
    ]
    return svg(W, H, "\n".join(body))


def rings():
    cx, cy = W * 0.66, H * 0.56
    body = [
        "<defs>",
        gradient("sky", 0, 0, W, H, [(0, "#06080f", 1), (0.6, NIGHT, 1), (1, "#111733", 1)]),
        gradient("ring", cx - 1400, cy + 1400, cx + 1400, cy - 1400,
                 [(0, VIOLET, 1), (1, CYAN, 1)]),
        radial("core", [(0, "#4b3fa8", 0.35), (1, "#4b3fa8", 0)]),
        "</defs>",
        f'<rect width="{W}" height="{H}" fill="url(#sky)"/>',
        f'<circle cx="{cx}" cy="{cy}" r="900" fill="url(#core)"/>',
    ]
    for index in range(16):
        radius = 150 * 1.24 ** index
        body.append(
            f'<circle cx="{cx}" cy="{cy}" r="{radius:.0f}" fill="none" stroke="url(#ring)" '
            f'stroke-width="{max(1.5, 6 - index * 0.32):.1f}" '
            f'stroke-opacity="{max(0.06, 0.85 - index * 0.055):.2f}"/>'
        )
    for x, height in zip((-84, -42, 0, 42, 84), (52, 118, 188, 118, 52)):
        body.append(
            f'<rect x="{cx + x - 12}" y="{cy - height / 2}" width="24" height="{height}" '
            'rx="12" fill="url(#ring)"/>'
        )
    return svg(W, H, "\n".join(body))


def spectrum():
    bars, base = 72, H * 0.80
    pitch = W / bars
    body = [
        "<defs>",
        gradient("sky", 0, 0, 0, H, [(0, "#05070d", 1), (0.75, NIGHT, 1), (1, "#0d1124", 1)]),
        gradient("bar", 0, base, 0, base - H * 0.5, [(0, VIOLET, 1), (1, CYAN, 1)]),
        radial("glow", [(0, "#4b3fa8", 0.30), (1, "#4b3fa8", 0)]),
        "</defs>",
        f'<rect width="{W}" height="{H}" fill="url(#sky)"/>',
        f'<ellipse cx="{W / 2}" cy="{base}" rx="{W * 0.55}" ry="{H * 0.35}" fill="url(#glow)"/>',
    ]
    for index in range(bars):
        u = (index + 0.5) / bars
        level = (
            0.55 * math.exp(-(((u - 0.30) / 0.16) ** 2))
            + 0.75 * math.exp(-(((u - 0.62) / 0.12) ** 2))
            + 0.12 * (1 + math.sin(u * 41))
        )
        height = H * 0.04 + H * 0.42 * level
        x = index * pitch + pitch * 0.22
        width = pitch * 0.56
        body.append(
            f'<rect x="{x:.1f}" y="{base - height:.1f}" width="{width:.1f}" '
            f'height="{height:.1f}" rx="{width / 2:.1f}" fill="url(#bar)" opacity="0.88"/>'
        )
        body.append(
            f'<rect x="{x:.1f}" y="{base + 18:.1f}" width="{width:.1f}" '
            f'height="{height * 0.22:.1f}" rx="{width / 2:.1f}" fill="url(#bar)" opacity="0.10"/>'
        )
    return svg(W, H, "\n".join(body))


def minimal():
    size = 340
    body = [
        "<defs>",
        radial("sky", [(0, "#171c33", 1), (0.6, NIGHT, 1), (1, "#06080f", 1)], r=0.75),
        "</defs>",
        f'<rect width="{W}" height="{H}" fill="url(#sky)"/>',
        f'<g opacity="0.9" transform="translate({W / 2 - size / 2} {H / 2 - size * 0.6}) '
        f'scale({size / 512})">{mark_body("minimalmark")}</g>',
    ]
    return svg(W, H, "\n".join(body))


def dusk():
    """The light one."""
    layers = 15
    middle = (layers - 1) // 2
    body = [
        "<defs>",
        gradient("sky", 0, 0, W * 0.3, H,
                 [(0, "#e4defd", 1), (0.55, "#f1e2f3", 1), (1, "#fde6d8", 1)]),
        gradient("strand", 0, 0, W, 0,
                 [(0, "#5b3fd6", 0), (0.25, "#5b3fd6", 0.75), (0.6, "#4b6fe0", 0.9),
                  (0.85, "#1f9fb5", 0.75), (1, "#1f9fb5", 0)]),
        "</defs>",
        f'<rect width="{W}" height="{H}" fill="url(#sky)"/>',
    ]
    for layer in range(layers):
        distance = abs(layer - middle) / middle
        body.append(
            f'<path d="{wave_path(layer, layers)}" fill="none" stroke="url(#strand)" '
            f'stroke-width="{4.0 - 2.4 * distance:.2f}" '
            f'stroke-opacity="{0.75 - 0.6 * distance:.2f}"/>'
        )
    return svg(W, H, "\n".join(body))


# Package folder, wallpaper, English name, Turkish name.
WALLPAPERS = [
    ("KoonAurora", aurora, "Kōon Aurora", "Kōon Kutup Işığı"),
    ("KoonHorizon", horizon, "Kōon Horizon", "Kōon Ufuk"),
    ("KoonRings", rings, "Kōon Rings", "Kōon Halkalar"),
    ("KoonSpectrum", spectrum, "Kōon Spectrum", "Kōon Spektrum"),
    ("KoonMinimal", minimal, "Kōon Minimal", "Kōon Sade"),
    ("KoonDusk", dusk, "Kōon Dusk", "Kōon Alacakaranlık"),
]


# --- GRUB theme --------------------------------------------------------------
#
# The background is a flat colour, the same as the boot splash, so GRUB and
# Plymouth look like one screen. Fonts are made from Noto Sans at build time
# (files/scripts/koon-grub-theme.sh).

def grub_logo():
    return svg(305, 240, lockup(152.5, 3, 0.45))


def grub_box(prefix, fill, fill_opacity, stroke, stroke_opacity):
    """A rounded box cut into the nine pieces GRUB stretches to any size."""
    shape = (
        f'<rect x="0.5" y="0.5" width="20" height="20" rx="9.5" fill="{fill}" '
        f'fill-opacity="{fill_opacity}" stroke="{stroke}" stroke-opacity="{stroke_opacity}"/>'
    )
    pieces = {
        "nw": (0, 0, 10, 10), "n": (10, 0, 1, 10), "ne": (11, 0, 10, 10),
        "w": (0, 10, 10, 1), "c": (10, 10, 1, 1), "e": (11, 10, 10, 1),
        "sw": (0, 11, 10, 10), "s": (10, 11, 1, 10), "se": (11, 11, 10, 10),
    }
    return {
        f"{prefix}_{name}.svg": svg(w, h, shape, view=f"{x} {y} {w} {h}")
        for name, (x, y, w, h) in pieces.items()
    }


# --- boot splash -------------------------------------------------------------

def plymouth_watermark():
    return svg(420, 330, lockup(210, 4, 0.62))


def throbber(frame, frames=30):
    """Five level bars. The motion repeats cleanly after the last frame."""
    body = [
        "<defs>" + gradient("bar", 0, 48, 96, 0, [(0, VIOLET, 1), (1, CYAN, 1)]) + "</defs>"
    ]
    for index in range(5):
        phase = 2 * math.pi * frame / frames - index * 0.85
        height = 10 + 36 * (0.5 + 0.5 * math.sin(phase))
        body.append(
            f'<rect x="{14 + index * 15}" y="{(48 - height) / 2:.2f}" width="8" '
            f'height="{height:.2f}" rx="4" fill="url(#bar)"/>'
        )
    return svg(96, 48, "\n".join(body))


def avatar():
    body = (
        f'<circle cx="256" cy="256" r="256" fill="{NIGHT}"/>'
        f'<g transform="translate(76 72) scale(0.703)">{mark_body()}</g>'
    )
    return svg(512, 512, body)


def main():
    out = pathlib.Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    files = {
        "wallpaper.svg": wallpaper(),
        "login-background.svg": wallpaper(with_lockup=True),
        "koon-os-logo.svg": svg(512, 512, mark_body()),
        "plymouth-watermark.svg": plymouth_watermark(),
        "avatar.svg": avatar(),
        "logo.txt": ascii_logo(),
    }
    for frame in range(30):
        files[f"throbber-{frame + 1:04d}.svg"] = throbber(frame)
    for folder, draw, _, _ in WALLPAPERS:
        files[f"{folder}.svg"] = draw()
    files["grub-logo.svg"] = grub_logo()
    files.update(grub_box("select", VIOLET, 0.22, VIOLET, 0.65))
    files.update(grub_box("terminal_box", "#121726", 0.96, "#2a3050", 1))
    for folder, _, name, name_tr in WALLPAPERS:
        metadata = {
            "KPlugin": {
                "Id": folder,
                "Name": name,
                "Name[tr]": name_tr,
                "Authors": [{"Name": "Kōon OS"}],
            }
        }
        files[f"{folder}.metadata.json"] = json.dumps(metadata, ensure_ascii=False, indent=4) + "\n"
    for name, content in files.items():
        (out / name).write_text(content, encoding="utf-8")


if __name__ == "__main__":
    main()
