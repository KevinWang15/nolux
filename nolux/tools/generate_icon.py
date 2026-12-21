"""Generate Nolux app icon (PNG/ICO) and macOS monochrome Menu Bar template glyph.

If given a master artwork path (e.g., the 1024x1024 Total Eclipse render), extracts the
exact squircle with an antialiased superellipse alpha mask. Otherwise renders a clean
procedural Total Eclipse fallback so the script always works standalone.
"""
from pathlib import Path
import sys
import numpy as np
from PIL import Image, ImageEnhance


def extract_master_squircle(master_path: Path) -> Image.Image:
    im = Image.open(master_path).convert("RGBA")
    arr = np.array(im, dtype=np.float32)
    h, w, _ = arr.shape
    cx, cy = (w - 1) / 2.0, (h - 1) / 2.0
    # Fitted to Logo A's outer glass rim (164..859 on 1024x1024, superellipse n=4.77).
    half = w * (348.5 / 1024.0)
    n = 4.77

    # 2x supersampled smooth antialiased superellipse mask.
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    dx = np.abs(xx - cx) / half
    dy = np.abs(yy - cy) / half
    dist = (np.power(dx, n) + np.power(dy, n)) ** (1.0 / n)
    # Signed pixel distance approximation (~half * (dist - 1)).
    px_dist = (dist - 1.0) * half
    alpha = np.clip(0.5 - px_dist / 1.5, 0.0, 1.0)
    arr[:, :, 3] = alpha * 255.0

    masked = Image.fromarray(np.clip(arr, 0, 255).astype(np.uint8), "RGBA")
    pad = int(round(w * 0.02))
    x0 = max(0, int(round(cx - half)) - pad)
    y0 = max(0, int(round(cy - half)) - pad)
    x1 = min(w, int(round(cx + half)) + pad)
    y1 = min(h, int(round(cy + half)) + pad)
    cropped = masked.crop((x0, y0, x1, y1))

    # Place centered on a clean 512x512 canvas with ~4% margin (macOS/Windows grid).
    canvas = Image.new("RGBA", (512, 512), (0, 0, 0, 0))
    inner = 480
    resized = cropped.resize((inner, inner), Image.Resampling.LANCZOS)
    offset = (512 - inner) // 2
    canvas.alpha_composite(resized, (offset, offset))
    return canvas


def render_procedural_fallback() -> Image.Image:
    size = 1024
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32)
    cx, cy = (size - 1) / 2.0, (size - 1) / 2.0
    half = 472.0
    n = 4.77

    dx = np.abs(xx - cx) / half
    dy = np.abs(yy - cy) / half
    dist = (np.power(dx, n) + np.power(dy, n)) ** (1.0 / n)
    alpha = np.clip(0.5 - (dist - 1.0) * half / 1.5, 0.0, 1.0)

    # Obsidian gradient body.
    grad = np.clip((yy / size), 0.0, 1.0)
    r = 24.0 * (1.0 - grad) + 12.0 * grad
    g = 28.0 * (1.0 - grad) + 15.0 * grad
    b = 34.0 * (1.0 - grad) + 19.0 * grad

    # Subtle outer glass rim.
    rim = np.exp(-(((dist - 0.992) * half) ** 2) / 4.0) * (0.45 + 0.55 * (1.0 - grad))
    r += rim * 70.0
    g += rim * 76.0
    b += rim * 84.0

    # Luminous emerald-mint crescent corona behind pure-black orb.
    ox, oy = cx - 18.0, cy - 18.0
    r_glow = np.sqrt((xx - ox) ** 2 + (yy - oy) ** 2)
    corona = np.exp(-((r_glow - 266.0) ** 2) / (2.0 * 14.0**2))
    angle = np.arctan2(yy - cy, xx - cx)
    # Strongest along upper-left (-3pi/4), fading cleanly toward lower-right (+pi/4).
    arc_weight = np.clip(0.5 + 0.5 * np.cos(angle + 2.356), 0.0, 1.0) ** 1.6
    glow = corona * arc_weight
    r += glow * 102.0
    g += glow * 217.0
    b += glow * 173.0

    # Pure 0-nit black eclipsed orb.
    r_orb = np.sqrt((xx - cx) ** 2 + (yy - cy) ** 2)
    orb_mask = np.clip(0.5 - (r_orb - 252.0) / 1.5, 0.0, 1.0)
    r *= 1.0 - orb_mask
    g *= 1.0 - orb_mask
    b *= 1.0 - orb_mask

    rgba = np.stack([r, g, b, alpha * 255.0], axis=-1)
    img = Image.fromarray(np.clip(rgba, 0, 255).astype(np.uint8), "RGBA")
    return img.resize((512, 512), Image.Resampling.LANCZOS)


def render_menubar_template() -> Image.Image:
    """Crisp monochrome asymmetric eclipse glyph (64x64 @2x -> 18x18pt template on macOS)."""
    hi = 512
    yy, xx = np.mgrid[0:hi, 0:hi].astype(np.float32)
    cx, cy = (hi - 1) / 2.0, (hi - 1) / 2.0

    # Outer luminous crescent circle vs slightly offset eclipsed inner circle -> crisp eclipse arc.
    r_outer = np.sqrt((xx - cx) ** 2 + (yy - cy) ** 2)
    outer_circle = np.clip(0.5 - (r_outer - 210.0) / 1.5, 0.0, 1.0)

    # Inner offset orb shifted toward bottom-right so upper-left forms a bold, unmistakable crescent.
    ix, iy = cx + 46.0, cy + 46.0
    r_inner = np.sqrt((xx - ix) ** 2 + (yy - iy) ** 2)
    inner_cut = np.clip(0.5 - (r_inner - 178.0) / 1.5, 0.0, 1.0)

    # Plus a delicate hairline ring around the dark orb so the eclipse shape reads cleanly at 18px.
    ring = np.clip(0.5 - np.abs(r_outer - 202.0) / 12.0, 0.0, 1.0) * 0.42
    crescent = np.clip(outer_circle * (1.0 - inner_cut), 0.0, 1.0)
    alpha = np.clip(np.maximum(crescent, ring), 0.0, 1.0)

    rgba = np.zeros((hi, hi, 4), dtype=np.uint8)
    rgba[:, :, 3] = np.clip(alpha * 255.0, 0, 255).astype(np.uint8)
    return Image.fromarray(rgba, "RGBA").resize((64, 64), Image.Resampling.LANCZOS)


def boost_small_icon(img_512: Image.Image, target_px: int) -> Image.Image:
    """Slightly boost the emerald crescent contrast for tiny 16px/24px Windows tray icons."""
    small = img_512.resize((target_px, target_px), Image.Resampling.LANCZOS)
    if target_px > 24:
        return small
    rgb = small.convert("RGB")
    alpha = small.getchannel("A")
    rgb = ImageEnhance.Color(rgb).enhance(1.35)
    rgb = ImageEnhance.Contrast(rgb).enhance(1.20)
    rgb = ImageEnhance.Brightness(rgb).enhance(1.12)
    out = rgb.convert("RGBA")
    out.putalpha(alpha)
    return out


def main() -> None:
    out_dir = Path(__file__).resolve().parent.parent / "assets"
    out_dir.mkdir(exist_ok=True)

    default_master = out_dir / "nolux-master.jpg"
    master = Path(sys.argv[1]) if len(sys.argv) > 1 else (default_master if default_master.is_file() else None)
    png_path = out_dir / "nolux.png"
    if master and master.is_file():
        icon_512 = extract_master_squircle(master)
        source_desc = str(master)
    elif png_path.is_file():
        icon_512 = Image.open(png_path).convert("RGBA").resize((512, 512), Image.Resampling.LANCZOS)
        source_desc = str(png_path)
    else:
        icon_512 = render_procedural_fallback()
        source_desc = "procedural fallback"

    icon_512.save(png_path, optimize=True)

    # Save multi-size ICO with enhanced small sizes for Windows taskbar/tray clarity.
    sizes = [256, 128, 64, 48, 32, 24, 16]
    frames = [boost_small_icon(icon_512, s) for s in sizes]
    ico_path = out_dir / "nolux.ico"
    frames[0].save(ico_path, format="ICO", append_images=frames[1:])

    menubar = render_menubar_template()
    menubar_path = out_dir / "nolux-menubar.png"
    menubar.save(menubar_path, optimize=True)

    print(f"Generated Nolux icons from {source_desc}:")
    for p in (png_path, ico_path, menubar_path):
        print(f"  {p.name}: {p.stat().st_size:,} bytes")


if __name__ == "__main__":
    main()
