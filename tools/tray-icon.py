#!/usr/bin/env python3
"""Draws the menu bar icon: Neuron's glyph (three dots joined in a triangle), black on transparent,
36 x 36 pixels for an 18-point menu bar icon on a Retina screen. macOS tints it as a template image.

Plain Python on purpose (no image library needed): `python3 tools/tray-icon.py`
writes `app/src-tauri/icons/tray.png`.
"""

import math
import struct
import zlib
from pathlib import Path

SIZE = 36  # pixels
SCALE = SIZE / 18  # the glyph is drawn on an 18-unit grid, as in the app
SAMPLES = 4  # per pixel side, for anti-aliasing

# The glyph of the popover's logo, on the 18-unit grid.
DOTS = [(9.0, 4.6), (4.2, 13.2), (13.8, 13.2)]
DOT_RADIUS = 2.25
LINE_WIDTH = 1.5


def distance_to_segment(px, py, a, b):
    (ax, ay), (bx, by) = a, b
    dx, dy = bx - ax, by - ay
    t = max(0.0, min(1.0, ((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)))
    return math.hypot(px - (ax + t * dx), py - (ay + t * dy))


def covered(x, y):
    """Whether a point of the 18-unit grid is ink."""
    if any(math.hypot(x - cx, y - cy) <= DOT_RADIUS for cx, cy in DOTS):
        return True
    edges = [(DOTS[0], DOTS[1]), (DOTS[0], DOTS[2]), (DOTS[1], DOTS[2])]
    return any(distance_to_segment(x, y, a, b) <= LINE_WIDTH / 2 for a, b in edges)


def render():
    rows = []
    for py in range(SIZE):
        row = bytearray([0])  # PNG filter type: none
        for px in range(SIZE):
            hits = sum(
                covered((px + (i + 0.5) / SAMPLES) / SCALE, (py + (j + 0.5) / SAMPLES) / SCALE)
                for i in range(SAMPLES)
                for j in range(SAMPLES)
            )
            alpha = round(255 * hits / SAMPLES**2)
            row += bytes([0, 0, 0, alpha])
        rows.append(bytes(row))
    return b"".join(rows)


def png(width, height, raw):
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)  # 8-bit RGBA
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


if __name__ == "__main__":
    out = Path(__file__).resolve().parent.parent / "app" / "src-tauri" / "icons" / "tray.png"
    out.write_bytes(png(SIZE, SIZE, render()))
    print(f"wrote {out}")
