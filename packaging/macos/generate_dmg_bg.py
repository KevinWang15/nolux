#!/usr/bin/env python3
"""Generate the macOS DMG installer background SVG and 1x/2x Retina PNGs.

Outputs in packaging/macos/:
  - dmg-background.svg      (660x400 pt canonical vector source)
  - dmg-background.png      (660x400 px @ 72 DPI for 1x displays)
  - dmg-background@2x.png   (1320x800 px @ 144 DPI for Retina displays)

Finder layout coordinates (content area 660x400 pt, 128x128 pt icons):
  - Nolux.app    : (185, 190)
  - Applications : (475, 190)

Requires librsvg2 + libcairo (or `rsvg-convert` on PATH), numpy, and Pillow.
"""
import ctypes
import math
import shutil
import subprocess
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image

LOGICAL_W = 660
LOGICAL_H = 400
APP_ICON_POS = (185.0, 190.0)
APPS_ICON_POS = (475.0, 190.0)


def superellipse_path(cx: float, cy: float, half: float, n: float = 4.77) -> str:
    """Exact 8-segment cubic-Bezier fit to |x/a|^n + |y/a|^n = 1 (matching nolux.svg)."""
    k1, k2 = 0.461737, 0.146526
    m = 2.0 ** (-1.0 / n)
    segs = [
        ((k1, -1), (m - k2, -m - k2), (m, -m)),
        ((m + k2, -m + k2), (1, -k1), (1, 0)),
        ((1, k1), (m + k2, m - k2), (m, m)),
        ((m - k2, m + k2), (k1, 1), (0, 1)),
        ((-k1, 1), (-m + k2, m + k2), (-m, m)),
        ((-m - k2, m - k2), (-1, k1), (-1, 0)),
        ((-1, -k1), (-m - k2, -m + k2), (-m, -m)),
        ((-m + k2, -m - k2), (-k1, -1), (0, -1)),
    ]

    def pt(x: float, y: float) -> str:
        return f"{cx + x * half:.2f} {cy + y * half:.2f}"

    return " ".join(
        [f"M {pt(0, -1)}"]
        + [f"C {pt(*a1)}, {pt(*a2)}, {pt(*a3)}" for a1, a2, a3 in segs]
        + ["Z"]
    )


def build_dmg_svg() -> str:
    w, h = LOGICAL_W, LOGICAL_H
    lx, ly = APP_ICON_POS
    rx, ry = APPS_ICON_POS

    # Precision Eclipse Dial radial ticks around the Nolux.app cradle (r=74..80.5).
    ticks = []
    num_ticks = 72
    for i in range(num_ticks):
        deg = -180.0 + i * (360.0 / num_ticks)
        rad = math.radians(deg)
        is_major = (i % 6 == 0)
        r_in = 74.0 if is_major else 75.8
        r_out = 80.5 if is_major else 79.2
        x1, y1 = lx + math.cos(rad) * r_in, ly + math.sin(rad) * r_in
        x2, y2 = lx + math.cos(rad) * r_out, ly + math.sin(rad) * r_out
        diff = math.cos(math.radians(deg + 132.0))
        glow_w = max(0.0, 0.5 + 0.5 * diff) ** 2.2
        if glow_w > 0.22:
            color = "#84f4ce"
            op = (0.14 + 0.58 * glow_w) * (1.0 if is_major else 0.72)
        else:
            color = "#8fa1b3"
            op = 0.16 if is_major else 0.08
        sw = 1.25 if is_major else 0.75
        ticks.append(
            f'    <line x1="{x1:.2f}" y1="{y1:.2f}" x2="{x2:.2f}" y2="{y2:.2f}" '
            f'stroke="{color}" stroke-width="{sw:.2f}" stroke-opacity="{op:.3f}" stroke-linecap="round"/>'
        )
    ticks_svg = "\n".join(ticks)

    # Outer orbital scale ticks on wide background arc centered at (lx, ly).
    outer_ticks = []
    for deg in range(-75, 80, 5):
        rad = math.radians(deg)
        is_maj = (deg % 15 == 0)
        r1 = 200.0 if is_maj else 202.0
        r2 = 207.0 if is_maj else 205.5
        x1, y1 = lx + math.cos(rad) * r1, ly + math.sin(rad) * r1
        x2, y2 = lx + math.cos(rad) * r2, ly + math.sin(rad) * r2
        op = 0.11 if is_maj else 0.055
        outer_ticks.append(
            f'    <line x1="{x1:.2f}" y1="{y1:.2f}" x2="{x2:.2f}" y2="{y2:.2f}" '
            f'stroke="#7ef0c8" stroke-width="{1.0 if is_maj else 0.65}" stroke-opacity="{op:.3f}" stroke-linecap="round"/>'
        )
    outer_ticks_svg = "\n".join(outer_ticks)

    # Applications drop-target superellipse + corner reticle brackets.
    drop_sq = superellipse_path(rx, ry, 68.0)
    drop_sq_inner = superellipse_path(rx, ry, 62.5)
    b_off, b_len, b_rad = 74.5, 10.5, 13.5
    brackets = (
        f'    <path d="M {rx-b_off:.1f} {ry-b_off+b_len+b_rad:.1f} L {rx-b_off:.1f} {ry-b_off+b_rad:.1f} '
        f'Q {rx-b_off:.1f} {ry-b_off:.1f} {rx-b_off+b_rad:.1f} {ry-b_off:.1f} L {rx-b_off+b_len+b_rad:.1f} {ry-b_off:.1f}" '
        f'fill="none" stroke="#84f4ce" stroke-width="1.35" stroke-opacity="0.48" stroke-linecap="round"/>\n'
        f'    <path d="M {rx+b_off-b_len-b_rad:.1f} {ry-b_off:.1f} L {rx+b_off-b_rad:.1f} {ry-b_off:.1f} '
        f'Q {rx+b_off:.1f} {ry-b_off:.1f} {rx+b_off:.1f} {ry-b_off+b_rad:.1f} L {rx+b_off:.1f} {ry-b_off+b_len+b_rad:.1f}" '
        f'fill="none" stroke="#84f4ce" stroke-width="1.35" stroke-opacity="0.34" stroke-linecap="round"/>\n'
        f'    <path d="M {rx-b_off:.1f} {ry+b_off-b_len-b_rad:.1f} L {rx-b_off:.1f} {ry+b_off-b_rad:.1f} '
        f'Q {rx-b_off:.1f} {ry+b_off:.1f} {rx-b_off+b_rad:.1f} {ry+b_off:.1f} L {rx-b_off+b_len+b_rad:.1f} {ry+b_off:.1f}" '
        f'fill="none" stroke="#84f4ce" stroke-width="1.35" stroke-opacity="0.34" stroke-linecap="round"/>\n'
        f'    <path d="M {rx+b_off-b_len-b_rad:.1f} {ry+b_off:.1f} L {rx+b_off-b_rad:.1f} {ry+b_off:.1f} '
        f'Q {rx+b_off:.1f} {ry+b_off:.1f} {rx+b_off:.1f} {ry+b_off-b_rad:.1f} L {rx+b_off:.1f} {ry+b_off-b_len-b_rad:.1f}" '
        f'fill="none" stroke="#84f4ce" stroke-width="1.35" stroke-opacity="0.24" stroke-linecap="round"/>'
    )

    stars = [
        (56, 62, 1.05, 0.28),
        (108, 330, 0.9, 0.22),
        (288, 92, 0.9, 0.24),
        (588, 74, 1.05, 0.26),
        (608, 294, 0.9, 0.20),
        (398, 332, 0.85, 0.18),
        (76, 166, 0.8, 0.18),
        (546, 114, 0.85, 0.20),
    ]
    stars_svg = "\n".join(
        f'    <circle cx="{x}" cy="{y}" r="{r}" fill="#a7f7dd" opacity="{op}"/>'
        for x, y, r, op in stars
    )

    return f'''<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">
  <defs>
    <!-- Deep 0-nit obsidian canvas base gradient -->
    <linearGradient id="bg-base" x1="0.15" y1="0.0" x2="0.85" y2="1.0">
      <stop offset="0%" stop-color="#0d131a"/>
      <stop offset="45%" stop-color="#080c11"/>
      <stop offset="100%" stop-color="#05070a"/>
    </linearGradient>

    <!-- Soft emerald-mint atmospheric eclipse glow radiating from left cradle -->
    <radialGradient id="eclipse-corona-wide" gradientUnits="userSpaceOnUse" cx="{lx-16:.1f}" cy="{ly-16:.1f}" r="225">
      <stop offset="0%" stop-color="#58eab9" stop-opacity="0.19"/>
      <stop offset="38%" stop-color="#3bc99c" stop-opacity="0.09"/>
      <stop offset="70%" stop-color="#1f705c" stop-opacity="0.025"/>
      <stop offset="100%" stop-color="#080c11" stop-opacity="0"/>
    </radialGradient>

    <!-- Ring-shaped eclipse corona aura around left cradle -->
    <radialGradient id="eclipse-corona-ring" gradientUnits="userSpaceOnUse" cx="{lx-8:.1f}" cy="{ly-8:.1f}" r="102">
      <stop offset="0%" stop-color="#05070b" stop-opacity="0.72"/>
      <stop offset="48%" stop-color="#080e14" stop-opacity="0.45"/>
      <stop offset="68%" stop-color="#74f0c6" stop-opacity="0.28"/>
      <stop offset="82%" stop-color="#48d6a8" stop-opacity="0.12"/>
      <stop offset="100%" stop-color="#1d6552" stop-opacity="0"/>
    </radialGradient>

    <!-- Dark recessed 0-nit crater revealed when dragging Nolux.app -->
    <radialGradient id="crater-fill" gradientUnits="userSpaceOnUse" cx="{lx:.1f}" cy="{ly:.1f}" r="66">
      <stop offset="0%" stop-color="#040609" stop-opacity="0.92"/>
      <stop offset="75%" stop-color="#060a0f" stop-opacity="0.86"/>
      <stop offset="100%" stop-color="#0c151d" stop-opacity="0.55"/>
    </radialGradient>

    <!-- Subtle top wordmark ambient backlight -->
    <radialGradient id="header-glow" gradientUnits="userSpaceOnUse" cx="330" cy="44" r="145">
      <stop offset="0%" stop-color="#84f4ce" stop-opacity="0.065"/>
      <stop offset="60%" stop-color="#4fd9ac" stop-opacity="0.018"/>
      <stop offset="100%" stop-color="#080c11" stop-opacity="0"/>
    </radialGradient>

    <!-- Subtle cool-emerald reflection inside Applications drop target -->
    <radialGradient id="drop-zone-glow" gradientUnits="userSpaceOnUse" cx="{rx-20:.1f}" cy="{ry-20:.1f}" r="115">
      <stop offset="0%" stop-color="#6aecc2" stop-opacity="0.085"/>
      <stop offset="55%" stop-color="#2f665a" stop-opacity="0.03"/>
      <stop offset="100%" stop-color="#05070a" stop-opacity="0"/>
    </radialGradient>

    <!-- Drop zone glass recessed fill -->
    <linearGradient id="drop-fill" x1="0.2" y1="0.0" x2="0.8" y2="1.0">
      <stop offset="0%" stop-color="#0e161d" stop-opacity="0.72"/>
      <stop offset="100%" stop-color="#06090d" stop-opacity="0.84"/>
    </linearGradient>

    <!-- Drop zone border gradient -->
    <linearGradient id="drop-stroke" x1="0.1" y1="0.0" x2="0.9" y2="1.0">
      <stop offset="0%" stop-color="#7ef2ca" stop-opacity="0.32"/>
      <stop offset="50%" stop-color="#64788c" stop-opacity="0.16"/>
      <stop offset="100%" stop-color="#475569" stop-opacity="0.10"/>
    </linearGradient>

    <!-- Eclipse-beam horizontal drag arrow light stream -->
    <linearGradient id="beam-grad" gradientUnits="userSpaceOnUse" x1="282" y1="{ly:.1f}" x2="380" y2="{ly:.1f}">
      <stop offset="0%" stop-color="#58eab9" stop-opacity="0"/>
      <stop offset="28%" stop-color="#62ecb9" stop-opacity="0.34"/>
      <stop offset="72%" stop-color="#8bf6d4" stop-opacity="0.82"/>
      <stop offset="100%" stop-color="#d4fff1" stop-opacity="1"/>
    </linearGradient>

    <!-- Wide orbital ring fade gradient -->
    <radialGradient id="orbit-fade" gradientUnits="userSpaceOnUse" cx="{lx:.1f}" cy="{ly:.1f}" r="365">
      <stop offset="0%" stop-color="#8cf4d0" stop-opacity="0.22"/>
      <stop offset="45%" stop-color="#64d8b4" stop-opacity="0.10"/>
      <stop offset="85%" stop-color="#475569" stop-opacity="0.04"/>
      <stop offset="100%" stop-color="#475569" stop-opacity="0"/>
    </radialGradient>

    <!-- Bottom glass capsule border -->
    <linearGradient id="pill-border" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0%" stop-color="#8cf4d0" stop-opacity="0.26"/>
      <stop offset="100%" stop-color="#94a3b8" stop-opacity="0.08"/>
    </linearGradient>

    <!-- Top glass edge sheen -->
    <linearGradient id="top-sheen" x1="0" y1="0" x2="1" y2="0">
      <stop offset="0%" stop-color="#7ef0c8" stop-opacity="0"/>
      <stop offset="30%" stop-color="#a7f7dd" stop-opacity="0.16"/>
      <stop offset="50%" stop-color="#ffffff" stop-opacity="0.22"/>
      <stop offset="70%" stop-color="#a7f7dd" stop-opacity="0.14"/>
      <stop offset="100%" stop-color="#7ef0c8" stop-opacity="0"/>
    </linearGradient>

    <!-- Filters (sRGB for smooth photographic bloom) -->
    <filter id="beam-bloom-wide" x="-40%" y="-200%" width="180%" height="500%" color-interpolation-filters="sRGB">
      <feGaussianBlur stdDeviation="8"/>
    </filter>
    <filter id="beam-bloom-tight" x="-30%" y="-150%" width="160%" height="400%" color-interpolation-filters="sRGB">
      <feGaussianBlur stdDeviation="2.4"/>
    </filter>
    <filter id="dot-glow" x="-150%" y="-150%" width="400%" height="400%" color-interpolation-filters="sRGB">
      <feGaussianBlur stdDeviation="3.0"/>
    </filter>
    <filter id="arc-glow" x="-25%" y="-25%" width="150%" height="150%" color-interpolation-filters="sRGB">
      <feGaussianBlur stdDeviation="3.8"/>
    </filter>
  </defs>

  <!-- 1. Deep 0-nit obsidian backdrop -->
  <rect width="{w}" height="{h}" fill="url(#bg-base)"/>
  <rect width="{w}" height="{h}" fill="url(#eclipse-corona-wide)"/>
  <rect width="{w}" height="{h}" fill="url(#drop-zone-glow)"/>
  <rect width="{w}" height="{h}" fill="url(#header-glow)"/>

  <!-- 2. Concentric astronomical orbital rings radiating from Eclipse cradle -->
  <g fill="none">
    <circle cx="{lx:.1f}" cy="{ly:.1f}" r="114" stroke="url(#orbit-fade)" stroke-width="0.8"/>
    <circle cx="{lx:.1f}" cy="{ly:.1f}" r="160" stroke="url(#orbit-fade)" stroke-width="0.7" stroke-dasharray="2 6"/>
    <circle cx="{lx:.1f}" cy="{ly:.1f}" r="204" stroke="url(#orbit-fade)" stroke-width="0.8"/>
    <circle cx="{lx:.1f}" cy="{ly:.1f}" r="290" stroke="url(#orbit-fade)" stroke-width="0.75"/>
    <circle cx="{lx:.1f}" cy="{ly:.1f}" r="380" stroke="url(#orbit-fade)" stroke-width="0.65" stroke-dasharray="3 7"/>
  </g>
  <g>
{outer_ticks_svg}
  </g>
  <g>
{stars_svg}
  </g>

  <!-- 3. Left Pedestal: Eclipse Dial Cradle centered at Nolux.app (185, 190) -->
  <circle cx="{lx:.1f}" cy="{ly:.1f}" r="102" fill="url(#eclipse-corona-ring)"/>
  <circle cx="{lx:.1f}" cy="{ly:.1f}" r="66" fill="url(#crater-fill)"/>
  <path d="M {lx - 70.5*math.cos(math.radians(15)):.2f} {ly + 70.5*math.sin(math.radians(15)):.2f} A 70.5 70.5 0 0 1 {lx + 70.5*math.cos(math.radians(52)):.2f} {ly - 70.5*math.sin(math.radians(52)):.2f}"
        fill="none" stroke="#84f4ce" stroke-width="2.4" stroke-opacity="0.52" stroke-linecap="round" filter="url(#arc-glow)"/>
  <circle cx="{lx:.1f}" cy="{ly:.1f}" r="70.5" fill="none" stroke="#7ef2ca" stroke-width="0.85" stroke-opacity="0.20"/>
  <g>
{ticks_svg}
  </g>

  <!-- 4. Right Pedestal: Drop Target centered at Applications (475, 190) -->
  <path d="{drop_sq}" fill="url(#drop-fill)" stroke="url(#drop-stroke)" stroke-width="1.2"/>
  <path d="{drop_sq_inner}" fill="none" stroke="#7ef2ca" stroke-width="0.9" stroke-opacity="0.18" stroke-dasharray="4 5"/>
  <g>
{brackets}
  </g>

  <!-- 5. Eclipse-Beam Drag Trajectory Bridge -->
  <g>
    <line x1="286" y1="{ly:.1f}" x2="374" y2="{ly:.1f}" stroke="url(#beam-grad)" stroke-width="6" stroke-linecap="round" opacity="0.55" filter="url(#beam-bloom-wide)"/>
    <path d="M 364 {ly-12:.1f} L 378 {ly:.1f} L 364 {ly+12:.1f}" fill="none" stroke="#7ef2ca" stroke-width="4.5" stroke-linecap="round" stroke-linejoin="round" opacity="0.55" filter="url(#beam-bloom-wide)"/>

    <line x1="284" y1="{ly:.1f}" x2="375" y2="{ly:.1f}" stroke="url(#beam-grad)" stroke-width="1.8" stroke-linecap="round" filter="url(#beam-bloom-tight)" opacity="0.85"/>
    <line x1="284" y1="{ly:.1f}" x2="375" y2="{ly:.1f}" stroke="url(#beam-grad)" stroke-width="1.25" stroke-linecap="round"/>

    <path d="M 326 {ly-8.5:.1f} L 334.5 {ly:.1f} L 326 {ly+8.5:.1f}" fill="none" stroke="#7ef2ca" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" opacity="0.24"/>
    <path d="M 345 {ly-10:.1f} L 355 {ly:.1f} L 345 {ly+10:.1f}" fill="none" stroke="#92f5d3" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" opacity="0.50"/>
    <path d="M 364 {ly-11.5:.1f} L 376 {ly:.1f} L 364 {ly+11.5:.1f}" fill="none" stroke="#9bf7d8" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round" opacity="0.55" filter="url(#beam-bloom-tight)"/>
    <path d="M 364 {ly-11.5:.1f} L 376 {ly:.1f} L 364 {ly+11.5:.1f}" fill="none" stroke="#e4fff6" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" opacity="0.98"/>
  </g>

  <!-- 6. Header: Nolux Wordmark & Subtitle -->
  <g text-anchor="middle">
    <text x="{w/2:.1f}" y="50" font-family="'SF Pro Display', 'Lato', 'Helvetica Neue', sans-serif" font-size="25" font-weight="600" letter-spacing="1.4" fill="#eef4f8">Nolux</text>
    <text x="{w/2:.1f}" y="69" font-family="'SF Pro Display', 'Lato', 'Helvetica Neue', sans-serif" font-size="9.5" font-weight="500" letter-spacing="2.8" fill="#76899b">0-NIT HDR  &#183;  EDR OLED SCREENSAVER</text>
  </g>

  <!-- 7. Bottom Instruction Glass Capsule -->
  <g>
    <rect x="205" y="338" width="250" height="30" rx="15" fill="#0a1016" fill-opacity="0.82" stroke="url(#pill-border)" stroke-width="1"/>
    <circle cx="225" cy="353" r="3.4" fill="#6ef0c4" opacity="0.7" filter="url(#dot-glow)"/>
    <circle cx="225" cy="353" r="2.6" fill="#9bf7d8"/>
    <text x="238" y="357" text-anchor="start" font-family="'SF Pro Text', 'Lato', 'Helvetica Neue', sans-serif" font-size="11.5" font-weight="500" letter-spacing="0.2" fill="#98aab9">
      Drag <tspan fill="#e8f3f7" font-weight="600">Nolux</tspan> to <tspan fill="#e8f3f7" font-weight="600">Applications</tspan> to install
    </text>
  </g>

  <!-- 8. Hairline top glass specular edge -->
  <line x1="0" y1="0.5" x2="{w}" y2="0.5" stroke="url(#top-sheen)" stroke-width="1"/>
</svg>
'''


def render_svg_rsvg(svg_path: Path, width: int, height: int) -> Image.Image:
    rsvg_bin = shutil.which("rsvg-convert")
    if rsvg_bin:
        with tempfile.NamedTemporaryFile(suffix=".png", delete=False) as tmp:
            tmp_path = Path(tmp.name)
        try:
            subprocess.run(
                [rsvg_bin, "-w", str(width), "-h", str(height), str(svg_path), "-o", str(tmp_path)],
                check=True,
            )
            return Image.open(tmp_path).convert("RGB")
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

    surf = cairo.cairo_image_surface_create(0, width, height)  # CAIRO_FORMAT_ARGB32
    cr = cairo.cairo_create(surf)
    try:
        rect = RsvgRectangle(0.0, 0.0, float(width), float(height))
        if not rsvg.rsvg_handle_render_document(handle, cr, ctypes.byref(rect), None):
            raise RuntimeError(f"librsvg failed to render {svg_path}")
        cairo.cairo_surface_flush(surf)
        stride = cairo.cairo_image_surface_get_stride(surf)
        ptr = cairo.cairo_image_surface_get_data(surf)
        buf = ctypes.string_at(ptr, stride * height)
        arr = np.frombuffer(buf, dtype=np.uint8).reshape(height, stride // 4, 4)[:, :width, :].copy()
    finally:
        cairo.cairo_destroy(cr)
        cairo.cairo_surface_destroy(surf)
        gobj.g_object_unref(handle)

    # Background is fully opaque -> Cairo premultiplied BGRA maps directly to RGB.
    rgb = np.stack([arr[:, :, 2], arr[:, :, 1], arr[:, :, 0]], axis=-1)
    return Image.fromarray(rgb, "RGB")


def main() -> None:
    out_dir = Path(__file__).resolve().parent
    svg_path = out_dir / "dmg-background.svg"
    png_1x = out_dir / "dmg-background.png"
    png_2x = out_dir / "dmg-background@2x.png"

    svg_path.write_text(build_dmg_svg(), encoding="utf-8")

    img_1x = render_svg_rsvg(svg_path, LOGICAL_W, LOGICAL_H)
    img_1x.save(png_1x, optimize=True, dpi=(72, 72))

    img_2x = render_svg_rsvg(svg_path, LOGICAL_W * 2, LOGICAL_H * 2)
    img_2x.save(png_2x, optimize=True, dpi=(144, 144))

    for p in (svg_path, png_1x, png_2x):
        print(f"  {p.name:24s}: {p.stat().st_size:,} bytes")


if __name__ == "__main__":
    main()
