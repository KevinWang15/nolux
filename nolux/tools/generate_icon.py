"""Generate Nolux raster icons (PNG/ICO/tray/Menu Bar) from assets/nolux.svg.

Rendering priority when no explicit path is passed:
  1. assets/nolux.svg       (canonical vector source via rsvg-convert or librsvg2+cairo)
  2. assets/nolux-master.jpg (1024x1024 raster artwork via superellipse alpha extraction)
  3. Procedural Total Eclipse fallback so the script always works standalone.
"""
import ctypes
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image, ImageEnhance


def render_svg_rsvg(svg_path: Path, size: int) -> Image.Image:
    """Render an SVG to straight-alpha RGBA at `size x size` via rsvg-convert or librsvg2."""
    rsvg_bin = shutil.which("rsvg-convert")
    if rsvg_bin:
        with tempfile.NamedTemporaryFile(suffix=".png", delete=False) as tmp:
            tmp_path = Path(tmp.name)
        try:
            subprocess.run(
                [rsvg_bin, "-w", str(size), "-h", str(size), str(svg_path), "-o", str(tmp_path)],
                check=True,
            )
            return Image.open(tmp_path).convert("RGBA")
        finally:
            tmp_path.unlink(missing_ok=True)

    rsvg = ctypes.CDLL("librsvg-2.so.2")
    cairo = ctypes.CDLL("libcairo.so.2")
    gobj = ctypes.CDLL("libgobject-2.0.so.0")

    class RsvgRectangle(ctypes.Structure):
        _fields_ = [
            ("x", ctypes.c_double),
            ("y", ctypes.c_double),
            ("width", ctypes.c_double),
            ("height", ctypes.c_double),
        ]

    rsvg.rsvg_handle_new_from_file.argtypes = [ctypes.c_char_p, ctypes.c_void_p]
    rsvg.rsvg_handle_new_from_file.restype = ctypes.c_void_p
    rsvg.rsvg_handle_render_document.argtypes = [
        ctypes.c_void_p,
        ctypes.c_void_p,
        ctypes.POINTER(RsvgRectangle),
        ctypes.c_void_p,
    ]
    rsvg.rsvg_handle_render_document.restype = ctypes.c_int

    cairo.cairo_image_surface_create.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.c_int]
    cairo.cairo_image_surface_create.restype = ctypes.c_void_p
    cairo.cairo_image_surface_get_data.argtypes = [ctypes.c_void_p]
    cairo.cairo_image_surface_get_data.restype = ctypes.c_void_p
    cairo.cairo_image_surface_get_stride.argtypes = [ctypes.c_void_p]
    cairo.cairo_image_surface_get_stride.restype = ctypes.c_int
    cairo.cairo_create.argtypes = [ctypes.c_void_p]
    cairo.cairo_create.restype = ctypes.c_void_p
    cairo.cairo_surface_flush.argtypes = [ctypes.c_void_p]
    cairo.cairo_destroy.argtypes = [ctypes.c_void_p]
    cairo.cairo_surface_destroy.argtypes = [ctypes.c_void_p]
    gobj.g_object_unref.argtypes = [ctypes.c_void_p]

    handle = rsvg.rsvg_handle_new_from_file(str(svg_path).encode(), None)
    if not handle:
        raise RuntimeError(f"librsvg failed to load {svg_path}")

    surf = cairo.cairo_image_surface_create(0, size, size)  # CAIRO_FORMAT_ARGB32
    cr = cairo.cairo_create(surf)
    try:
        rect = RsvgRectangle(0.0, 0.0, float(size), float(size))
        if not rsvg.rsvg_handle_render_document(handle, cr, ctypes.byref(rect), None):
            raise RuntimeError(f"librsvg failed to render {svg_path}")
        cairo.cairo_surface_flush(surf)
        stride = cairo.cairo_image_surface_get_stride(surf)
        ptr = cairo.cairo_image_surface_get_data(surf)
        buf = ctypes.string_at(ptr, stride * size)
        arr = np.frombuffer(buf, dtype=np.uint8).reshape(size, stride // 4, 4)[:, :size, :].copy()
    finally:
        cairo.cairo_destroy(cr)
        cairo.cairo_surface_destroy(surf)
        gobj.g_object_unref(handle)

    # Cairo ARGB32 on little-endian is premultiplied BGRA -> straight RGBA.
    b = arr[:, :, 0].astype(np.float32)
    g = arr[:, :, 1].astype(np.float32)
    r = arr[:, :, 2].astype(np.float32)
    a = arr[:, :, 3].astype(np.float32)
    nz = a > 0
    out = np.zeros_like(arr)
    out[:, :, 0][nz] = np.clip(r[nz] * 255.0 / a[nz], 0, 255).astype(np.uint8)
    out[:, :, 1][nz] = np.clip(g[nz] * 255.0 / a[nz], 0, 255).astype(np.uint8)
    out[:, :, 2][nz] = np.clip(b[nz] * 255.0 / a[nz], 0, 255).astype(np.uint8)
    out[:, :, 3] = arr[:, :, 3]
    return Image.fromarray(out, "RGBA")


def extract_master_squircle(master_path: Path, size: int = 1024) -> Image.Image:
    im = Image.open(master_path).convert("RGBA")
    arr = np.array(im, dtype=np.float32)
    h, w, _ = arr.shape
    cx, cy = (w - 1) / 2.0, (h - 1) / 2.0
    half = w * (348.5 / 1024.0)
    n = 4.77

    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    dx = np.abs(xx - cx) / half
    dy = np.abs(yy - cy) / half
    dist = (np.power(dx, n) + np.power(dy, n)) ** (1.0 / n)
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

    canvas = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    inner = int(round(size * (480.0 / 512.0)))
    resized = cropped.resize((inner, inner), Image.Resampling.LANCZOS)
    offset = (size - inner) // 2
    canvas.alpha_composite(resized, (offset, offset))
    return canvas


def render_procedural_fallback(size: int = 1024) -> Image.Image:
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32)
    cx, cy = (size - 1) / 2.0, (size - 1) / 2.0
    half = size * (453.0 / 1024.0)
    n = 4.77

    dx = np.abs(xx - cx) / half
    dy = np.abs(yy - cy) / half
    dist = (np.power(dx, n) + np.power(dy, n)) ** (1.0 / n)
    alpha = np.clip(0.5 - (dist - 1.0) * half / 1.5, 0.0, 1.0)

    grad = np.clip(yy / size, 0.0, 1.0)
    r = 33.0 * (1.0 - grad) + 13.0 * grad
    g = 36.0 * (1.0 - grad) + 15.0 * grad
    b = 41.0 * (1.0 - grad) + 20.0 * grad

    rim = np.exp(-(((dist - 0.992) * half) ** 2) / 4.0) * (0.45 + 0.55 * (1.0 - grad))
    r += rim * 70.0
    g += rim * 76.0
    b += rim * 84.0

    ox, oy = cx - size * 0.018, cy - size * 0.018
    r_glow = np.sqrt((xx - ox) ** 2 + (yy - oy) ** 2)
    corona = np.exp(-((r_glow - size * 0.26) ** 2) / (2.0 * (size * 0.014) ** 2))
    angle = np.arctan2(yy - cy, xx - cx)
    arc_weight = np.clip(0.5 + 0.5 * np.cos(angle + 2.356), 0.0, 1.0) ** 1.6
    glow = corona * arc_weight
    r += glow * 102.0
    g += glow * 217.0
    b += glow * 173.0

    r_orb = np.sqrt((xx - cx) ** 2 + (yy - cy) ** 2)
    orb_mask = np.clip(0.5 - (r_orb - size * 0.252) / 1.5, 0.0, 1.0)
    r *= 1.0 - orb_mask
    g *= 1.0 - orb_mask
    b *= 1.0 - orb_mask

    rgba = np.stack([r, g, b, alpha * 255.0], axis=-1)
    return Image.fromarray(np.clip(rgba, 0, 255).astype(np.uint8), "RGBA")


def render_menubar_template() -> Image.Image:
    """Crisp monochrome asymmetric eclipse glyph (64x64 @2x -> 18x18pt template on macOS)."""
    hi = 512
    yy, xx = np.mgrid[0:hi, 0:hi].astype(np.float32)
    cx, cy = (hi - 1) / 2.0, (hi - 1) / 2.0

    r_outer = np.sqrt((xx - cx) ** 2 + (yy - cy) ** 2)
    outer_circle = np.clip(0.5 - (r_outer - 210.0) / 1.5, 0.0, 1.0)

    ix, iy = cx + 46.0, cy + 46.0
    r_inner = np.sqrt((xx - ix) ** 2 + (yy - iy) ** 2)
    inner_cut = np.clip(0.5 - (r_inner - 178.0) / 1.5, 0.0, 1.0)

    ring = np.clip(0.5 - np.abs(r_outer - 202.0) / 12.0, 0.0, 1.0) * 0.42
    crescent = np.clip(outer_circle * (1.0 - inner_cut), 0.0, 1.0)
    alpha = np.clip(np.maximum(crescent, ring), 0.0, 1.0)

    rgba = np.zeros((hi, hi, 4), dtype=np.uint8)
    rgba[:, :, 3] = np.clip(alpha * 255.0, 0, 255).astype(np.uint8)
    return Image.fromarray(rgba, "RGBA").resize((64, 64), Image.Resampling.LANCZOS)


def boost_small_icon(master_img: Image.Image, target_px: int) -> Image.Image:
    """Slightly boost emerald crescent contrast for tiny 16px/24px Windows tray/taskbar icons."""
    small = master_img.resize((target_px, target_px), Image.Resampling.LANCZOS)
    if target_px > 32:
        return small
    rgb = small.convert("RGB")
    alpha = small.getchannel("A")
    rgb = ImageEnhance.Color(rgb).enhance(1.30 if target_px <= 24 else 1.15)
    rgb = ImageEnhance.Contrast(rgb).enhance(1.18 if target_px <= 24 else 1.08)
    rgb = ImageEnhance.Brightness(rgb).enhance(1.10 if target_px <= 24 else 1.04)
    out = rgb.convert("RGBA")
    out.putalpha(alpha)
    return out


def main() -> None:
    out_dir = Path(__file__).resolve().parent.parent / "assets"
    out_dir.mkdir(exist_ok=True)

    default_svg = out_dir / "nolux.svg"
    default_jpg = out_dir / "nolux-master.jpg"
    src = Path(sys.argv[1]) if len(sys.argv) > 1 else (
        default_svg if default_svg.is_file() else (default_jpg if default_jpg.is_file() else None)
    )

    if src and src.is_file() and src.suffix.lower() == ".svg":
        icon_1024 = render_svg_rsvg(src, 1024)
        source_desc = str(src)
    elif src and src.is_file():
        icon_1024 = extract_master_squircle(src, 1024)
        source_desc = str(src)
    else:
        icon_1024 = render_procedural_fallback(1024)
        source_desc = "procedural fallback"

    png_path = out_dir / "nolux.png"
    icon_1024.save(png_path, optimize=True)

    # Compact 64x64 RGBA PNG for the Windows system tray HICON.
    tray_path = out_dir / "nolux-tray.png"
    icon_1024.resize((64, 64), Image.Resampling.LANCZOS).save(tray_path, optimize=True)

    # Multi-size Windows ICO (256 down to 16) with enhanced contrast at small sizes.
    sizes = [256, 128, 64, 48, 32, 24, 16]
    frames = [boost_small_icon(icon_1024, s) for s in sizes]
    ico_path = out_dir / "nolux.ico"
    frames[0].save(ico_path, format="ICO", append_images=frames[1:])

    menubar = render_menubar_template()
    menubar_path = out_dir / "nolux-menubar.png"
    menubar.save(menubar_path, optimize=True)

    print(f"Generated Nolux icons from {source_desc}:")
    for p in (png_path, tray_path, ico_path, menubar_path):
        im = Image.open(p)
        print(f"  {p.name:18s}: {im.size[0]}x{im.size[1]} ({p.stat().st_size:,} bytes)")


if __name__ == "__main__":
    main()
