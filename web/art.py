"""Run with Python, Pillow and NumPy to prepare the homepage's local client art."""

import os
from pathlib import Path

from PIL import Image

from leather import leather

client = Path(os.environ.get("FETIH_CLIENT", "~/Developer/co-clients/win/5939")).expanduser()
out = Path(__file__).with_name("art")
out.mkdir(exist_ok=True)
leather().save(out / "leather.png")

with Image.open(client / "AutoPatch/1.bmp") as banner:
    banner.crop((0, 172, 640, 334)).save(out / "hero.jpg", quality=96)

for name, icon in [("account", 2000164), ("welcome", 610120), ("guild", 350003)]:
    with Image.open(client / f"data/ItemMinIcon/{icon}.dds") as image:
        image.save(out / f"{name}.png")
