"""Makes a painted sheet of letters (`sources/letters_*`) into a font. `art.py` runs it."""

import struct

import numpy as np
from PIL import Image, ImageFilter

# The sheets, ten a row.
CHARS = ("ABCÇDEFGĞH" "IİJKLMNOÖP" "QRSŞTUÜVWX" "YZabcçdefg"
         "ğhıijklmno" "öpqrsştuüv" "wxyz012345" "6789.,'-:!")
# In the slanted ones, with a leg that runs on towards the next letter.
TAILED = set("KRk")
# Standing flat on the line.
FLAT = set("ABDEFHIİKLMPRTXYZfhıiklmnrxz1247")
# Reaching under it, and those of them that stand as another does.
UNDER = set("ÇGĞJQŞçfgğjpqşy,'-")
AS = {"Ç": "C", "Ş": "S", "ç": "c", "ş": "s"}
# To the em; the lines are Caladea's, for which the windows were laid out.
EM, CAPITAL, ASCENT, DESCENT = 1000, 667, 900, 250
# Between two letters, of the capitals' height: how wide the mean gap is, how deep a hollow
# counts, how much of its mean, and how near ink may come.
GAP, DEEP, MOST, NEAR = 0.23, 0.3, 0.11, 0.1
# How many rows of ten up or down a leg is still beside.
NEARBY = 5


def letters(sheet):
    """Each letter's darkness, by its row's line and its cell's left."""
    grey = 255 - np.asarray(sheet.convert("L").filter(ImageFilter.GaussianBlur(0.8)), float)
    h, w = grey.shape
    out, lines = {}, {}
    for i, c in enumerate(CHARS):
        row, col = divmod(i, 10)
        top, left = round(row * h / 8), round(col * w / 10)
        cell = grey[top:round((row + 1) * h / 8), left:round((col + 1) * w / 10)].copy()
        cell[[0, -1]] = cell[:, [0, -1]] = 0
        rows = np.flatnonzero((cell > 128).any(1))
        out[c] = cell
        if c in FLAT:
            lines.setdefault(row, []).append(rows[-1] + 1)
    capital = np.median([np.median(lines[i // 10]) - np.flatnonzero((out[c] > 128).any(1))[0]
                         for i, c in enumerate(CHARS) if c in "BDEFHIPR"])
    # Some are painted a little above their row's line: each comes down on it by its own foot, the
    # ones that reach under it as the row does.
    foot, rows = {}, {}
    for i, c in enumerate(CHARS):
        foot[c] = np.median(lines[i // 10])
        if c not in UNDER:
            foot[c] = min(foot[c], np.flatnonzero((out[c] > 128).any(1))[-1] + 1)
            rows.setdefault(i // 10, []).append(foot[c])
    for i, c in enumerate(CHARS):
        if c in UNDER:
            foot[c] = foot[AS[c]] if c in AS else np.median(rows[i // 10])
    return {c: (cell, foot[c]) for c, cell in out.items()}, capital


def outlines(cell):
    """Closed lines where the darkness is half, ink on the same side of all."""
    level = cell - 127.5
    inked = level > 0
    corners = inked[:-1, :-1] + 2 * inked[:-1, 1:] + 4 * inked[1:, 1:] + 8 * inked[1:, :-1]
    # From which side of a square of four pixels to which: top, right, bottom, left.
    ways = {1: [(3, 0)], 2: [(0, 1)], 3: [(3, 1)], 4: [(1, 2)], 5: [(3, 0), (1, 2)], 6: [(0, 2)],
            7: [(3, 2)], 8: [(2, 3)], 9: [(2, 0)], 10: [(0, 1), (2, 3)], 11: [(2, 1)],
            12: [(1, 3)], 13: [(1, 0)], 14: [(0, 3)]}
    ends = [((0, 0), (0, 1)), ((0, 1), (1, 1)), ((1, 0), (1, 1)), ((0, 0), (1, 0))]

    def crossing(y, x, side):
        (ya, xa), (yb, xb) = [(y + dy, x + dx) for dy, dx in ends[side]]
        a, b = level[ya, xa], level[yb, xb]
        t = a / (a - b)
        return (xa + (xb - xa) * t + 0.5, ya + (yb - ya) * t + 0.5)

    after = {}
    for y, x in zip(*np.nonzero((corners > 0) & (corners < 15))):
        for a, b in ways[int(corners[y, x])]:
            after[crossing(y, x, a)] = crossing(y, x, b)
    loops = []
    while after:
        first, at = after.popitem()
        loop = [first]
        while at != first:
            loop.append(at)
            at = after.pop(at)
        if len(loop) > 12:
            loops.append(np.array(loop))
    return loops


def thinned(loop, off=0.15):
    """Without the points less than `off` from the line between those kept."""
    def keep(a, b):
        if b - a < 2:
            return []
        (x, y), (u, v) = loop[a], loop[b % len(loop)]
        part = loop[a + 1:b]
        far = np.abs((part[:, 0] - x) * (v - y) - (part[:, 1] - y) * (u - x)) / (np.hypot(u - x, v - y) + 1e-9)
        i = int(far.argmax())
        return [*keep(a, a + 1 + i), a + 1 + i, *keep(a + 1 + i, b)] if far[i] > off else []

    half = int(np.hypot(*(loop - loop[0]).T).argmax())
    return loop[[0, *keep(0, half), half, *keep(half, len(loop))]]


def sides(shape, slant):
    """How far a letter's ink reaches left and right on each row, stood upright."""
    grid, line, scale = shape
    rows = np.arange(-300, 1000, 10)
    left, right = np.full(len(rows), np.nan), np.full(len(rows), np.nan)
    for i, up in enumerate(rows):
        y = int(np.floor(line - (up + 5) / scale))
        if 0 <= y < len(grid) and (ink := np.flatnonzero(grid[y] > 128)).size:
            left[i], right[i] = np.array([ink[0], ink[-1] + 1]) * scale - (up + 5) * slant
    return left, right


def between(a, b, tail):
    """How far right of `a` the letter `b` goes; its `tail` is no part of the mean gap."""
    (_, right), (left, _) = a, b
    # From the line, or above the tail, to the top of the lower letter, but no lower than the
    # small ones.
    low = 58 if tail else 30
    top = min(np.flatnonzero(np.isfinite(x))[-1] + 1 for x in (left, right))
    band = slice(low, min(max(top, 77), 97))
    deep, near = DEEP * CAPITAL, NEAR * CAPITAL

    def edge(reach, other):
        most = min(MOST * CAPITAL, (np.nanmax(reach) + np.nanmax(other)) / 4)
        inked = reach[band]
        if not np.isfinite(inked).any():
            return np.nanmax(reach)
        furthest = np.nanmax(inked)
        return furthest - min(most, np.nan_to_num(furthest - inked, nan=deep).clip(0, deep).mean())

    at = GAP * CAPITAL + edge(right, -a[0]) + edge(-left, b[1])
    if tail:
        # It would slip in under a round one: ink a little higher or lower counts too.
        right = np.fmax.reduce([np.roll(right, n) for n in range(-NEARBY, NEARBY + 1)])
    touch = right - left
    return max(at, near + np.nanmax(touch)) if np.isfinite(touch).any() else at


def table(glyphs, kerns):
    """The TrueType file of `glyphs`: a character's outlines and its width."""
    chars = sorted(glyphs)
    glyf, loca, hmtx, box = b"", [0], b"", []
    most = [0, 0]
    for loops, width in [([], 500), *(glyphs[c] for c in chars)]:
        data = b""
        loops = [np.round(p).astype(int) for p in loops]
        x0 = 0
        if loops:
            points = np.concatenate(loops)
            (x0, y0), (x1, y1) = points.min(0), points.max(0)
            box.append((x0, y0, x1, y1))
            ends = np.cumsum([len(p) for p in loops]) - 1
            steps = np.diff(points, axis=0, prepend=[[0, 0]])
            data = struct.pack(">5h", len(loops), x0, y0, x1, y1)
            data += ends.astype(">u2").tobytes() + b"\0\0" + b"\1" * len(points)
            data += steps[:, 0].astype(">i2").tobytes() + steps[:, 1].astype(">i2").tobytes()
            data += b"\0" * (-len(data) % 4)
            most = [max(most[0], len(points)), max(most[1], len(loops))]
        glyf += data
        loca.append(len(glyf))
        hmtx += struct.pack(">Hh", round(width), x0)
    count = len(chars) + 1
    x0, y0 = np.min(box, 0)[:2]
    x1, y1 = np.max(box, 0)[2:]
    runs = [(ord(c), ord(c), i + 1 - ord(c)) for i, c in enumerate(chars)] + [(0xFFFF, 0xFFFF, 1)]
    n = len(runs)
    power = 2 ** int(np.log2(n))
    cmap = struct.pack(">4H", n * 2, power * 2, int(np.log2(power)), (n - power) * 2)
    cmap += b"".join(struct.pack(">H", r[1]) for r in runs) + b"\0\0"
    cmap += b"".join(struct.pack(">H", r[0]) for r in runs)
    cmap += b"".join(struct.pack(">H", r[2] & 0xFFFF) for r in runs) + b"\0\0" * n
    cmap = struct.pack(">4HI3H", 0, 1, 3, 1, 12, 4, len(cmap) + 6, 0) + cmap
    pairs = sorted((chars.index(a) + 1, chars.index(b) + 1, round(k)) for (a, b), k in kerns.items())
    power = 2 ** int(np.log2(len(pairs)))
    kern = struct.pack(">HH", 0, 1) + struct.pack(
        ">7H", 0, 14 + 6 * len(pairs), 1, len(pairs), power * 6, int(np.log2(power)),
        (len(pairs) - power) * 6)
    kern += b"".join(struct.pack(">HHh", *p) for p in pairs)
    tables = {
        b"cmap": cmap, b"glyf": glyf, b"hmtx": hmtx, b"kern": kern,
        b"head": struct.pack(">IIIIHHQQ4hHHhhh", 0x10000, 0x10000, 0, 0x5F0F3CF5, 3, EM, 0, 0,
                             x0, y0, x1, y1, 0, 8, 2, 1, 0),
        b"hhea": struct.pack(">I3hH11hH", 0x10000, ASCENT, -DESCENT, 0, EM, *[0] * 3, 1,
                             *[0] * 7, count),
        b"loca": np.array(loca, ">u4").tobytes(),
        b"maxp": struct.pack(">I14H", 0x10000, count, *most, 0, 0, 1, *[0] * 8),
    }
    power = 2 ** int(np.log2(len(tables)))
    out = struct.pack(">I4H", 0x10000, len(tables), power * 16, int(np.log2(power)),
                      (len(tables) - power) * 16)
    at, body = 12 + 16 * len(tables), b""
    for tag, data in sorted(tables.items()):
        whole = data + b"\0" * (-len(data) % 4)
        total = int(np.frombuffer(whole, ">u4").sum(dtype=np.uint64)) & 0xFFFFFFFF
        out += tag + struct.pack(">3I", total, at + len(body), len(data))
        body += whole
    return out + body


def font(sheet, slant):
    """`slant`: how far the letters lean right for each step up."""
    shapes, capital = letters(sheet)
    scale = CAPITAL / capital
    loops, reach = {}, {}
    for c, (cell, line) in shapes.items():
        loops[c] = [(thinned(p) - (0, line)) * (scale, -scale) for p in outlines(cell)]
        reach[c] = sides((cell, line, scale), slant)

    def moved(c, *steps):
        return [p + step for step in steps for p in loops[c]], [
            f([r + step[0] for step in steps], axis=0) for f, r in zip((np.fmin.reduce, np.fmax.reduce), reach[c])]

    # Made of those painted.
    dot, dash = (np.nanmax(reach[c][1]) - np.nanmin(reach[c][0]) for c in ".-")
    up = CAPITAL - np.concatenate(loops[","])[:, 1].max()
    three = moved(".", (0, 0), (dot * 2, 0), (dot * 4, 0))
    long = moved("-", (0, 0), (dash * 0.6, 0))
    loops["…"], reach["…"] = three
    loops["–"], reach["–"] = long
    loops["’"] = [p + (up * slant, up) for p in loops[","]]
    reach["’"] = reach["'"]

    # A letter's own room is half of what it needs between two upright ones; pairs make up
    # the rest.
    def beside(a, b):
        return between(reach[a], reach[b], slant > 0 and a in TAILED)

    left, right = (f(r) for f, r in zip((np.nanmin, np.nanmax), reach["n"]))
    whole = beside("n", "n")
    start = {c: max(beside("n", c) - (whole + left + right) / 2, -np.nanmin(reach[c][0])) for c in reach}
    after = {c: max(beside(c, "n") - (whole - left - right) / 2, np.nanmax(reach[c][1])) for c in reach}
    glyphs, kerns = {}, {}
    for c in reach:
        glyphs[c] = [p + (start[c], 0) for p in loops[c]], start[c] + after[c]
    for a in reach:
        for b in reach:
            k = beside(a, b) - after[a] - start[b]
            if abs(k) >= 8:
                kerns[a, b] = k
    width = np.median([glyphs[c][1] for c in "0123456789"])
    for c in "0123456789":
        points, own = glyphs[c]
        glyphs[c] = [p + ((width - own) / 2, 0) for p in points], width
    digits = set("0123456789")
    kerns = {k: v for k, v in kerns.items() if not digits & set(k)}
    glyphs[" "] = [], 0.33 * CAPITAL
    return table(glyphs, kerns)
