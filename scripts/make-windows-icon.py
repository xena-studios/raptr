#!/usr/bin/env python3
"""Builds assets/icons/app/raptr.ico (the Windows app, window and installer icon)
from the 1024px PNG. Run it again whenever the app icon changes. Needs Pillow."""

from pathlib import Path

from PIL import Image

APP = Path(__file__).resolve().parent.parent / "assets" / "icons" / "app"
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]

source = Image.open(APP / "1024x1024.png").convert("RGBA")
source.save(APP / "raptr.ico", format="ICO", sizes=[(s, s) for s in SIZES])
print(f"wrote {APP / 'raptr.ico'}")
