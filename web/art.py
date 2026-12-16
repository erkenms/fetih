"""Run with Python, Pillow and NumPy to prepare the homepage's local client art."""

import os
import struct
from io import BytesIO
from pathlib import Path

from PIL import Image

from leather import leather

client = Path(os.environ.get("FETIH_CLIENT", "~/Developer/co-clients/win/5939")).expanduser()
out = Path(__file__).with_name("art")
out.mkdir(exist_ok=True)
leather().save(out / "leather.png")

with Image.open(client / "AutoPatch/1.bmp") as banner:
    banner.crop((0, 172, 640, 334)).save(out / "hero.jpg", quality=96)

for name, icon in [("welcome", 610120), ("guild", 350003)]:
    with Image.open(client / f"data/ItemMinIcon/{icon}.dds") as image:
        image.save(out / f"{name}.png")

# The registration icon (data/ItemMinIcon/2000039.dds) is packed in 5939.
with (client / "data.wdf").open("rb") as archive:
    count, index = struct.unpack("<4xII", archive.read(12))
    archive.seek(index)
    entries = struct.iter_unpack("<III4x", archive.read(count * 16))
    for key, offset, size in entries:
        if key == 0x9E611FF4:
            archive.seek(offset)
            with Image.open(BytesIO(archive.read(size))) as icon:
                icon.save(out / "account.png")
            break
    else:
        raise FileNotFoundError("Registration icon missing from data.wdf")
