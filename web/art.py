"""Run with Python, Pillow and NumPy to prepare the website's local client art."""

import os
import shutil
import struct
import urllib.request
from io import BytesIO
from pathlib import Path

from PIL import Image

from leather import leather

client = Path(os.environ.get("FETIH_CLIENT", "~/Developer/co-clients/win/5939")).expanduser()
out = Path(__file__).with_name("art")
out.mkdir(exist_ok=True)
leather().save(out / "leather.png")

# The heading's font, from Google Fonts at the revision `pack` takes the game's fonts from.
font = Path(__file__).parent.parent / "build/fonts/Cinzel.ttf"
if not font.exists():
    font.parent.mkdir(parents=True, exist_ok=True)
    urllib.request.urlretrieve(
        "https://raw.githubusercontent.com/google/fonts/"
        "1179807583d55291a13604e30b6affd988d08bb4/ofl/cinzel/Cinzel%5Bwght%5D.ttf",
        font,
    )
shutil.copy(font, out / "cinzel.ttf")

with Image.open(client / "AutoPatch/1.bmp") as banner:
    banner.crop((0, 172, 640, 334)).save(out / "hero.jpg", quality=96)

for name, icon in [
    ("welcome", 2000096), ("guild", 350003), ("rank", 119340),
    ("package", 713029), ("scroll", 1020010), ("quill", 711006),
    ("rules", 2000095), ("terms", 2000207), ("privacy", 2000168),
    ("key", 2000166), ("change", 2000165),
]:
    with Image.open(client / f"data/ItemMinIcon/{icon}.dds") as image:
        image.save(out / f"{name}.png")

# Packed ItemMinIcon entries in 5939, keyed by their WDF path hashes.
packed = {0x9E611FF4: "account", 0xC1E4C913: "contact"}  # 2000039, 1041000
with (client / "data.wdf").open("rb") as archive:
    count, index = struct.unpack("<4xII", archive.read(12))
    archive.seek(index)
    entries = struct.iter_unpack("<III4x", archive.read(count * 16))
    for key, offset, size in entries:
        if key in packed:
            archive.seek(offset)
            with Image.open(BytesIO(archive.read(size))) as icon:
                icon.save(out / f"{packed.pop(key)}.png")
            if not packed:
                break
if packed:
    raise FileNotFoundError(f"Missing icons in data.wdf: {packed}")
