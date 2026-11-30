#!/usr/bin/env python3
"""Generate the Kōon OS artwork as SVG.

Run branding/render.sh to rebuild the SVG files and render the PNG files.
All lettering is drawn as paths, so the result does not depend on any font.
"""

import math
import pathlib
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
    }
    for frame in range(30):
        files[f"throbber-{frame + 1:04d}.svg"] = throbber(frame)
    for name, content in files.items():
        (out / name).write_text(content, encoding="utf-8")


if __name__ == "__main__":
    main()
