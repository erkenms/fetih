"""Finishes our own art: `sources` (as painted, beside `art` in iCloud Drive) into `art`, at
the size the client draws it on 4K. `build/tools/venv/bin/python crates/pack/art.py [NAME...]`
makes what is older than its source, or the ones named; then `pack files` ships them.

A painting made over a client picture was given to the model on a canvas; its box here is
where that picture lies on it, so the copy keeps the client's own coordinates, four texels
to one of its pixels.
"""

import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

ART = (Path(__file__).parents[2] / "art").resolve()
SOURCES = ART.parent / "sources"
SCALE = 4

# Only made smaller, to this size.
RESIZED = {
    "feathers": (2048, 2048),
    "leaves": (1280, 1280),
    "nobility_button": (864, 288),
    "nobility_main": (960, 1056),
    "nobility_right": (536, 487),
    "orb_frame": (1024, 1024),
}
# On the sheet, four a row.
BUTTONS = ["status", "items", "quest", "trade", "team", "arena", "social",
           "peace", "pk", "pk_team", "capture", "empty"]
BUTTON = (51, 49)


def source(name):
    found = [p for p in SOURCES.iterdir() if p.name.split(".")[0] == name]
    if len(found) != 1:
        sys.exit(f"{len(found)} sources named {name} in {SOURCES}")
    return found[0]


def shrink(img, size, box=None):
    """Premultiplied, so what's transparent doesn't darken the edges."""
    return img.convert("RGBa").resize(size, Image.LANCZOS, box=box).convert("RGBA")


def blur(a, sigma):
    reach = 3 * sigma
    weights = np.exp(-np.arange(-reach, reach + 1) ** 2 / (2 * sigma**2))
    for axis in (0, 1):
        ends = [(reach, reach) if i == axis else (0, 0) for i in (0, 1)]
        wide = np.pad(a, ends, "edge")
        n = a.shape[axis]
        a = sum(w * wide.take(range(i, i + n), axis) for i, w in enumerate(weights / weights.sum()))
    return a.astype(np.float32)


def unkey(img):
    """Takes the magenta ground out, from half covered texels too."""
    p = np.asarray(img.convert("RGB")).astype(np.float32)
    ground = np.clip((np.minimum(p[..., 0], p[..., 2]) - p[..., 1] - 12) / 215, 0, 1)
    alpha = 1 - ground
    key = np.array([255, 0, 255], np.float32)
    rgb = (p - ground[..., None] * key) / np.maximum(alpha, 0.05)[..., None]
    # The JPEG spreads the key's colour past the edge; only brass stands there.
    edge = np.clip(blur(ground, 4) * 20, 0, 1)
    for channel, most in ((0, 1.35), (2, 0.8)):
        brass = np.minimum(rgb[..., channel], rgb[..., 1] * most)
        rgb[..., channel] += edge * (brass - rgb[..., channel])
    return np.clip(rgb, 0, 255), alpha


def inside(shape, box, soft):
    """1 well inside `box`, down to 0 at its edge."""
    x0, y0, x1, y1 = box
    y, x = np.mgrid[0:shape[0], 0:shape[1]]
    return np.clip(np.minimum.reduce([x - x0, y - y0, x1 - x, y1 - y]) / soft, 0, 1)[..., None]


def relight(rgb, box, gain):
    """The client's own colours, so new windows stand beside the old: the blue in `box` by
    `gain`, and the brass yellower."""
    blue = np.clip((rgb[..., 2] - rgb[..., 0] - 4) / 16, 0, 1)[..., None]
    brass = np.clip((rgb[..., 0] - rgb[..., 2] - 4) / 16, 0, 1)[..., None]
    rgb = rgb * (1 + blue * inside(rgb.shape, box, 4) * (np.array(gain, np.float32) - 1))
    return np.clip(rgb * (1 + brass * (np.array([1.14, 1.13, 1.0], np.float32) - 1)), 0, 255)


def picture(rgb, alpha):
    return Image.fromarray(np.dstack([rgb, alpha * 255]).round().astype(np.uint8), "RGBA")


def blue_window(img):
    rgb, alpha = unkey(img)
    rgb = relight(rgb, (302, 209, 1207, 2551), (1.14, 1.19, 1.24))
    yield "blue_window", shrink(picture(rgb, alpha), (204 * SCALE, 507 * SCALE),
                                (246.75, 77.4, 1265.25, 2609.2))


def character_window(img):
    rgb, alpha = unkey(img)
    # The silk's dragon has the stairs of the client's texels: rounded off, and its weave
    # laid back over it.
    x0, y0, x1, y1 = 358, 334, 1288, 2362
    silk = rgb[y0:y1, x0:x1].copy()
    light = silk @ np.array([0.3, 0.59, 0.11], np.float32)
    fine = light - blur(light, 2)
    figure = blur(light, 5)
    dark, bright = np.percentile(light, 15), np.percentile(light, 85)
    middle = (dark + bright) / 2
    k = np.clip((figure - middle) / 9 + 0.5, 0, 1)
    k = k * k * (3 - 2 * k)
    ground = silk[light < middle - 6].mean(0)
    thread = silk[light > middle + 6].mean(0)
    # As faint as the client's: what lies on it has to be read.
    thread = ground + (thread - ground) * 0.7
    woven = ground + k[..., None] * (thread - ground)
    woven = woven + np.clip(fine, -3, 3)[..., None] * 0.6
    whole = inside(light.shape, (8, 8, light.shape[1] - 9, light.shape[0] - 9), 24)
    rgb[y0:y1, x0:x1] = silk + whole * (woven - silk)
    rgb = relight(rgb, (349, 324, 1300, 2371), (1.22, 1.2, 1.22))
    yield "character_window", shrink(picture(rgb, alpha), (266 * SCALE, 552 * SCALE),
                                     (143.4, 69.7, 1386.9, 2650.3))


def menu_buttons(img):
    w, h = BUTTON[0] * SCALE, BUTTON[1] * SCALE
    # The frame's cut corners.
    c, big = 4 * SCALE * 4, (w * 4, h * 4)
    mask = Image.new("L", big)
    r, b = big[0] - 1, big[1] - 1
    ImageDraw.Draw(mask).polygon(
        [(c, 0), (r - c, 0), (r, c), (r, b - c), (r - c, b), (c, b), (0, b - c), (0, c)], 255)
    mask = mask.resize((w, h), Image.LANCZOS)
    for i, name in enumerate(BUTTONS):
        x, y = i % 4 * 584 + 59.5, i // 4 * 584 + 68.5
        button = shrink(img.convert("RGBA"), (w, h), (x, y, x + 465.4, y + 447.1))
        button.putalpha(mask)
        yield f"menu_{name}", button


PAINTED = {f.__name__: f for f in [blue_window, character_window, menu_buttons]}


def main():
    names = sys.argv[1:]
    for name in names or [*RESIZED, *PAINTED]:
        path = source(name)
        if name in RESIZED:
            first = name
        else:
            first = "menu_empty" if name == "menu_buttons" else name
        made = ART / f"{first}.png"
        if not names and made.exists() and made.stat().st_mtime >= path.stat().st_mtime:
            continue
        img = Image.open(path)
        if name in RESIZED:
            out = [(name, shrink(img.convert("RGBA"), RESIZED[name]))]
        else:
            out = PAINTED[name](img)
        for key, picture in out:
            picture.save(ART / f"{key}.png")
            print(key, *picture.size)


main()
