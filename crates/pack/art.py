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
# The slots on a sheet 2360 wide, by `Gear`. It also has, for slots we may get, a bottle, steed
# armour, a fan, a tower and wings.
ENGRAVINGS = {
    "right": (105, 53, 500, 1000), "left": (655, 53, 500, 1000), "body": (1205, 53, 500, 750),
    "head": (1755, 53, 500, 500), "boots": (1755, 603, 500, 500),
    "neck": (105, 1153, 316, 316), "ring": (471, 1153, 316, 316),
    "rightaccessory": (837, 1153, 316, 316), "leftaccessory": (1203, 1153, 316, 316),
    "garment": (1569, 1153, 316, 316), "steed": (105, 1519, 316, 316),
    "crop": (837, 1519, 316, 316),
}
# On a sheet 440 wide: the box, and whether it is brass to its edge.
ARENA_PARTS = {
    "arena_crest": (126, 28, 188, 17, True),
    "arena_tab": (52, 59, 142, 28, True), "arena_tab_on": (246, 59, 142, 28, True),
    "button_large": (48, 101, 92, 30, True), "button_small": (328, 105, 64, 22, True),
    "portrait": (18, 160, 77, 77, True), "portrait_small": (51, 265, 37, 37, True),
    "arena_first": (113, 145, 100, 106, True), "arena_second": (230, 146, 87, 104, False),
    "arena_third": (335, 146, 87, 104, False),
    "arena_versus": (138, 273, 31, 20, False),
    "button_back": (220, 274, 26, 19, False), "button_start": (297, 274, 26, 19, False),
}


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


def unkey(img, brass=True):
    """Takes the magenta ground out, from half covered texels too."""
    p = np.asarray(img.convert("RGB")).astype(np.float32)
    ground = np.clip((np.minimum(p[..., 0], p[..., 2]) - p[..., 1] - 12) / 215, 0, 1)
    alpha = 1 - ground
    key = np.array([255, 0, 255], np.float32)
    rgb = (p - ground[..., None] * key) / np.maximum(alpha, 0.05)[..., None]
    # The JPEG spreads the key's colour past the edge, where often only brass stands.
    edge = np.clip(blur(ground, 4) * 20, 0, 1)
    if brass:
        for channel, most in ((0, 1.35), (2, 0.8)):
            clean = np.minimum(rgb[..., channel], rgb[..., 1] * most)
            rgb[..., channel] += edge * (clean - rgb[..., channel])
    else:
        spill = np.maximum(np.minimum(rgb[..., 0], rgb[..., 2]) - rgb[..., 1], 0)
        rgb[..., [0, 2]] -= (edge * spill)[..., None]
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


def engravings(img):
    """Things in the dark: what the light misses isn't there."""
    k = img.width / 2360
    for name, (x, y, w, h) in ENGRAVINGS.items():
        side = 316 if w == 316 else 250
        cell = (w // side * 37 * SCALE, h // side * 37 * SCALE)
        box = [v * k for v in (x, y, x + w, y + h)]
        light = np.asarray(img.convert("L").resize(cell, Image.LANCZOS, box=box)).astype(np.float32)
        alpha = np.clip((light - 10) / 60, 0, 1)
        grey = np.clip(light * 1.9, 0, 255)
        yield f"engraving_{name}", picture(np.dstack([grey] * 3), alpha)


def arena_parts(img):
    k = img.width / 440
    ways = {brass: picture(*unkey(img, brass)) for brass in (True, False)}
    for name, (x, y, w, h, brass) in ARENA_PARTS.items():
        box = [v * k for v in (x, y, x + w, y + h)]
        yield name, shrink(ways[brass], (w * SCALE, h * SCALE), box)


def arena_results(img):
    k = img.width / 345
    whole = picture(*unkey(img, False))
    for name, y in (("arena_victory", 9), ("arena_defeat", 180)):
        box = [v * k for v in (20, y, 325, y + 155)]
        yield name, shrink(whole, (305 * SCALE, 155 * SCALE), box)


PAINTED = {f.__name__: f for f in [blue_window, character_window, menu_buttons, engravings,
                                   arena_parts, arena_results]}
# The one a sheet of many is dated by.
FIRST = {"menu_buttons": "menu_empty", "engravings": "engraving_head",
         "arena_parts": "arena_crest", "arena_results": "arena_victory"}


def main():
    names = sys.argv[1:]
    for name in names or [*RESIZED, *PAINTED]:
        path = source(name)
        made = ART / f"{FIRST.get(name, name)}.png"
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
