"""Finishes our own art: `sources` (as painted, beside `art` in iCloud Drive) into `art`, at
the size the client draws it on 4K. `build/tools/venv/bin/python crates/pack/art.py [NAME...]`
makes what is older than its source, or the ones named; then `pack files` ships them.

A part repainted from one of the client's pictures also goes back into it, as `art/over`'s
copy of that picture, which `pack ui` takes instead of upscaling the client's.

A painting made over a client picture was given to the model on a canvas; its box here is
where that picture lies on it, so the copy keeps the client's own coordinates, four texels
to one of its pixels.
"""

import sys
from pathlib import Path

import numpy as np
import font
from PIL import Image, ImageDraw, ImageFilter

ART = (Path(__file__).parents[2] / "art").resolve()
SOURCES = ART.parent / "sources"
CLIENT = Path(__file__).parents[2] / "build/originals"
ORIGINALS = CLIENT / "mac/data"
SCALE = 4
# Sheets of letters, made into fonts, and how far they lean for each step up.
LETTERS = {"letters_places": 0.22, "letters_serif": 0, "letters_class_names": 0.2}

# Only made smaller, to this size.
RESIZED = {
    "dragon": (2048, 2048),
    "feathers": (2048, 2048),
    "leaves": (1280, 1280),
    "login_sky": (2688, 1512),
    "nobility_button": (864, 288),
    "nobility_main": (960, 1056),
    "nobility_right": (536, 487),
    "orb_frame": (1024, 1024),
}
# In the sign-in sky: its middle and how far it reaches.
MOON = (665, 438, 207)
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
    "portrait": (18, 160, 77, 77, True), "portrait_small": (51, 265, 37, 37, True),
    "arena_first": (113, 145, 100, 106, True), "arena_second": (230, 146, 87, 104, False),
    "arena_third": (335, 146, 87, 104, False),
    "arena_versus": (138, 273, 31, 20, False),
    "button_back": (220, 274, 26, 19, False), "button_start": (297, 274, 26, 19, False),
}

# On a sheet 2048 wide: where the client's picture starts, how much it was enlarged, and what
# of it to keep, in its own pixels.
HERO_PARTS = {
    "hero_dragon": (40, 20, 2.6, (0, 0, 494, 140)),
    "hero_dragons": (40, 410, 2.6, (0, 0, 320, 74)),
    "hero_panel": (40, 640, 2.6, (0, 0, 508, 98)),
}

INTERFACE = "data/interface/style01/"
# On their sheet, three a row; the last two aren't square.
EMBLEMS = ["subclass_martial_artist", "subclass_warlock", "subclass_chi_master", "subclass_sage",
           "subclass_apothecary", "subclass_performer", "subclass_wrangler", "silver", "study"]

# Sheets given to the model: their width, then for each part where it lies, how much it was
# enlarged, and its size in the client's pixels.
SHEETS = {
    "hud_frames": (2752, {
        "path_menu": (1360, 90, 7, 189, 106),
        "path_button": (1360, 1010, 9, 82, 27), "experience": (1360, 1360, 12, 107, 10),
    }),
    "hud_icons": (2048, {
        "walk": (56, 140, 10, 40, 38), "run": (568, 140, 10, 40, 38),
        "view": (1100, 160, 10, 36, 34), "broadcast_scroll": (1591, 187, 13, 31, 22),
        "zoom_in": (112, 850, 16, 18, 20), "zoom_out": (624, 850, 16, 18, 20),
        "chat_face": (1120, 850, 16, 20, 20), "hero_marker": (1672, 890, 20, 12, 12),
        "chat_slider": (165, 1430, 13, 14, 40), "quiver": (598, 1430, 10, 34, 52),
        "chat_hide": (1168, 1494, 14, 16, 28), "chat_more": (1632, 1522, 16, 20, 21),
    }),
    "window_frames": (2752, {
        "dialogue_frame": (97, 218, 10, 120, 110), "meander_frame": (1394, 138, 10, 126, 126),
    }),
    "blessing_window": (2048, {"blessing_window": (138, 134, 4, 443, 445)}),
    "tabs_buttons": (2752, {
        **{f"tab_{name}{on}": (x, y, 10, 40, 39)
           for name, x in (("status", 36), ("equipment", 472), ("tree", 908),
                           ("alternate", 1344), ("subclass", 1780))
           for on, y in (("", 109), ("_on", 663))},
        "booth_quit": (2216, 54, 10, 50, 50), "booth_open": (2216, 608, 10, 50, 50),
        "swap_to_main": (196, 1162, 10, 31, 32), "swap_to_alternate": (702, 1162, 10, 31, 32),
        "round": (1208, 1227, 10, 19, 19), "round_up": (1594, 1227, 10, 19, 19),
        "round_down": (1980, 1227, 10, 19, 19), "round_plus": (2366, 1227, 10, 19, 19),
    }),
    "small_icons": (2048, {
        "emotion": (181, 264, 15, 18, 18), "history": (632, 256, 15, 21, 19),
        "blacklist": (1128, 249, 15, 19, 20),
        "leader": (638, 828, 15, 19, 18),
        "save": (116, 1444, 15, 22, 19), "clear": (562, 1437, 15, 20, 20),
        "tick": (1319, 1482, 15, 14, 14),
        "slider_knob": (1645, 1399, 15, 19, 25),
    }),
}
# Two sets of ten on `digits`, five a row; the client's pictures of them.
DIGITS = [f"{INTERFACE}{of}/{n}.dds" for of in ("stall", "arena/num") for n in range(10)]
# Painted darker than the client's, and the power that lights them again.
DARK = {23: 0.84, 34: 0.78}
# Those with purple hair or caps, near the ground's magenta.
PURPLE = {4, 11, 32, 36}
# The client's NPC faces, by its files' numbers, four a row on `npc_faces` and those after it.
NPC_FACES = [
    [1, 6, 7, 15, 24, 25, 30, 34, 37, 41, 64, 73],
    [2, 3, 4, 5, 8, 9, 10, 11, 12, 13, 14, 16],
    [17, 18, 19, 20, 21, 22, 23, 26, 27, 28, 29, 31],
    [32, 33, 35, 36, 38, 39, 40, 42, 43, 44, 45, 46],
    [47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58],
    [59, 60, 61, 62, 63, 65, 66, 67, 68, 69, 70, 71],
    [72, 74, 215, 217, 218, 253, 254, 255, 256, 257, 321, 355],
]
# Beside a name, five a row on `flower_marks`: the most given, a few, one.
MARKS = ["rr", "ly", "tp", "wr", "today"]
# The light round the most given, yellow round a few; roses have none.
HALO = {"ly": (70, 200, 235), "tp": (255, 130, 90), "wr": (60, 200, 110)}
# Where the most given glitters, in the client's pixels.
STARS = [(6, 6), (26, 9), (28, 22), (9, 25)]
# Four a row on `small_parts`, as `FITTED`; those of brass or wood to the edge.
SMALL = ["scroll_close", "scroll_help", "scroll_back", "scroll_next",
         "versus", "gem_online", "booth_sign", "feather"]
# Brass to the edge, which the key's magenta may have reddened.
BRASS = {"hud_frames", "window_frames", "tabs_buttons"}
# On blue, seven a row.
CARDS = ["none", "commoner", "guard", "nobility", "uncle", "marquis", "father", "infante",
         "infanta", "flowers", "gifts", "free_flower", "free_kiss", "counter_kill", "disarmed",
         "stunned", "slowed", "azure_shield", "defensive_stance", "shadow", "spark",
         "lucky_moon", "lucky_knot"]

# The client's pictures our parts go back into: where in the first, and those of its other
# states, which get ours in the same light. Sizes are the first's.
CHAT = INTERFACE + "chatsystem/"
PIC = "data/pic/"
OVER = {
    "walk": ((0, 0), ["data/main/runchk1.dds"]), "run": ((0, 0), ["data/main/runchk2.dds"]),
    "view": ((0, 0), ["data/main/npcequip.dds", "data/main/npcequipclick.dds"]),
    "zoom_in": ((0, 0), ["data/main/minibtn1.dds", "data/main/minibtn1click.dds"]),
    "zoom_out": ((0, 0), ["data/main/minibtn2.dds", "data/main/minibtn2click.dds"]),
    "chat_face": ((0, 0), ["data/main/talkbtnact.dds", "data/main/talkbtnactclick.dds"]),
    "chat_slider": ((0, 0), ["data/main/sliderline.dds"]),
    "hero_marker": ((2, 2), ["data/minimap/hero0.tga"]),
    "quiver": ((0, 0), ["data/pic/arrow.dds"]),
    "broadcast_scroll": ((0, 0), ["data/main/ad_query.dds", "data/main/ad_queryclick.dds"]),
    "chat_hide": ((0, 0), [CHAT + "csconceal.dds", CHAT + "csconcealclick.dds"]),
    "chat_more": ((0, 0), [CHAT + "csmore.dds", CHAT + "csmoreclick.dds"]),
    "emotion": ((0, 2), [CHAT + "csemotion.bmp", CHAT + "csemotionclick.bmp"]),
    "history": ((1, 2), [CHAT + "csdialog.bmp", CHAT + "csdialogclick.bmp"]),
    "blacklist": ((2, 1), [CHAT + "csblacklist.bmp", CHAT + "csblacklistclick.bmp"]),
    "leader": ((0, 1), ["data/main/captainpic.dds"]),
    "tick": ((0, 0), ["data/interface/auction/fitpic.dds"]),
    "slider_knob": ((3, 2), [f"data/interface/automatic/sliderbtn{s}.dds"
                             for s in ("normal", "emboss", "click")]),
    "booth_quit": ((0, 0), ["data/main/xpskilltype2.dds"]),
    "booth_open": ((0, 0), ["data/main/xpskilltype3.dds"]),
    "swap_to_main": ((0, 0), [f"data/main/swapmainsbtn{s}.dds" for s in ("normal", "click")]),
    "swap_to_alternate": ((0, 0), [f"data/main/usemainsbtn{s}.dds" for s in ("normal", "click")]),
    "round": ((0, 0), ["data/main/taskanswerbtn.dds", "data/main/taskanswerbtnclick.dds"]),
    "round_up": ((0, 0), ["data/main/friendbtnup.dds", "data/main/friendbtnupclick.dds",
                             "data/main/queryskillbtnu.dds", "data/main/queryskillbtnuclick.dds"]),
    "round_down": ((0, 0), ["data/main/friendbtndown.dds", "data/main/friendbtndownclick.dds",
                               "data/main/queryskillbtnd.dds", "data/main/queryskillbtndclick.dds"]),
    "round_plus": ((0, 0), [INTERFACE + f"task/plusbtn{s}.dds" for s in ("normal", "click")]),
    "path_button": ((0, 0), [INTERFACE + f"path/path_auto-{i}.dds" for i in (1, 2, 3)]),
    "blessing_window": ((0, 0), ["data/interface/complex/godblessbg.dds"]),
    **{f"tab_{name}{on}": ((0, 0), [f"data/main/{old[bool(on)]}.dds"])
       for name, old in (("status", ("queryrolebtn", "queryrolebtnclick")),
                         ("equipment", ("querymissionbtn", "querymissionbtnclick")),
                         ("tree", ("queryskillbtn", "queryskillbtnclick")),
                         ("alternate", ("standbybtnnormal", "standbybtnclick")),
                         ("subclass", ("queryfitprobtnnormal", "queryfitprobtnclick")))
       for on in ("", "_on")},
    **{f"node_ring_{i}": ((9, 8), [f"data/interface/jianghu/ballframe{i}.dds"])
       for i in (1, 3, 4, 5, 6)},
    **{f"node_orb_{i:02}": ((4, 4), [INTERFACE + f"skillball/skillballpic{i:02}.dds"])
       for i in range(1, 17)},
    **{f"kill_{c}": ((0, 0), [f"c3/effect/countb/countb{'z' if c == 'cut' else c}.dds"])
       for c in [*"0123456789", "cut"]},
}
# The skills' icons, five a row on `skills_1` to `skills_5`: 50 a side in the client's pictures,
# whose frames differ a little. The first is empty, for a word. Path of Shadow's, 11620, is
# still the client's.
SKILLS = [f"data/main/{name}.dds" for name in """
    xpskilltype0 bless magicskilltype1000 magicskilltype1001 magicskilltype1002
    magicskilltype11030 magicskilltype11040 magicskilltype11070 magicskilltype11100 magicskilltype11110
    magicskilltype11120 magicskilltype11130 magicskilltype11160 magicskilltype11170 magicskilltype11180
    magicskilltype11190 magicskilltype11200 magicskilltype11230 magicskilltype11590 magicskilltype11600
    magicskilltype11620 magicskilltype11650 magicskilltype11660 magicskilltype11670 magicskilltype11960
    magicskilltype11980 magicskilltype11990 magicskilltype12070 magicskilltype12080 magicskilltype12090
    magicskilltype12110 skill10 skill10310 skill10311 skill10313
    skill10315 skill10381 skill10395 skill10400 skill10405
    skill10410 skill10415 skill10420 skill10421 skill10422
    skill10423 skill10424 skill10425 skill10430 skill10435
    skill10470 skill10490 skill11 skill11000 skill11005
    skill11140 skill13 skill18 skill19 skill2
    skill20 skill22 skill23 skill24 skill26
    skill27 skill28 skill29 skill3 skill30000
    skill31 skill33 skill34 skill36 skill39
    skill7 skill7001 skill7002 skill7003 skill8
    skill9 xpskilltype1015 xpskilltype1020 xpskilltype10390 xpskilltype11050
    xpskilltype11060 xpskilltype11610 xpskilltype11970""".split()]
SKILLS += [f"data/main3/skill{n}.dds" for n in (6000, 6001, 6002, 6003, 6004, 6010, 6011)]
KEPT = "data/main/magicskilltype11620.dds"
# The client's Dash is a word too; ours is a symbol.
SKILLS.append("data/main/magicskilltype1051.dds")

# As large as the client's lies in its own picture; those with other states as in `OVER`.
FITTED = {
    **{f"scroll_{name}": [f"{INTERFACE}checontribute/{old}{s}.dds"
                          for s in ("normal", "emboss", "click")]
       for name, old in (("close", "close"), ("help", "help"),
                         ("back", "leftarrowhead"), ("next", "rightarrowhead"))},
    "versus": INTERFACE + "arena/vslpic.dds", "booth_sign": INTERFACE + "stall/numbg.dds",
    "feather": "data/itemminicon/711383.dds",
    "ranking_close": [INTERFACE + "exercise/exerciseclose.dds",
                      INTERFACE + "exercise/exercisecloseclick.dds"],
    "card_flowers": "data/interface/flower/girlflower2.dds",
    "card_gifts": "data/interface/mangiftarrange/presentico.dds",
    "card_free_kiss": PIC + "flykiss/flykiss.dds",
    "card_counter_kill": PIC + "ninja/scapegoatskill.dds",
    "card_disarmed": PIC + "fears/fears.dds", "card_stunned": PIC + "giddy/giddy.dds",
    "card_slowed": PIC + "speedmove/lowermove.dds",
    "card_azure_shield": PIC + "bodycare/bodycare.dds",
    "card_defensive_stance": PIC + "reshipment/reshipment.dds",
    "card_shadow": PIC + "killer/killer.dds", "card_spark": PIC + "meteorflash/meteorflash.dds",
    "card_commoner": PIC + "contribute/knighticon_pm.dds",
    "card_lucky_moon": "c3/effect/lucky/1.dds", "card_lucky_knot": "c3/effect/lucky/2.dds",
    **{f"card_{name}": INTERFACE + f"nobility/nob_{name}32.dds"
       for name in ("guard", "nobility", "uncle", "marquis", "father", "infante", "infanta")},
}
# A rank's card is the empty one with its pendant.
RANKS = {"xj": "guard", "zj": "nobility", "bj": "uncle", "hj": "marquis", "gj": "father",
         "w": "infante", "vw": "infanta"}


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
        ends = [(reach, reach) if i == axis else (0, 0) for i in range(a.ndim)]
        wide = np.pad(a, ends, "edge")
        n = a.shape[axis]
        a = sum(w * wide.take(range(i, i + n), axis) for i, w in enumerate(weights / weights.sum()))
    return a.astype(np.float32)


def rimless(rgb, alpha, channel, least=0):
    """The key leaves too much of `channel` along the cut: there it's no stronger beside the
    other two than in the art just inside, or than `least` of them."""
    pair = np.delete(rgb, channel, 2)
    others = pair.max(2)
    within = (blur(alpha, 3) > 0.995).astype(np.float32)
    share = blur(rgb[..., channel] * within, 8) / np.maximum(blur(others * within, 8), 1)
    known = blur(within, 8) > 0.01
    edge = np.clip(blur(1 - alpha, 3) * 20, 0, 1) * known
    # White stays white.
    most = np.maximum(others * np.maximum(share, least), pair.min(2))
    capped = np.minimum(rgb[..., channel], most)
    rgb[..., channel] += edge * (capped - rgb[..., channel])
    return rgb


def unkey(img, brass=True, purple=False):
    """Takes the magenta ground out, from half covered texels too. `purple`: the art has some,
    so only what stands by the ground may be of it."""
    p = np.asarray(img.convert("RGB")).astype(np.float32)
    ground = np.clip((np.minimum(p[..., 0], p[..., 2]) - p[..., 1] - 12) / 215, 0, 1)
    if purple:
        ground *= blur((ground > 0.85).astype(np.float32), 2) > 0.02
    alpha = 1 - ground
    key = np.array([255, 0, 255], np.float32)
    rgb = (p - ground[..., None] * key) / np.maximum(alpha, 0.05)[..., None]
    # The JPEG spreads the key's colour past the edge, where often only brass stands.
    edge = np.clip(blur(ground, 4) * 20, 0, 1)
    if brass:
        rgb[..., 1] += edge * (np.minimum(rgb[..., 1], rgb[..., 0] * 0.9) - rgb[..., 1])
        for channel, most in ((0, 1.35), (2, 0.8)):
            clean = np.minimum(rgb[..., channel], rgb[..., 1] * most)
            rgb[..., channel] += edge * (clean - rgb[..., channel])
    else:
        spill = np.maximum(np.minimum(rgb[..., 0], rgb[..., 2]) - rgb[..., 1], 0)
        rgb[..., [0, 2]] -= (edge * spill)[..., None]
    return rimless(np.clip(rgb, 0, 255), alpha, 1, 1), alpha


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


def client(name):
    return Image.open(ORIGINALS / name).convert("RGBA")


def hero_frame(img):
    k = img.width / 2048
    rgb, alpha = unkey(img)
    # The panel's fields as dark as the client's.
    y, x = np.mgrid[0:img.height, 0:img.width] / k
    field = (x > 580) & (x < 980) & (y > 725) & (y < 885)
    blue = np.clip((rgb[..., 2] - rgb[..., 0] - 4) / 16, 0, 1) * field
    rgb *= 1 - 0.45 * blue[..., None]
    whole = picture(rgb, alpha)
    for name, (x, y, times, (x0, y0, x1, y1)) in HERO_PARTS.items():
        box = [(at + v * times) * k for at, v in ((x, x0), (y, y0), (x, x1), (y, y1))]
        yield name, shrink(whole, ((x1 - x0) * SCALE, (y1 - y0) * SCALE), box)

    k = img.width / 2000
    for name, box, size in (("hero_button", (60, 1054, 554, 1180), (120, 30)),
                            ("hero_button_on", (666, 1054, 1160, 1180), (120, 30)),
                            ("hero_field", (44, 1280, 666, 1375), (160, 24))):
        part = shrink(whole, (size[0] * SCALE, size[1] * SCALE), [v * k for v in box])
        if name != "hero_field":
            # Drawn at any width with a word on it: its weave made even and faint.
            p = np.asarray(part).astype(np.float32).copy()
            edge = 7 * SCALE
            cloth = p[edge:-edge, edge:-edge, :3]
            cloth += (np.median(cloth, 1, keepdims=True) - cloth) * 0.75
            part = Image.fromarray(p.round().astype(np.uint8), "RGBA")
        yield name, part
    rod = picture(*unkey(img, False))
    yield "hero_rod", shrink(rod, (103 * SCALE, 699 * SCALE), [v * k for v in (1659, 98, 1851, 1394)])

    # The bars, a piece as wide as twenty of the pattern's repeats: the client's shades, each
    # row's own, without the blocks of its JPEG.
    trim = shrink(img, (240 * SCALE, 11 * SCALE), [v * k for v in (60, 932, 1233, 974)])
    # Every repeat the same, or the pieces' ends would show.
    repeats = np.asarray(trim).reshape(11 * SCALE, 20, 12 * SCALE, 4)
    trim = Image.fromarray(np.tile(np.median(repeats, 1).astype(np.uint8), (1, 20, 1)), "RGBA")
    for name, original, top in (("hero_bar_up", "login/image398.png", 80),
                                ("hero_bar_down", "login/image399.png", 32)):
        rows = np.median(np.asarray(client(original)), axis=1).astype(np.float32)
        solid = rows[:, 3] > 250
        rows[~solid, :3] = 0
        shades = np.stack([np.interp((np.arange(len(rows) * SCALE) + 0.5) / SCALE - 0.5,
                                     np.arange(len(rows)), c) for c in rows.T], 1)
        bar = np.repeat(shades[:, None], 240 * SCALE, 1).round().astype(np.uint8)
        bar = Image.fromarray(bar, "RGBA")
        bar.paste(trim, (0, top * SCALE))
        yield name, bar

    # The stroke under a class's name, where none of the names are written, and the red seal
    # without its words.
    names = [np.asarray(client(f"role/image{i}.png")).astype(np.float32)
             for i in (87, 103, 114, 125, 136, 147)]
    light = np.max([n[..., :3].min(2) * n[..., 3] / 255 for n in names], 0)
    stroke = blur(np.pad(light, 6), 3)
    stroke = Image.fromarray(np.clip(stroke, 0, 255).astype(np.uint8), "L")
    stroke = stroke.resize((stroke.width * 2, stroke.height * 2), Image.BICUBIC)
    name = Image.new("RGBA", stroke.size, (255, 253, 236, 0))
    name.putalpha(stroke)
    yield "hero_name", name
    seal = client("role/chooseyourclass.png").crop((9, 13, 100, 59))
    clear = np.asarray(seal).copy()
    clear[6:-6, 6:-6] = 0
    seal = Image.fromarray(clear, "RGBA")
    yield "hero_seal", shrink(seal, (seal.width * SCALE, seal.height * SCALE))


def paper(img):
    """The silk's own colour behind the ink, as it would be without it."""
    small = img.resize((253, 142), Image.LANCZOS).filter(ImageFilter.MaxFilter(15))
    small = blur(np.asarray(small).astype(np.float32), 7)
    small = Image.fromarray(np.clip(small, 0, 255).astype(np.uint8))
    return np.asarray(small.resize(img.size, Image.BICUBIC)).astype(np.float32)


def landscape_right(img):
    """The scroll's two halves in one, which meet in the mist: the painting's ink, which the
    model drew darker, thinned to the client's, on the client's silk."""
    base = Image.open(ORIGINALS / "role/scrollbg.jpg").convert("RGB")
    times, half = 2.5, 1013
    size, at = (round(half * times), round(570 * times)), round(853 * times)
    whole = np.zeros((size[1], at + size[0], 3), np.float32)
    for part, x in ((Image.open(source("landscape_left")), 0), (img, 853)):
        part = part.convert("RGB").resize(size, Image.LANCZOS)
        old = base.crop((x, 0, x + half, 570)).resize(size, Image.BICUBIC)
        silk = paper(old)
        ink, was = (-np.log(np.clip(np.asarray(i).astype(np.float32), 1, 255) / p)
                    for i, p in ((part, paper(part)), (old, silk)))
        # The silk's grain, which the model drew as worms, is fainter than any line.
        depth = np.abs(ink.mean(2, keepdims=True) - np.median(ink))
        ink = np.median(ink) + (ink - np.median(ink)) * (0.45 + 0.55 * np.clip(depth / 0.12, 0, 1))
        made = silk * np.exp(-ink * was.mean() / ink.mean())
        seam = np.ones(size[0], np.float32)
        if x:
            seam[:size[0] - at] = np.linspace(0, 1, size[0] - at)
            place = whole[:, at:]
        else:
            place = whole[:, :size[0]]
        place += (made - place) * seam[None, :, None]
    yield "hero_landscape", Image.fromarray(np.clip(whole, 0, 255).round().astype(np.uint8))


def tree_sky(img):
    """The night over the mountains without its moon, and by itself the sign-in sky's, the same
    but larger, which hangs in the tree's middle."""
    rgb = np.asarray(img.convert("RGB").resize((2048, 2048), Image.LANCZOS)).astype(np.float32)
    at, halo = (1024, 1025), 360
    y, x = np.mgrid[0:2048, 0:2048]
    far = np.hypot(x - at[0], y - at[1])
    # More of the Milky Way it hangs before, from up along it.
    along = np.roll(rgb, (430, 430), (0, 1))
    hole = np.clip((halo - far) / 130, 0, 1)[..., None]
    night = rgb + (along - rgb) * hole * hole * (3 - 2 * hole)
    yield "tree_sky", picture(night[:1240], np.ones((1240, 2048)))
    moon, half = MOON[2], 512
    rgb = Image.open(source("login_sky")).convert("RGB")
    rgb = rgb.crop([MOON[0] - half, MOON[1] - half, MOON[0] + half, MOON[1] + half])
    y, x = np.mgrid[0:2 * half, 0:2 * half] + 0.5 - half
    far = np.hypot(x, y)
    disc = np.clip(moon - far + 0.5, 0, 1)
    glow = 0.34 * np.clip((half - far) / (half - moon), 0, 1) ** 2.6
    over = np.array([150, 176, 205]) * (1 - disc[..., None]) + np.asarray(rgb) * disc[..., None]
    yield "tree_moon", picture(over, np.maximum(disc, glow))


def lift(whole, box):
    """A thing in `box` with the soft shadow it throws on the window under it."""
    thing = np.asarray(whole.crop([round(v) for v in box])).astype(np.float32)
    k = 2
    under = np.pad(blur(thing[..., 3], 3 * k), ((2 * k, 0), (2 * k, 0)))[:-2 * k, :-2 * k] * 0.55
    over = thing[..., 3:] / 255
    alpha = thing[..., 3] + under * (1 - over[..., 0])
    rgb = thing[..., :3] * thing[..., 3:] / np.maximum(alpha, 1)[..., None]
    return picture(rgb, alpha / 255)


def subclass_emblems(img):
    """Nine on grey, three a row: the emblems, the ingots of a sum of silver, and the badge of
    study points."""
    cell = img.width / 3
    ground = np.abs(np.asarray(img.convert("RGB")).astype(int) - 128).max(2) < 14
    ground = Image.fromarray((ground * 255).astype(np.uint8), "L").copy()
    ImageDraw.floodfill(ground, (2, 2), 128)
    alpha = Image.fromarray(((np.asarray(ground) != 128) * 255).astype(np.uint8), "L")
    alpha = alpha.filter(ImageFilter.MinFilter(5)).filter(ImageFilter.GaussianBlur(1))
    whole = img.convert("RGBA")
    whole.putalpha(alpha)
    for i, name in enumerate(EMBLEMS):
        x, y = i % 3 * cell, i // 3 * cell
        one = whole.crop([round(v) for v in (x, y, x + cell, y + cell)])
        box = one.getchannel("A").point(lambda a: 255 * (a > 128)).getbbox()
        one = one.crop(box)
        width = {"silver": 38, "study": 24}.get(name, 49) * SCALE
        height = round(width * one.height / one.width) if name in ("silver", "study") else width
        yield name, shrink(one, (width, height))


def ranking_board(img):
    k = img.width / 2048
    whole = picture(*unkey(img))
    box = [v * k for v in (120, 50, 120 + 502 * 3.6, 50 + 462 * 3.6)]
    yield "ranking_board", shrink(whole, (502 * SCALE, 462 * SCALE), box)
    for name, x in (("ranking_button", 130), ("ranking_button_on", 640)):
        box = [v * k for v in (x, 1840, x + 87 * 5, 1840 + 22 * 5)]
        # The one held down is pink, too near the ground's magenta for `brass`.
        sheet = whole if x == 130 else picture(*unkey(img, False))
        part = np.asarray(shrink(sheet, (87 * SCALE, 22 * SCALE), box)).copy()
        # Drawn at any width: nothing but the rows' own shades between its ends.
        cloth = part[3 * SCALE:-3 * SCALE, 3 * SCALE:-3 * SCALE]
        cloth[:] = np.median(cloth, 1, keepdims=True)
        yield name, Image.fromarray(part, "RGBA")
    for name, x in (("ranking_back", 1200), ("ranking_next", 1440), ("ranking_close", 1680)):
        box = [v * k for v in (x - 10, 1830, x + 110, 1950)]
        yield name, shrink(whole, (24 * SCALE, 24 * SCALE), box)


def flowers(img):
    """On blue, for the magenta is a petal's."""
    k = img.width / 2752
    p = np.asarray(img.convert("RGB")).astype(np.float32)
    ground = np.clip((p[..., 2] - p[..., :2].max(2) - 12) / 215, 0, 1)
    rgb = (p - ground[..., None] * np.array([0, 0, 255])) / np.maximum(1 - ground, 0.05)[..., None]
    edge = np.clip(blur(ground, 3) * 20, 0, 1)
    rgb[..., 2] -= edge * np.maximum(rgb[..., 2] - rgb[..., :2].max(2), 0)
    whole = picture(rimless(np.clip(rgb, 0, 255), 1 - ground, 2), 1 - ground)
    for i, name in enumerate(("rose", "orchid", "lily", "tulip")):
        x = i * 688
        for corner, at, size in (("top", (x, 16), (352, 400)), ("bottom", (x + 90, 820), (258, 354))):
            box = [v * k for v in (*at, at[0] + size[0] * 1.95, at[1] + size[1] * 1.95)]
            part = whole.crop([round(v) for v in box])
            # The tip of its neighbour's vine.
            part.paste((0, 0, 0, 0), (0, 0, 10, part.height))
            part = lift(part, (0, 0, *part.size))
            yield f"flowers_{name}_{corner}", shrink(part, (size[0] * 2, size[1] * 2))


def gifts_heart(img):
    k = img.width / 2752
    whole = picture(*unkey(img, False))
    for name, (x, y), (w, h) in (("gifts_top", (30, 130), (285, 470)),
                                 ("gifts_bottom", (2230, 330), (180, 320)),
                                 ("heart", (810, 200), (512, 420))):
        box = [v * k for v in (x, y, x + w * 2.7, y + h * 2.7)]
        yield name, shrink(lift(whole, box), (w * 2, h * 2))


def sheet(name):
    def cut(img):
        width, parts = SHEETS[name]
        k = img.width / width
        whole = picture(*unkey(img, name in BRASS))
        for part, (x, y, times, w, h) in parts.items():
            box = [v * k for v in (x, y, x + w * times, y + h * times)]
            if name == "window_frames":
                # Its pieces repeat, so exactly as large as painted.
                near = [round(v) for v in (box[0] - 30, box[1] - 30, box[2] + 30, box[3] + 30)]
                ink = whole.crop(near).getchannel("A").point(lambda a: 255 * (a > 128)).getbbox()
                box = [ink[0] + near[0], ink[1] + near[1], ink[2] + near[0], ink[3] + near[1]]
            yield part, shrink(whole, (w * SCALE, h * SCALE), box)
    return cut


def flood(img, reach, soft):
    """What the flat ground does not reach from the corner."""
    p = np.asarray(img.convert("RGB")).astype(int)
    ground = np.abs(p - np.median(p[:20, :20].reshape(-1, 3), 0)).max(2) < reach
    ground = Image.fromarray((ground * 255).astype(np.uint8), "L").copy()
    ImageDraw.floodfill(ground, (2, 2), 128)
    alpha = Image.fromarray(((np.asarray(ground) != 128) * 255).astype(np.uint8), "L")
    alpha = alpha.filter(ImageFilter.MinFilter(soft)).filter(ImageFilter.GaussianBlur(1))
    whole = img.convert("RGBA")
    whole.putalpha(alpha)
    return whole


def status_cards(img):
    k = img.width / 2752
    whole = flood(img, 90, 5)
    # The pendants' rings and the knot's loops have the ground in them.
    p = np.asarray(img.convert("RGB")).astype(np.float32)
    clear = np.asarray(whole).copy()
    clear[p[..., 2] > p[..., :2].max(2) + 60, 3] = 0
    ring = Image.fromarray(clear, "RGBA")
    red = np.clip((p[..., 0] - p[..., 2] + 100) / 140, 0, 1)
    knot = picture(np.dstack([p[..., 0], p[..., 1], np.minimum(p[..., 2], p[..., 0] * 0.4)]), red)
    for i, name in enumerate(CARDS):
        x, y = (196 + i % 7 * 393) * k, (192 + i // 7 * 384) * k
        one = {"lucky_knot": knot}.get(name, ring if name in RANKS.values() else whole)
        one = one.crop([round(v) for v in (x - 185 * k, y - 185 * k, x + 185 * k, y + 185 * k)])
        one = one.crop(one.getchannel("A").point(lambda a: 255 * (a > 128)).getbbox())
        # A quarter of the client's 25 pixels each, however the model framed it.
        side = 25 * SCALE
        by = side / max(one.size)
        one = shrink(one, (round(one.width * by), round(one.height * by)))
        card = Image.new("RGBA", (side, side))
        card.paste(one, ((side - one.width) // 2, (side - one.height) // 2))
        yield f"card_{name}", card


RINGS = {1: (201, 154), 3: (816, 154), 4: (1431, 154), 5: (157, 731), 6: (728, 731)}


def tree_nodes(img):
    k = img.width / 2048
    # The rings' holes, which the ground doesn't reach either.
    whole = np.asarray(flood(img, 24, 5)).copy()
    y, x = np.mgrid[0:img.height, 0:img.width] / k
    for at in RINGS.values():
        whole[np.hypot(x - at[0] - 207, y - at[1] - 207) < 101, 3] = 0
    whole = Image.fromarray(whole, "RGBA")

    def disc(x, y, w, h):
        box = [v * k for v in (x, y, x + w * 9, y + h * 9)]
        return shrink(whole, (w * SCALE, h * SCALE), box)

    for i, (x, y) in RINGS.items():
        yield f"node_ring_{i}", disc(x, y, 46, 47)
    at = {16: (1299, 834), 1: (1672, 834)}
    at |= {i: (67 + (i - 2) % 7 * 283, 1308 + (i - 2) // 7 * 370) for i in range(2, 16)}
    for i, (x, y) in at.items():
        yield f"node_orb_{i:02}", disc(x, y, 24, 24)


def kill_digits(img):
    """White strokes with the client's blue glow round them."""
    k = img.width / 2048
    cover = 1 - np.clip((255 - np.asarray(img.convert("RGB")).astype(np.float32)[..., 1]) / 235, 0, 1)
    for i, name in enumerate("0123456789"):
        x, y = (16 + i % 4 * 512) * k, (100 + i // 4 * 684) * k
        yield f"kill_{name}", glow(cover, x, y, k)
    yield "kill_cut", glow(cover, (16 + 2 * 512) * k, (100 + 2 * 684) * k, k)


def glow(cover, x, y, k):
    side = 64 * SCALE
    ink = Image.fromarray((cover * 255).round().astype(np.uint8), "L")
    ink = ink.resize((side, side), Image.LANCZOS, box=(x, y, x + 480 * k, y + 480 * k))
    ink = np.asarray(ink).astype(np.float32) / 255
    halo = np.clip(blur(ink, 6) * 1.5, 0, 1) * 0.85
    alpha = ink + halo * (1 - ink)
    colour = np.array([255, 255, 255]) * ink[..., None] + np.array([70, 60, 235]) * (halo * (1 - ink))[..., None]
    return picture(np.clip(colour / np.maximum(alpha, 0.01)[..., None], 0, 255), alpha)


def skills(first):
    def cut(img):
        k = img.width / 2400
        _, alpha = unkey(img)
        for i, path in enumerate(SKILLS[first:first + 20]):
            if path == KEPT:
                continue
            x, y = i % 5 * 480 * k, i // 5 * 450 * k
            box = [round(v) for v in (x, y, x + 480 * k, y + 450 * k)]
            tile = alpha[box[1]:box[3], box[0]:box[2]] > 0.9
            # A solid square, cut inside the key's fringe: some are as purple as the key.
            across, down = (np.flatnonzero(tile.mean(axis) > 0.5) for axis in (0, 1))
            box = [box[0] + across[0] + 2, box[1] + down[0] + 2, box[0] + across[-1] - 1, box[1] + down[-1] - 1]
            yield f"icon_{Path(path).stem}", shrink(img, (50 * SCALE, 50 * SCALE), box)
    return cut


def flower_marks(img):
    k = img.width / 2400
    # On cyan, which no flower has.
    p = np.asarray(img.convert("RGB")).astype(np.float32)
    ground = np.clip((np.minimum(p[..., 1], p[..., 2]) - p[..., 0] - 60) / 90, 0, 1)
    rgb = (p - ground[..., None] * np.array([0, 255, 255])) / np.maximum(1 - ground, 0.05)[..., None]
    whole = picture(np.clip(rgb, 0, 255), 1 - ground)
    for i in range(15):
        x, y = (i % 5 * 480 + 32) * k, (i // 5 * 600 + 92) * k
        yield f"mark_{MARKS[i % 5]}{i // 5 + 1}", shrink(
            whole, (32 * SCALE, 32 * SCALE), (x, y, x + 416 * k, y + 416 * k))


def digits(img):
    k = img.width / 2400
    whole = picture(*unkey(img))
    for i, path in enumerate(DIGITS):
        x, y = (i % 5 * 480 + 136) * k, (i // 5 * 450 + 17) * k
        yield f"digit_{i}", shrink(whole, (16 * SCALE, 32 * SCALE), (x, y, x + 208 * k, y + 416 * k))


# The painted words of the client's effects: where each one's row ends in the sheet, its name, and
# the effect's texture it stands in for.
WORDS = [(0.18, "block", "other/shieldblock/3"), (0.325, "miss", "skill/poisonmiss/1"),
         (0.51, "success", "upequipwin/1"), (0.68, "cool", "cool/1"),
         (0.85, "path_going", "other/autorun/1"), (1, "path_there", "other/autorun_end/1")]


def effect_words(img):
    """English on the left, as large and in the place it had; Turkish on the right."""
    p = np.asarray(img.convert("RGB")).astype(np.float32)
    ground = np.clip((np.minimum(p[..., 0], p[..., 2]) - p[..., 1] - 12) / 215, 0, 1)
    rgb = (p - ground[..., None] * np.array([255, 0, 255])) / np.maximum(1 - ground, 0.05)[..., None]
    # Only the lights are pale, on the last three rows; the painted Turkish COOL!! was paler still.
    y, x = np.mgrid[0:img.height, 0:img.width] / np.array([img.height, img.width])[:, None, None]
    most = np.where(y < WORDS[2][0], 0.15, np.where((y < WORDS[3][0]) & (x > 0.5), 0.35, 1))
    rgb[..., 2] = np.minimum(rgb[..., 2], rgb[..., 1] * most)
    whole = picture(np.clip(rgb, 0, 255), 1 - ground)
    top, half = 0, img.width // 2
    for end, name, path in WORDS:
        old = original(f"c3/effect/{path}.dds")
        # A letter, not the glow or the strokes about it.
        ink = old.getchannel("A").point(lambda a: 255 * (a > 215))
        if name == "cool":
            ink = Image.fromarray((np.asarray(old)[..., 1] * (np.asarray(ink) > 0) > 150).astype(np.uint8) * 255)
        was = ink.getbbox()
        row = [whole.crop((x, round(top * img.height), x + half, round(end * img.height))) for x in (0, half)]
        top = end
        boxes = [one.getchannel("A").point(lambda a: 255 * (a > 128)).getbbox() for one in row]
        size = [side * SCALE for side in old.size]
        for lang, one, box in zip(("en", "tr"), row, boxes):
            scale = (was[3] - was[1]) * SCALE / (boxes[0][3] - boxes[0][1])
            scale = min(scale, (size[0] - 24) / (box[2] - box[0]))
            # On one line with the English, its middle where that had its own.
            x = (box[0] + box[2]) / 2 - (was[0] + was[2]) / 2 * SCALE / scale
            y = (boxes[0][1] + boxes[0][3]) / 2 - (was[1] + was[3]) / 2 * SCALE / scale
            fit = (1 / scale, 0, x, 0, 1 / scale, y)
            soft = one.convert("RGBa").filter(ImageFilter.GaussianBlur(max(0.45 / scale - 0.45, 0)))
            word = np.asarray(soft.transform(size, Image.AFFINE, fit, Image.BICUBIC)).astype(np.float32) / 255
            colour, alpha = word[..., :3], word[..., 3:]
            under = np.zeros_like(word)
            if name == "cool":
                dark, gold = (np.clip(blur(alpha, s) * k, 0, 1) * a for s, k, a in ((14, 3.5, 0.5), (7, 2.6, 0.75)))
                under = np.dstack([gold * np.array([1, 0.68, 0]), gold + dark * (1 - gold)])
            elif name.startswith("path"):
                under = strokes(old, size)
            whole_word = np.dstack([colour, alpha]) + under * (1 - alpha)
            yield f"word_{name}_{lang}", bled(whole_word)
            if name == "block":
                a = blur(alpha[..., 0], 3)
                line = np.clip(4 * a * (1 - a), 0, 1) ** 1.5
                yield f"word_block_edge_{lang}", picture(line[..., None] * np.array([255, 190, 20]), np.ones_like(a))


def strokes(old, size):
    """The blue brush strokes of the path messages, drawn on under the letters; premultiplied."""
    p = np.asarray(old).astype(np.float32) / 255
    p[..., :3] *= p[..., 3:]
    letters = np.asarray(old.getchannel("A").point(lambda a: 255 * (a > 215)).filter(ImageFilter.MaxFilter(9))) > 0
    x = np.arange(p.shape[1])
    for line, hidden in zip(p, letters):
        for channel in range(4):
            line[hidden, channel] = np.interp(x[hidden], x[~hidden], line[~hidden, channel])
    p = blur(p, 1)
    parts = [Image.fromarray(p[..., c]).resize(size, Image.BICUBIC) for c in range(4)]
    return np.clip(np.dstack([np.asarray(part) for part in parts]), 0, 1)


def bled(p):
    """From premultiplied, with the colour carried on past the edge: effects are filtered as
    they are, and would get a dark rim."""
    near = blur(p, 4)
    far = near[..., :3] / np.maximum(near[..., 3:], 0.004)
    own = p[..., :3] / np.maximum(p[..., 3:], 0.004)
    rgb = np.where(p[..., 3:] > 0.1, own, far)
    return picture(np.clip(rgb, 0, 1) * 255, np.clip(p[..., 3], 0, 1))


def small_parts(img):
    k = img.width / 2400
    for i, name in enumerate(SMALL):
        whole = picture(*unkey(img, name not in ("gem_online", "feather")))
        x, y = i % 4 * 600 * k, i // 4 * 675 * k
        one = whole.crop([round(v) for v in (x, y, x + 600 * k, y + 675 * k)])
        one = one.crop(one.getchannel("A").point(lambda a: 255 * (a > 128)).getbbox())
        if name == "gem_online":
            one = shrink(one, (16 * SCALE, 16 * SCALE))
            red, green, blue, alpha = one.split()
            yield "gem_offline", Image.merge("RGBA", (green, red, blue, alpha))
        yield name, one


def whisper_window(img):
    """Painted taller and with a longer name plate than the client draws. The ground repeats
    every 76 rows, so what goes is a number of those."""
    k = img.width / 2400
    a = np.asarray(shrink(picture(*unkey(img)), (449 * SCALE, 395 * SCALE),
                          (154 * k, 40 * k, 2246 * k, 1880 * k))).astype(float)

    def ramp(n, at, half=6):
        return np.clip((np.arange(n) - at + half) / (2 * half), 0, 1)

    # The plate's ends, 50 pixels nearer each other, on ground from between the fields and, over
    # the portrait, from between the portraits.
    top = a[:200].copy()
    ground = a[1064:1264].copy()
    low = ramp(200, 98)[:, None, None]
    ground[86:] = ground[86:] * (1 - low[86:]) + a[988 + 86:988 + 200] * low[86:]
    side = ramp(a.shape[1], 1392)[None, :, None]
    ground = ground * (1 - side) + a[532:732] * side
    x = np.arange(a.shape[1])
    hole = np.minimum(ramp(200, 50, 4), 1 - ramp(200, 148, 4))[:, None] * \
        ((x > 340) & (x < 1454))
    top += (ground - top) * hole[..., None]
    top[53:144, 552:897] = a[53:144, 352:697]
    top[53:144, 897:1242] = a[53:144, 1097:1442]
    a[:200] = top

    def without(part, cuts):
        for at, rows in cuts:
            low = ramp(len(part) - rows, at)[:, None, None]
            part = part[:-rows] * (1 - low) + part[rows:] * low
        return part

    # Left the message field and the strip under it, right the ground between the portraits.
    left = without(a, [(1090, 76), (500, 228)])
    right = without(a, [(600, 304)])
    yield "whisper_window", Image.fromarray(
        (left * (1 - side) + right * side).round().astype(np.uint8), "RGBA")


def buttons(img):
    """The client's empty button in its four looks, redrawn from its own pictures."""
    for i, name in enumerate(("button", "button_over", "button_down", "button_off")):
        yield name, shrink(img.convert("RGBA"), (64 * SCALE, 22 * SCALE),
                           (0, i * 352, 1024, i * 352 + 352))


def npc_faces(faces):
    def cut(img):
        k = img.width / 2400
        plain, purple = unkey(img, False), unkey(img, False, purple=True)
        for i, face in enumerate(faces):
            x, y = (i % 4 * 600 + 44) * k, (i // 4 * 600 + 44) * k
            rgb, alpha = purple if face in PURPLE else plain
            part = picture((rgb / 255) ** DARK.get(face, 1) * 255, alpha)
            yield f"npc_{face}", shrink(part, (64 * SCALE, 64 * SCALE), (x, y, x + 512 * k, y + 512 * k))
    return cut


PAINTED = {f.__name__: f for f in [blue_window, character_window, menu_buttons, engravings,
                                   arena_parts, arena_results, hero_frame, landscape_right,
                                   subclass_emblems, ranking_board, flowers, gifts_heart,
                                   status_cards, tree_nodes, kill_digits, flower_marks,
                                   digits, small_parts, whisper_window, buttons, tree_sky,
                                   effect_words]}
PAINTED |= {name: sheet(name) for name in SHEETS}
PAINTED |= {f"skills_{i + 1}": skills(i * 20) for i in range(5)}
FACE_SHEETS = {f"npc_faces_{i + 1}" if i else "npc_faces": faces for i, faces in enumerate(NPC_FACES)}
PAINTED |= {name: npc_faces(faces) for name, faces in FACE_SHEETS.items()}
# The one a sheet of many is dated by.
FIRST = {"menu_buttons": "menu_empty", "engravings": "engraving_head",
         "arena_parts": "arena_crest", "arena_results": "arena_victory",
         "hero_frame": "hero_dragon", "landscape_right": "hero_landscape",
         "subclass_emblems": "silver", "flowers": "flowers_rose_top", "gifts_heart": "heart",
         "status_cards": "card_none", "tree_nodes": "node_ring_1", "kill_digits": "kill_0",
         "flower_marks": "mark_rr1", "digits": "digit_0", "small_parts": SMALL[0],
         "buttons": "button", "effect_words": "word_block_en"}
FIRST |= {f"skills_{i + 1}": f"icon_{Path(SKILLS[i * 20 + 1]).stem}" for i in range(5)}
FIRST |= {name: next(iter(parts)) for name, (_, parts) in SHEETS.items()}
FIRST |= {name: f"npc_{faces[0]}" for name, faces in FACE_SHEETS.items()}


def original(path):
    at = CLIENT
    for part in path.split("/"):
        at = next(p for p in at.iterdir() if p.name.lower() == part)
    return Image.open(at).convert("RGBA")


def ours(name):
    return Image.open(ART / f"{name}.png").convert("RGBA")


def inked(img):
    return img.getchannel("A").point(lambda a: 255 * (a > 100)).getbbox()


def framed(part, corner, size, band=None):
    """`part`'s frame round `size`: its corners as they are, its sides stretched, or repeated
    if `band` is the width of what repeats."""
    c, (w, h) = corner * SCALE, [v * SCALE for v in size]
    out = Image.new("RGBA", (w, h))
    pw, ph = part.size
    for x, u in ((0, 0), (w - c, pw - c)):
        for y, v in ((0, 0), (h - c, ph - c)):
            out.paste(part.crop((u, v, u + c, v + c)), (x, y))
    for turned in (False, True):
        a, b = (part.transpose(Image.TRANSPOSE), h) if turned else (part, w)
        for far in (False, True):
            top = a.height - c if far else 0
            side = a.crop((c, top, a.width - c, top + c))
            if band:
                side = side.crop((0, 0, band * SCALE, c))
                run = Image.new("RGBA", (b - 2 * c, c))
                for x in range(0, run.width, side.width):
                    run.paste(side, (x, 0))
            else:
                run = side.resize((b - 2 * c, c), Image.LANCZOS)
            if turned:
                out.paste(run.transpose(Image.TRANSPOSE), (w - c if far else 0, c))
            else:
                out.paste(run, (c, h - c if far else 0))
    return out


def over():
    """`art/over`: the client's pictures, four times as large, with our parts in them."""
    def canvas(img):
        return Image.new("RGBA", (img.width * SCALE, img.height * SCALE))

    def lit(part, first, old):
        light = []
        for img in (first, old):
            p = np.asarray(img).astype(np.float32)
            light.append(p[p[..., 3] > 200][:, :3].mean(0))
        p = np.asarray(part).astype(np.float32).copy()
        p[..., :3] = np.clip(p[..., :3] * np.clip(light[1] / light[0], 0.7, 1.5), 0, 255)
        return Image.fromarray(p.round().astype(np.uint8), "RGBA")

    for name, ((x, y), paths) in OVER.items():
        part, first = ours(name), original(paths[0])
        for path in paths:
            old, new = original(path), canvas(first)
            one = part if path == paths[0] else lit(part, first, old)
            new.paste(one, (x * SCALE, y * SCALE))
            yield path, new

    def fitted(name, box):
        part = ours(name)
        part = part.crop(inked(part))
        w, h = (box[2] - box[0]) * SCALE, (box[3] - box[1]) * SCALE
        return shrink(part, (w, h))

    for name, paths in FITTED.items():
        paths = paths if isinstance(paths, list) else [paths]
        first = original(paths[0])
        for path in paths:
            old = original(path)
            new, box = canvas(first), inked(first)
            part = fitted(name, box)
            if name.startswith("scroll_"):
                # Pointed at and pressed, the client's change colour whole.
                light = {"emboss": 1.3, "click": 0.8}.get(Path(path).stem.split("head")[-1]
                                                          .removeprefix(name.split("_")[1]), 1)
                part = Image.merge("RGBA", [c.point(lambda v: min(255, v * light))
                                            for c in part.split()[:3]] + [part.getchannel("A")])
            elif path != paths[0]:
                part = lit(part, first, old)
            new.paste(part, (box[0] * SCALE, box[1] * SCALE))
            yield path, new
    # The flower not given yet opens and shuts.
    for i, light in ((1, 0.55), (2, 1.0), (3, 0.85)):
        path = f"data/interface/flower/boyflower{i}.dds"
        old = original(path)
        new = canvas(old)
        part = np.asarray(fitted("card_free_flower", inked(old))).astype(np.float32).copy()
        part[..., :3] *= light
        new.paste(Image.fromarray(part.round().astype(np.uint8), "RGBA"), (0, 0))
        yield path, new
    for rank, name in RANKS.items():
        path = f"data/pic/contribute/knighticon_{rank}.dds"
        old = original(path)
        new = canvas(old)
        new.paste(fitted("card_none", inked(old)), (0, 0))
        pendant = ours(f"card_{name}")
        pendant = pendant.crop(inked(pendant))
        by = 18 * SCALE / pendant.height
        pendant = shrink(pendant, (round(pendant.width * by), 18 * SCALE))
        middle = 12 * SCALE
        new.alpha_composite(pendant, (middle - pendant.width // 2, middle - pendant.height // 2))
        yield path, new

    for path in SKILLS:
        if path == KEPT:
            continue
        new = canvas(original(path))
        new.paste(ours(f"icon_{Path(path).stem}"), (0, 0))
        yield path, new

    for i, path in enumerate(DIGITS):
        yield path, ours(f"digit_{i}")
    y, x = np.mgrid[0:32 * SCALE, 0:32 * SCALE] / SCALE
    for kind in MARKS:
        for tier in (1, 2, 3):
            part = np.asarray(ours(f"mark_{kind}{tier}")).astype(np.float32) / 255
            halo = np.zeros_like(x)
            if kind in HALO and tier < 3:
                halo = np.clip(blur(part[..., 3], 8) * 1.6, 0, 1) * (0.8 if tier == 1 else 0.5)
            light = HALO.get(kind) if tier == 1 else (225, 215, 70)
            rgb = np.array(light or (0, 0, 0)) / 255 * (halo * (1 - part[..., 3]))[..., None]
            rgb, alpha = rgb + part[..., :3] * part[..., 3:], part[..., 3] + halo * (1 - part[..., 3])
            for frame in range(4 if tier == 1 else 1):
                star = np.zeros_like(x)
                for j, (sx, sy) in enumerate(STARS if tier == 1 else ()):
                    dx, dy = np.abs(x - sx), np.abs(y - sy)
                    size = (1, 0.65, 0.3, 0.65)[(frame + j) % 4]
                    ray = np.exp(-(np.hypot(dx, dy) / 1.4) ** 2) + np.exp(-dx * dy * 4 - (dx + dy) * 0.45)
                    star = np.maximum(star, np.clip(ray, 0, 1) * size)
                shown = rgb * (1 - star)[..., None] + star[..., None] * np.array([1, 1, 0.75])
                whole = alpha + star * (1 - alpha)
                yield (f"data/interface/flower/{kind}{tier}{frame + 1}.dds",
                       picture(np.clip(shown / np.maximum(whole, 0.01)[..., None], 0, 1) * 255, whole))

    # The menu's pieces, which it stacks.
    menu = ours("path_menu")
    for name, top, bottom in (("path_title", 0, 32), ("path_menutitle", 0, 17),
                              ("path_target1", 32, 64), ("path_target2", 64, 96),
                              ("path_bottom", 91, 106)):
        path = INTERFACE + f"path/{name}.dds"
        new = canvas(original(path))
        new.paste(menu.crop((0, top * SCALE, menu.width, bottom * SCALE)), (0, 0))
        yield path, new

    path = INTERFACE + "smallwindow/smallwindowbg.dds"
    old = original(path)
    new = canvas(old)
    inner = old.crop((8, 8, 391, 238))
    new.paste(inner.resize((inner.width * SCALE, inner.height * SCALE), Image.BICUBIC), (8 * SCALE,) * 2)
    new.alpha_composite(framed(ours("meander_frame"), 15, (399, 246), 12))
    yield path, new
    for name, size in (("dialogconfirm", (290, 110)), ("dialogtask", (543, 200))):
        path = f"data/main/{name}.dds"
        old = original(path)
        new = canvas(old)
        frame = framed(ours("dialogue_frame"), 20, size)
        outside = frame.getchannel("A").point(lambda a: 255 * (a > 128)).copy()
        ImageDraw.floodfill(outside, (0, 0), 64)
        ground = old.getpixel((size[0] // 2, size[1] // 2))
        # The client's 40 % is too clear to read white words over a light floor.
        inside = outside.point(lambda a: max(ground[3], 184) * (a != 64))
        cloth = Image.new("RGBA", frame.size, ground)
        cloth.putalpha(inside)
        cloth.alpha_composite(frame)
        new.paste(cloth, (0, 0))
        yield path, new


def main():
    names = sys.argv[1:]
    for name in names or [*LETTERS, *RESIZED, *PAINTED]:
        path = source(name)
        made = next(ART.glob(f"{FIRST.get(name, name)}.*"), None)
        if not names and made and made.stat().st_mtime >= path.stat().st_mtime:
            continue
        img = Image.open(path)
        if name in LETTERS:
            (ART / f"{name}.ttf").write_bytes(font.font(img, LETTERS[name]))
            print(name)
            continue
        if name in RESIZED:
            out = [(name, shrink(img.convert("RGBA"), RESIZED[name]))]
        else:
            out = PAINTED[name](img)
        for key, picture in out:
            # A PNG of a whole landscape is ten times as big.
            if picture.mode == "RGB":
                picture.save(ART / f"{key}.jpg", quality=93, subsampling=0)
            else:
                picture.save(ART / f"{key}.png")
            print(key, *picture.size)
    (ART / "over").mkdir(exist_ok=True)
    for path, picture in over():
        picture.save(ART / "over" / f"{path.replace('/', '__')}.png")


main()
