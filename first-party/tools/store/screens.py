"""Assemble quatre captures d'écran légendées : screens.py SORTIE POLICES image|légende …"""
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

out, fonts, *shots = sys.argv[1:]
image = Image.new("RGB", (1600, 1000), (12, 15, 23))
glow = Image.new("L", (160, 100), 0)
ImageDraw.Draw(glow).ellipse((20, 5, 140, 95), fill=80)
glow = glow.filter(ImageFilter.GaussianBlur(24)).resize(image.size, Image.Resampling.BICUBIC)
image.paste((92, 116, 210), mask=glow)
draw = ImageDraw.Draw(image)
font = ImageFont.truetype(str(Path(fonts) / "seguisb.ttf"), 26)
for i, shot in enumerate(shots):
    path, label = shot.split("|")
    x, y = 70 + i % 2 * 750, 48 + i // 2 * 474
    draw.rounded_rectangle((x - 9, y - 9, x + 719, y + 403), 16, fill=(28, 32, 42), outline=(66, 74, 92), width=2)
    image.paste(Image.open(path).convert("RGB").resize((710, 399), Image.Resampling.LANCZOS).crop((0, 0, 710, 394)), (x, y))
    draw.text((x + 355, y + 414), label, font=font, fill=(236, 240, 248), anchor="ma")
image.save(out, quality=88, optimize=True, subsampling=0)
