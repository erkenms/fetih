"""Seamless red leather from the legacy site's Textures.cs."""

import numpy as np
from PIL import Image


def hash_grid(x, y, seed):
    h = (x * 0x8DA6B343 ^ y * 0xD8163841 ^ seed * 0xCB1AB31F).astype(np.uint32)
    h ^= h >> 13
    h *= np.uint32(0x5BD1E995)
    return h ^ (h >> 15)


def mix(a, b, t):
    return a + (b - a) * t


def smooth(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


def fade(t):
    return t**3 * (t * (6 * t - 15) + 10)


def perlin(u, v, n, seed):
    y, x = np.ogrid[:n, :n]
    angles = hash_grid(x, y, seed) * (2 * np.pi / 0xFFFFFFFF)
    gx, gy = np.cos(angles), np.sin(angles)
    ix, iy = np.floor(u * n).astype(int), np.floor(v * n).astype(int)
    dx, dy = u * n - ix, v * n - iy

    def dot(i, j):
        corner = (iy + j) % n, (ix + i) % n
        return gx[corner] * (dx - i) + gy[corner] * (dy - j)

    sx = fade(dx)
    return mix(mix(dot(0, 0), dot(1, 0), sx), mix(dot(0, 1), dot(1, 1), sx), fade(dy)) * 1.41


def fbm(u, v, frequency, octaves, seed):
    total = weight = 0
    for i in range(octaves):
        amplitude = 0.5**i
        total += amplitude * perlin(u, v, frequency << i, seed + 101 * i)
        weight += amplitude
    return total / weight * 1.6


def cells(u, v, n, seed):
    x, y = u * n, v * n
    cx, cy = np.floor(x).astype(int), np.floor(y).astype(int)
    nearest = second = np.inf
    for j in (-1, 0, 1):
        for i in (-1, 0, 1):
            h = hash_grid((cx + i) % n, (cy + j) % n, seed)
            dx = cx + i + (h & 0xFFFF) / 65536 - x
            dy = cy + j + (h >> 16) / 65536 - y
            distance = np.sqrt(dx * dx + dy * dy)
            second = np.minimum(second, np.maximum(nearest, distance))
            nearest = np.minimum(nearest, distance)
    return nearest, second


def leather():
    v, u = np.ogrid[:512, :512]
    u, v = u / 512, v / 512
    wx, wy = fbm(u, v, 4, 3, 21), fbm(u, v, 4, 3, 22)
    f1, f2 = cells(u + 0.01 * wx, v + 0.01 * wy, 64, 23)
    # Along a Voronoi edge the two closest points are equally far away.
    crease = 1 - smooth(0, 0.4, f2 - f1)
    dome = 1 - smooth(0.1, 0.7, f1)
    dye = fbm(u + 0.1 * wx, v + 0.1 * wy, 2, 5, 24)
    wrinkle = abs(fbm(u + 0.2 * wy, v + 0.2 * wx, 5, 3, 25))
    grain = fbm(u, v, 256, 2, 26)

    dark = np.array([78, 19, 17])
    color = mix(dark, [114, 29, 25], smooth(-0.6, 0.6, dye)[..., None])
    color = mix(color, [128, 36, 30], 0.08 * dome[..., None])
    shadow = 0.14 * crease + 0.1 * (1 - smooth(0, 0.1, wrinkle))
    color = mix(color, [42, 8, 7], shadow[..., None])
    return Image.fromarray(np.rint(color + 4 * grain[..., None]).astype(np.uint8))
