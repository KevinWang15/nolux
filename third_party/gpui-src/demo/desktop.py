#!/usr/bin/env python3
"""Generates the synthetic desktop backdrop wallpaper for the GPUI Playground demo GIFs."""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

# Virtual Xvfb screen in device pixels (window is 1300x840 logical @ 1.25x = 1625x1050)
W, H = 1800, 1200
SCALE = 1.25
WIN_LOGICAL_W = 1300
WIN_LOGICAL_H = 840

FONT_BOLD = "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"


def _font(path: str, size: int):
    try:
        return ImageFont.truetype(path, size)
    except OSError:
        return ImageFont.load_default()


def make_desktop_backdrop(out_path: Path) -> None:
    """Crisp dark-slate gradient wallpaper with soft ambient color glows so both
    Light and Dark playground themes pop cleanly."""
    img = Image.new("RGB", (W, H), (14, 18, 28))
    d = ImageDraw.Draw(img)

    for y in range(H):
        t = y / H
        r = int(15 + 16 * t)
        g = int(22 + 12 * (1 - abs(2 * t - 1)))
        b = int(38 + 26 * t)
        d.line([(0, y), (W, y)], fill=(r, g, b))

    glow = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    gd = ImageDraw.Draw(glow)
    gd.ellipse((-120, -180, 940, 660), fill=(56, 98, 210, 75))
    gd.ellipse((880, 380, 1980, 1340), fill=(124, 58, 200, 68))
    gd.ellipse((240, 560, 1180, 1360), fill=(16, 145, 135, 52))
    glow = glow.filter(ImageFilter.GaussianBlur(130))
    img = Image.alpha_composite(img.convert("RGBA"), glow).convert("RGB")

    # Subtle top desktop bar
    bar = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    bd = ImageDraw.Draw(bar)
    bd.rectangle((0, 0, W, 30), fill=(10, 13, 22, 185))
    f_ui = _font(FONT_BOLD, 13)
    bd.text((18, 7), "GPUI  ·  Playground", font=f_ui, fill=(220, 228, 244, 150))
    bd.text((W - 128, 7), "120 Hz  ·  GPU", font=f_ui, fill=(220, 228, 244, 150))

    img = Image.alpha_composite(img.convert("RGBA"), bar).convert("RGB")
    out_path.parent.mkdir(parents=True, exist_ok=True)
    img.save(out_path)


def build_all(work_dir: Path) -> dict:
    desktop_png = work_dir / "desktop.png"
    make_desktop_backdrop(desktop_png)
    return {"desktop_png": desktop_png}
