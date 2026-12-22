"""Run with Python, Pillow and NumPy to prepare the website's local client art."""

import os
import shutil
import urllib.request
from pathlib import Path

from PIL import Image

from leather import leather

root = Path(__file__).parent.parent
client = Path(os.environ.get("FETIH_CLIENT", root / "build/originals")).expanduser()
out = Path(__file__).with_name("art")
out.mkdir(exist_ok=True)
leather().save(out / "leather.png")

# The heading's font, from Google Fonts at the revision `pack` takes the game's fonts from.
font = root / "build/fonts/Cinzel.ttf"
if not font.exists():
    font.parent.mkdir(parents=True, exist_ok=True)
    urllib.request.urlretrieve(
        "https://raw.githubusercontent.com/google/fonts/"
        "1179807583d55291a13604e30b6affd988d08bb4/ofl/cinzel/Cinzel%5Bwght%5D.ttf",
        font,
    )
shutil.copy(font, out / "cinzel.ttf")

with Image.open(client / "autopatch/1.bmp") as banner:
    banner.crop((0, 172, 640, 334)).save(out / "hero.jpg", quality=96)

for name, icon in [
    ("welcome", 2000096), ("guild", 350003), ("rank", 119340),
    ("package", 713029), ("scroll", 1020010), ("quill", 711006),
    ("rules", 2000095), ("terms", 2000207), ("privacy", 2000168),
    ("key", 2000166), ("change", 2000165), ("account", 2000039), ("contact", 1041000),
]:
    with Image.open(client / f"data/itemminicon/{icon}.dds") as image:
        image.save(out / f"{name}.png")
