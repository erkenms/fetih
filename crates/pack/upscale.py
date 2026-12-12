"""Upscales the PNGs `queue.txt` lists, in order, 4x, RGB only: upscale.py <queue.txt> <in dir>
<out dir> <model> [clean-up model]. Images already in <out dir> are skipped, so a stopped run
picks up where it was."""
import sys
from pathlib import Path

import numpy as np
import spandrel
import torch
from PIL import Image

DEVICE = torch.device("mps")
# Ground tiles come with their margin (304 px): one pass each, a third of the time 256 took (M1).
TILE, OVERLAP = 512, 24


def load(path):
    m = spandrel.ModelLoader(device=DEVICE).load_from_file(path)
    m.model.eval()
    if m.supports_half:
        m.model.half()
    return m


@torch.inference_mode()
def run(model, rgb):
    """HxWx3 floats in 0..1 -> (H*s)x(W*s)x3, in overlapping tiles blended linearly."""
    s = model.scale
    h, w, _ = rgb.shape
    x = torch.from_numpy(rgb).permute(2, 0, 1)[None].float().to(DEVICE)
    out = torch.zeros(1, 3, h * s, w * s, device=DEVICE)
    weight = torch.zeros(1, 1, h * s, w * s, device=DEVICE)
    starts = lambda n: sorted({*range(0, max(n - TILE, 0) + 1, TILE - OVERLAP), max(n - TILE, 0)})
    half = next(model.model.parameters()).dtype == torch.float16
    for y0 in starts(h):
        for x0 in starts(w):
            th, tw = min(TILE, h), min(TILE, w)
            tile = x[..., y0:y0 + th, x0:x0 + tw]
            r = model(tile.half() if half else tile).float().clamp(0, 1)
            o = OVERLAP * s
            ramp = lambda n, at, full: torch.cat([
                torch.linspace(0, 1, o, device=DEVICE) if at > 0 else torch.ones(o, device=DEVICE),
                torch.ones(n * s - 2 * o, device=DEVICE),
                torch.linspace(1, 0, o, device=DEVICE) if at + n < full else torch.ones(o, device=DEVICE),
            ]) if n * s > 2 * o else torch.ones(n * s, device=DEVICE)
            wgt = (ramp(th, y0, h)[:, None] * ramp(tw, x0, w)[None, :]).clamp(min=1e-4)[None, None]
            out[..., y0 * s:(y0 + th) * s, x0 * s:(x0 + tw) * s] += r * wgt
            weight[..., y0 * s:(y0 + th) * s, x0 * s:(x0 + tw) * s] += wgt
    out = out / weight
    return (out[0].permute(1, 2, 0).cpu().numpy() * 255).round().clip(0, 255).astype(np.uint8)


def main():
    queue, src, dst, model, *clean = sys.argv[1:]
    src, dst = Path(src), Path(dst)
    dst.mkdir(parents=True, exist_ok=True)
    names = [n for n in Path(queue).read_text().split() if not (dst / n).exists()]
    up = load(model)
    pre = load(clean[0]) if clean else None
    for name in names:
        rgb = np.asarray(Image.open(src / name).convert("RGB"), np.float32) / 255
        if pre:
            rgb = run(pre, rgb).astype(np.float32) / 255
        tmp = dst / (name + ".tmp")
        Image.fromarray(run(up, rgb)).save(tmp, format="PNG")
        tmp.rename(dst / name)


if __name__ == "__main__":
    main()
