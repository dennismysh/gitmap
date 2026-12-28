#!/usr/bin/env python3
"""Draw resources/dmg-background.png, the animated background of the DMG window.

It is an animated PNG because Finder plays those (and GIFs, but not WebP) as a
window background, and unlike a GIF it can say that it is for a Retina display.

Needs Pillow and the Inter font: scripts/dmg-background.py [path to Inter-Medium.otf]
"""

import math
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

FONT = sys.argv[1] if len(sys.argv) > 1 else "/usr/share/fonts/opentype/inter/Inter-Medium.otf"
OUTPUT = Path(__file__).resolve().parent.parent / "resources/dmg-background.png"

SCALE = 2  # Retina
WIDTH, HEIGHT = 600, 400
FPS = 25

# The same grid as the app: 7 days high, 14pt cells, 3pt apart, 3pt corners
CELL, PITCH, CORNER = 14, 17, 3
CENTER_X, CENTER_Y = 300, 200
COLUMNS = range(-18, 19)
ROWS = range(-3, 4)

# Must match the icon positions given to create-dmg in release.yml
GITMAP, APPLICATIONS = -9, 9  # columns, so 147pt and 453pt
LABEL_Y, LABEL_WIDTH, LABEL_HEIGHT = 269, 104, 20

BACKGROUND = (13, 17, 23)
EMPTY = (22, 27, 34)
GREEN = (57, 211, 83)
TEXT = (230, 237, 243)
# With a background picture, Finder writes the icon names in black even in dark
# mode, so they need something light behind them
LABEL = (139, 148, 158)

# The arrow: each cell's column and row, and its brightness
ARROW = {(column, 0): 0.45 + 0.55 * (column + 4) / 8 for column in range(-4, 5)}
for column, reach in ((2, 2), (3, 1)):
    for row in range(-reach, reach + 1):
        ARROW[column, row] = ARROW[column, 0]

HOLD = 1.0  # seconds the finished arrow stands still
SEND = 0.55  # the arrow leaves towards Applications
RIPPLE_START, RIPPLE = 0.4, 1.0  # and lands there
FILL_START, FILL = 1.3, 0.75  # then a new one grows out of GitMap
MOVING = FILL_START + FILL


def smooth(x):
    x = min(max(x, 0.0), 1.0)
    return x * x * (3 - 2 * x)


def brightness(column, row, t):
    """How green a cell is, 0 to 1, `t` seconds after the arrow starts to move."""
    level = 0.0
    if (column, row) in ARROW:
        along = (column + 4) / 8
        gone = smooth((t - along * (SEND - 0.25)) / 0.25)
        back = smooth((t - FILL_START - along * (FILL - 0.25)) / 0.25)
        level = ARROW[column, row] * (1 - gone + back)

    progress = (t - RIPPLE_START) / RIPPLE
    if 0 < progress < 1:
        distance = math.hypot(column - APPLICATIONS, row)
        radius = 1.5 + 7 * (1 - (1 - progress) ** 2)
        ring = max(0.0, 1 - abs(distance - radius) / 1.6)
        level = max(level, 0.9 * smooth(ring) * (1 - progress))
    return level


def mask(width, height, radius):
    """An antialiased rounded rectangle, sized in points."""
    big = Image.new("L", (width * SCALE * 4, height * SCALE * 4))
    ImageDraw.Draw(big).rounded_rectangle(
        (0, 0, big.width - 1, big.height - 1), radius * SCALE * 4, fill=255
    )
    return big.resize((width * SCALE, height * SCALE), Image.Resampling.LANCZOS)


def paste_centered(image, color, shape, x, y):
    left = round(x * SCALE - shape.width / 2)
    top = round(y * SCALE - shape.height / 2)
    image.paste(color, (left, top, left + shape.width, top + shape.height), shape)


def main():
    cell = mask(CELL, CELL, CORNER)
    still = Image.new("RGB", (WIDTH * SCALE, HEIGHT * SCALE), BACKGROUND)
    label = mask(LABEL_WIDTH, LABEL_HEIGHT, LABEL_HEIGHT // 2)
    for column in (GITMAP, APPLICATIONS):
        paste_centered(still, LABEL, label, CENTER_X + column * PITCH, LABEL_Y)
    ImageDraw.Draw(still).text(
        (CENTER_X * SCALE, 84 * SCALE),
        "Drag GitMap to Applications",
        fill=TEXT,
        font=ImageFont.truetype(FONT, 19 * SCALE),
        anchor="mm",
    )

    def frame(t):
        image = still.copy()
        for column in COLUMNS:
            for row in ROWS:
                level = brightness(column, row, t)
                color = tuple(round(a + (b - a) * level) for a, b in zip(EMPTY, GREEN))
                paste_centered(
                    image, color, cell, CENTER_X + column * PITCH, CENTER_Y + row * PITCH
                )
        return image

    # Finder shows every frame for as long as the first, so standing still takes
    # repeated frames. Pillow would merge identical ones, so change one corner
    # pixel by an invisible amount in every other one.
    #
    # The first frame is the finished arrow, which is all that a Mac that
    # doesn't play the animation will show.
    frames = [frame(max(0, i / FPS - HOLD)) for i in range(round((HOLD + MOVING) * FPS))]
    for image in frames[1 : round(HOLD * FPS) + 1 : 2]:
        image.putpixel((0, 0), tuple(c + 1 for c in BACKGROUND))
    frames[0].save(
        OUTPUT,
        save_all=True,
        append_images=frames[1:],
        duration=1000 // FPS,
        loop=0,
        dpi=(72 * SCALE, 72 * SCALE),
        optimize=True,
    )
    with Image.open(OUTPUT) as saved:
        assert saved.n_frames == len(frames), "Pillow merged frames, so Finder would stall"
    print(f"{OUTPUT}: {len(frames)} frames, {OUTPUT.stat().st_size // 1024} KB")


if __name__ == "__main__":
    main()
