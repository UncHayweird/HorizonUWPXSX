#!/usr/bin/env python3
"""Writes the plain package images in xbox/Assets: a dark background with a light triangle.

Deliberately generic: the port must not use Horizon's (or anyone's) icons (HANDOFF.md, rule 5).
Standard library only. Run from anywhere: python3 xbox/tools/make_assets.py
"""

import struct
import zlib
from pathlib import Path

BACKGROUND = (0x1F, 0x3A, 0x5F)
SHAPE = (0xE8, 0xEE, 0xF4)
ACCENT = (0x5F, 0xA8, 0xD3)

# name: (width, height)
SIZES = {
    "Square44x44Logo.png": (44, 44),
    "Square150x150Logo.png": (150, 150),
    "Wide310x150Logo.png": (310, 150),
    "StoreLogo.png": (50, 50),
    "SplashScreen.png": (620, 300),
}


def inside(px, py, a, b, c):
    def side(p, q, r):
        return (p[0] - r[0]) * (q[1] - r[1]) - (q[0] - r[0]) * (p[1] - r[1])

    d1, d2, d3 = side((px, py), a, b), side((px, py), b, c), side((px, py), c, a)
    has_neg = d1 < 0 or d2 < 0 or d3 < 0
    has_pos = d1 > 0 or d2 > 0 or d3 > 0
    return not (has_neg and has_pos)


def image(width, height):
    size = min(width, height) * 0.62
    cx, cy = width / 2, height / 2 + size * 0.06
    a = (cx, cy - size * 0.55)
    b = (cx - size * 0.55, cy + size * 0.40)
    c = (cx + size * 0.55, cy + size * 0.40)
    # A smaller inner triangle in the accent colour.
    s = 0.45
    ia = (cx, cy - size * 0.55 * s + size * 0.08)
    ib = (cx - size * 0.55 * s, cy + size * 0.40 * s + size * 0.08)
    ic = (cx + size * 0.55 * s, cy + size * 0.40 * s + size * 0.08)
    rows = []
    for y in range(height):
        row = bytearray([0])  # filter: none
        for x in range(width):
            # 2x2 supersampling for smooth edges.
            hits_outer = hits_inner = 0
            for sx in (0.25, 0.75):
                for sy in (0.25, 0.75):
                    p = (x + sx, y + sy)
                    if inside(*p, ia, ib, ic):
                        hits_inner += 1
                    elif inside(*p, a, b, c):
                        hits_outer += 1
            bg = 4 - hits_outer - hits_inner
            pixel = [
                (BACKGROUND[i] * bg + SHAPE[i] * hits_outer + ACCENT[i] * hits_inner) // 4
                for i in range(3)
            ]
            row.extend(pixel)
        rows.append(bytes(row))
    return b"".join(rows)


def png(width, height, raw):
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)  # 8-bit RGB
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def main():
    out = Path(__file__).resolve().parent.parent / "Assets"
    out.mkdir(exist_ok=True)
    for name, (w, h) in SIZES.items():
        (out / name).write_bytes(png(w, h, image(w, h)))
        print(f"wrote {out / name} ({w}x{h})")


if __name__ == "__main__":
    main()
