#!/usr/bin/env python3
"""Writes the package images in xbox/Assets: Sunset's synthwave triangle.

A triangle "sun" in a yellow-to-pink gradient with stripes cut through its lower half, on a
neon horizon over a magenta perspective grid, on a deep purple night. The splash screen and the
wide tile also spell SUNSET in pixel letters. Edges fade to BACKGROUND, the manifest's
BackgroundColor, so the splash image sits on the screen without a visible box.

Deliberately our own: the port must not use Horizon's (or anyone's) icons (HANDOFF.md, rule 5).
Standard library only. Run from anywhere: python3 xbox/tools/make_assets.py
"""

import math
import struct
import zlib
from pathlib import Path

BACKGROUND = (0x1A, 0x0B, 0x2E)  # keep equal to BackgroundColor in AppxManifest.game.xml
SUN = [(0.0, (0xFF, 0xE1, 0x4D)), (0.5, (0xFF, 0x8C, 0x2A)), (1.0, (0xFF, 0x2A, 0x8A))]
GLOW = (0xC0, 0x1C, 0x8C)
GRID = (0xE0, 0x30, 0xFF)
HORIZON = (0x3A, 0xF0, 0xFF)
TEXT = [(0.0, (0x8A, 0xF6, 0xFF)), (0.5, (0xFF, 0xFF, 0xFF)), (1.0, (0xFF, 0x4F, 0xC8))]

# name: (width, height, with the name spelled out)
SIZES = {
    "Square44x44Logo.png": (44, 44, False),
    "Square150x150Logo.png": (150, 150, False),
    "Wide310x150Logo.png": (310, 150, True),
    "StoreLogo.png": (50, 50, False),
    "SplashScreen.png": (620, 300, True),
}

FONT = {
    "S": [".####", "#....", "#....", ".###.", "....#", "....#", "####."],
    "U": ["#...#", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
    "N": ["#...#", "##..#", "#.#.#", "#..##", "#...#", "#...#", "#...#"],
    "E": ["#####", "#....", "#....", "####.", "#....", "#....", "#####"],
    "T": ["#####", "..#..", "..#..", "..#..", "..#..", "..#..", "..#.."],
}


def ramp(stops, t):
    t = min(max(t, 0.0), 1.0)
    for (t0, c0), (t1, c1) in zip(stops, stops[1:]):
        if t <= t1:
            f = (t - t0) / (t1 - t0)
            return tuple(a + (b - a) * f for a, b in zip(c0, c1))
    return stops[-1][1]


def mix(base, color, amount):
    amount = min(max(amount, 0.0), 1.0)
    return tuple(a + (b - a) * amount for a, b in zip(base, color))


class Scene:
    def __init__(self, width, height, named):
        self.w, self.h = width, height
        self.cx = width / 2
        if named:
            self.horizon, top = height * 0.56, height * 0.07
            # Letters 5x7 with one column between them; the word spans half the width at most.
            self.cell = min(width * 0.5 / 35, height * 0.26 / 7)
            self.text_top = height * 0.66
            self.text_left = self.cx - self.cell * 35 / 2 + self.cell / 2
        else:
            self.horizon, top = height * 0.68, height * 0.14
            self.cell = 0
        self.tri_top = top
        self.tri_half = (self.horizon - top) * 0.62
        # The pixel size lines are drawn at, so the smallest icons stay crisp.
        self.line = max(height / 150, 0.7)

    def sun(self, x, y):
        """The triangle's colour at (x, y), or None outside it or in a stripe."""
        if not (self.tri_top <= y <= self.horizon):
            return None
        t = (y - self.tri_top) / (self.horizon - self.tri_top)
        if abs(x - self.cx) > self.tri_half * t:
            return None
        # Stripes in the lower half, thicker towards the horizon.
        if t > 0.5:
            band = (t - 0.5) / 0.5 * 4  # four stripes
            gap = 0.12 + 0.3 * (band / 4)
            if band % 1 < gap:
                return None
        return ramp(SUN, t)

    def grid(self, x, y):
        """How strongly a grid line covers (x, y), below the horizon."""
        depth = y - self.horizon
        if depth <= 0:
            return 0.0
        floor = self.h - self.horizon
        z = floor / depth  # 1 at the bottom edge, growing towards the horizon
        lines = 0.0
        # Horizontal lines: evenly spaced in depth, so they bunch up towards the horizon.
        spacing = 0.55
        phase = (z / spacing) % 1
        width_z = self.line * z * z / floor / spacing * 1.2
        if phase < width_z or phase > 1 - width_z:
            lines = 1.0
        # Lines running to the vanishing point.
        lane = (x - self.cx) / depth * floor / (self.h * 0.30)
        if abs(lane - round(lane)) * depth / floor * self.h * 0.30 < self.line * 0.6:
            lines = 1.0
        fade = min(1.0, depth / (floor * 0.4)) ** 2  # thin out into a haze at the horizon
        side = 1 - min(1.0, abs(x - self.cx) / (self.w * 0.5)) ** 2
        bottom = min(1.0, (floor - depth) / (floor * 0.25))
        return lines * (0.12 + 0.88 * fade) * side * bottom

    def letter(self, x, y):
        if not self.cell:
            return None
        row = math.floor((y - self.text_top) / self.cell)
        col = math.floor((x - self.text_left) / self.cell)
        if not (0 <= row < 7 and 0 <= col < 35) or col % 6 == 5:
            return None
        if FONT["SUNSET"[col // 6]][row][col % 6] != "#":
            return None
        return ramp(TEXT, (y - self.text_top) / (self.cell * 7))

    def shadow(self, x, y):
        """A dark drop behind the letters so they read over the grid."""
        d = self.cell * 0.45
        return self.letter(x - d, y - d) is not None

    def color(self, x, y):
        glow = math.exp(
            -(((x - self.cx) / (self.w * 0.30)) ** 2) - ((y - self.horizon) / (self.h * 0.30)) ** 2
        )
        c = mix(BACKGROUND, GLOW, glow * 0.55)
        c = mix(c, GRID, self.grid(x, y))
        if abs(y - self.horizon) < self.line * 0.9:
            c = mix(c, HORIZON, 1 - min(1.0, abs(x - self.cx) / (self.w * 0.48)) ** 3)
        sun = self.sun(x, y)
        if sun is not None:
            c = sun
        if self.cell and self.shadow(x, y):
            c = mix(c, (0x0B, 0x02, 0x18), 0.85)
        text = self.letter(x, y)
        if text is not None:
            c = text
        if self.cell:
            # Fade to the background over the outer pixels, so the splash has no visible box.
            edge = (min(x, self.w - x, y, self.h - y) - 2) / (self.h * 0.06)
            c = mix(BACKGROUND, c, edge)
        return c


def image(width, height, named):
    scene = Scene(width, height, named)
    samples = [(i + 0.5) / 3 for i in range(3)]  # 3x3 supersampling for smooth edges
    rows = []
    for y in range(height):
        row = bytearray([0])  # filter: none
        for x in range(width):
            total = [0.0, 0.0, 0.0]
            for sy in samples:
                for sx in samples:
                    for i, v in enumerate(scene.color(x + sx, y + sy)):
                        total[i] += v
            row.extend(round(v / len(samples) ** 2) for v in total)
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
    for name, (w, h, named) in SIZES.items():
        raw = image(w, h, named)
        # The splash image sits on BackgroundColor: its edges must be that colour exactly.
        stride = 1 + w * 3
        edge = [raw[y * stride + 1 + x * 3 : y * stride + 4 + x * 3] for y in (0, h - 1) for x in range(w)]
        edge += [raw[y * stride + 1 + x * 3 : y * stride + 4 + x * 3] for y in range(h) for x in (0, w - 1)]
        assert name != "SplashScreen.png" or all(p == bytes(BACKGROUND) for p in edge), name
        (out / name).write_bytes(png(w, h, raw))
        print(f"wrote {out / name} ({w}x{h})")


if __name__ == "__main__":
    main()
