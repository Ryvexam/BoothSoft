#!/usr/bin/env python3
# SPDX-License-Identifier: CPAL-1.0
# Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
"""Turn raw theme artwork drawn on flat green into BoothSoft assets (dev tool).

Image generators cannot draw transparency, so the Christmas theme's logo and frames
were generated on flat green (themes-src/noel/raw/). This keys the green out with a
soft edge, removes the green spill, then resizes (premultiplied, Lanczos).

usage: key_green.py RAW_DIR OUT_DIR
"""
import os, sys
import numpy as np
from PIL import Image

LOW, HIGH = 70, 190   # "greenness" (G - max(R, B)): below LOW opaque, above HIGH transparent


def key(img):
    a = np.asarray(img.convert('RGB')).astype(np.float32)
    r, g, b = a[..., 0], a[..., 1], a[..., 2]
    greenness = g - np.maximum(r, b)
    alpha = 1 - np.clip((greenness - LOW) / (HIGH - LOW), 0, 1)
    # Spill: where the edge is soft, green above the other channels is the background.
    soft = alpha < 1
    g = np.where(soft, np.minimum(g, np.maximum(r, b) * 1.05), g)
    out = np.dstack([r, g, b, alpha * 255]).clip(0, 255).astype(np.uint8)
    return Image.fromarray(out, 'RGBA')


def resize(img, size):
    # Premultiply so transparent green never bleeds into the edges.
    a = np.asarray(img).astype(np.float32) / 255
    a[..., :3] *= a[..., 3:4]
    pre = Image.fromarray((a * 255).astype(np.uint8), 'RGBA').resize(size, Image.LANCZOS)
    p = np.asarray(pre).astype(np.float32) / 255
    alpha = p[..., 3:4]
    p[..., :3] = np.where(alpha > 0, p[..., :3] / np.maximum(alpha, 1e-6), 0)
    return Image.fromarray((p.clip(0, 1) * 255).astype(np.uint8), 'RGBA')


def main(raw, out):
    os.makedirs(out, exist_ok=True)
    for name, size in (('frame', (1800, 1200)), ('frame-portrait', (1200, 1800))):
        resize(key(Image.open(os.path.join(raw, f'{name}.png'))), size).save(os.path.join(out, f'{name}.png'), optimize=True)
    logo = key(Image.open(os.path.join(raw, 'logo.png')))
    logo = logo.crop(logo.getchannel('A').point(lambda v: 255 if v > 8 else 0).getbbox())
    scale = min(720 / logo.width, 240 / logo.height)
    resize(logo, (round(logo.width * scale), round(logo.height * scale))).save(os.path.join(out, 'logo.png'), optimize=True)
    Image.open(os.path.join(raw, 'background.png')).convert('RGB').resize((1600, 1000), Image.LANCZOS).save(os.path.join(out, 'background.png'), optimize=True)


if __name__ == '__main__':
    main(sys.argv[1], sys.argv[2])
