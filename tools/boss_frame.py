"""Draws a boss's brass frame: boss_frame.py LONG RAIL FLARE POINT OUT, or `claws` for LONG to draw
only the claws and their shade. Lengths are units of the interface; the life is 12 high."""
import subprocess, sys
import numpy as np

claws = sys.argv[1] == "claws"
W = 160.0 if claws else float(sys.argv[1])
R, FLARE, POINT = map(float, sys.argv[2:5])
OUT = sys.argv[5]
H, K, S = 12.0, 6, 3  # the life's height, pixels a unit, samples a pixel
LEFT, TOP, FOOT = 13.0, 20.0, 10.0
m = W / 2
w, h = int((W + 2 * LEFT) * K), int((TOP + H + FOOT) * K)


def curve(a, c, b, n=14):
    t = np.linspace(0, 1, n)[:, None]
    a, b, c = map(np.array, (a, b, c))
    return (1 - t) ** 2 * a + 2 * t * (1 - t) * c + t * t * b


half = np.concatenate([
    [(m, -R)],
    curve((3 + FLARE * 0.6, -R), (-FLARE * 0.15, -R), (-FLARE, -R - FLARE * 0.55)),
    curve((-FLARE, -R - FLARE * 0.55), (-R - FLARE * 0.2, H * 0.3), (-R, H + R)),
    curve((m - POINT * 2.3, H + R), (m - POINT * 1.3, H + R), (m, H + R + POINT)),
])
ring = np.concatenate([half, (half * [-1, 1] + [W, 0])[::-1]])

n = h * S
y, x = np.mgrid[0:n, 0 : w * S // 2].astype(np.float32)
x, y = (x + 0.5) / (K * S) - LEFT, (y + 0.5) / (K * S) - TOP


def depth(poly):
    """How deep a point lies in a polygon."""
    best, inside = np.full(x.shape, 1e9, np.float32), np.zeros(x.shape, bool)
    for a, b in zip(poly, np.roll(poly, -1, 0)):
        e = b - a
        if not e.any():
            continue
        t = np.clip(((x - a[0]) * e[0] + (y - a[1]) * e[1]) / (e @ e), 0, 1)
        best = np.minimum(best, (x - a[0] - t * e[0]) ** 2 + (y - a[1] - t * e[1]) ** 2)
        if e[1]:
            inside ^= ((a[1] > y) != (b[1] > y)) & (x < e[0] * (y - a[1]) / e[1] + a[0])
    return np.where(inside, 1, -1) * np.sqrt(best)


dx, dy = np.maximum(-x, x - W), np.maximum(-y, y - H)
out = np.where((dx > 0) | (dy > 0), np.hypot(np.maximum(dx, 0), np.maximum(dy, 0)), np.maximum(dx, dy))
frame = np.full(x.shape, -9.0) if claws else np.minimum(depth(ring), out)

# The claws run along the rail, then up, and end sharp.
claw = curve((m - 38, -R * 0.55), (m - 26, -R * 0.6), (m - 21.5, -R - 8.5), 160)
thick = np.minimum(np.linspace(1.5, 0.16, 160), np.linspace(0, 9, 160))
for (px, py), r in zip(claw, thick):
    frame = np.maximum(frame, r - np.hypot(x - px, y - py))

# Between them it is dark, and clears upwards.
ys = np.append(claw[::-1, 1], 0)
xs = np.append(claw[::-1, 0], m - 38)
side = np.interp(y, np.append(-TOP, ys), np.append(m - 18.5, xs))
smooth = lambda a, b, v: np.clip((v - a) / (b - a), 0, 1) ** 2 * (3 - 2 * np.clip((v - a) / (b - a), 0, 1))
dark = 0.94 * smooth(-R - 15.5, -R - 7, y) * smooth(-0.2, 2.6 - y * 0.06, x - side) * (y < -R * 0.4)

aa = 0.5 / K
metal = np.clip(frame / aa + 0.5, 0, 1)
gy, gx = np.gradient(frame)
up = -gy * K * S  # 1 at an edge over the metal
up = -up
noise = np.random.default_rng(5)


def grain(a, b):
    g = noise.random((int(60 * b) + 3, int(200 * a) + 3))
    u, v = (x + LEFT) * a, (y + TOP) * b
    i, j = v.astype(int), u.astype(int)
    f, k = v - i, u - j
    return (g[i, j] * (1 - k) + g[i, j + 1] * k) * (1 - f) + (g[i + 1, j] * (1 - k) + g[i + 1, j + 1] * k) * f


worn = 0.5 * grain(0.5, 0.5) + 0.5 * grain(1.7, 1.7) - 0.5
rim = 1 - smooth(0.7, 1.9, frame)
light = 0.60 + 0.20 * up * rim - 0.30 * (1 - rim) + 0.26 * worn
stops = [0, 0.3, 0.6, 1]
rgb = np.stack([np.interp(light, stops, c) for c in ((54, 126, 200, 246), (37, 93, 163, 224), (23, 60, 117, 182))], -1)

line = np.where(frame > 0, 1, np.clip(1 + frame / 0.75, 0, 1)) * 0.9
line = np.where(out <= 0, np.where(frame > -0.9, line, 0), line)
under = np.maximum(line, dark)
alpha = metal + under * (1 - metal)
color = (rgb * metal[..., None] + np.array([9, 6, 5]) * (under * (1 - metal))[..., None])
pool = lambda v: v[: h * S, :].reshape(h, S, w // 2, S, -1).mean((1, 3))
alpha, color = pool(alpha), pool(color)
left = np.concatenate([color / np.maximum(alpha, 1e-4), alpha * 255], -1)
art = np.concatenate([left, left[:, ::-1]], 1).clip(0, 255).astype(np.uint8)
subprocess.run(["magick", "-size", f"{art.shape[1]}x{h}", "-depth", "8", "rgba:-", OUT], input=art.tobytes(), check=True)
print(OUT, art.shape[1], h, "hole", LEFT * K, TOP * K, (LEFT + W) * K, (TOP + H) * K)
