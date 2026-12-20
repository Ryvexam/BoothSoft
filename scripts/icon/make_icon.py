#!/usr/bin/env python3
# SPDX-License-Identifier: CPAL-1.0
# Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
"""Build the application icon files from the raw artwork (dev tool).

The icon was generated with the Codex CLI on flat green (branch `claude/icon-raw`,
assets/icon-src/raw/icon.png). This keys the green out and writes:
  assets/icon/boothsoft.png      1024x1024, README and macOS .icns source
  assets/icon/boothsoft-256.png  window icon, embedded in the executable (src/app.rs)
  assets/icon/boothsoft.ico      Windows executables (build.rs), 16 to 256 px

usage: make_icon.py RAW_ICON_PNG
"""
import os, sys
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(HERE), 'theme-art'))
from key_green import key, resize  # noqa: E402
from PIL import Image

OUT = os.path.join(os.path.dirname(os.path.dirname(HERE)), 'assets', 'icon')


def main(raw):
    os.makedirs(OUT, exist_ok=True)
    icon = key(Image.open(raw))
    # The rounded square's edge: drop the faint green-tinted fringe left by the generator.
    alpha = icon.getchannel('A').point(lambda v: 0 if v < 24 else v)
    icon.putalpha(alpha)
    icon = icon.crop(alpha.getbbox())
    side = max(icon.size)
    square = Image.new('RGBA', (side, side), (0, 0, 0, 0))
    square.paste(icon, ((side - icon.width) // 2, (side - icon.height) // 2))
    big = resize(square, (1024, 1024))
    big.save(os.path.join(OUT, 'boothsoft.png'), optimize=True)
    resize(big, (256, 256)).save(os.path.join(OUT, 'boothsoft-256.png'), optimize=True)
    sizes = [16, 24, 32, 48, 64, 128, 256]
    big.save(os.path.join(OUT, 'boothsoft.ico'), sizes=[(s, s) for s in sizes])


if __name__ == '__main__':
    main(sys.argv[1])
