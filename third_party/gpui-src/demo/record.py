#!/usr/bin/env python3
"""Records the GPUI Playground README demo GIFs by driving the real app on a private Xvfb display.

Run `demo/record.sh [scene ...]` (or `python3 demo/record.py [scene ...]`) on Linux
with Xvfb, xcompmgr, xdotool, xwininfo, ffmpeg, and Python 3 with Pillow.
Everything runs on a private virtual X11 display so it never touches or is
disturbed by the user's real desktop.
"""

import ctypes
import hashlib
import math
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

sys.path.insert(0, str(Path(__file__).parent))
import backdrop  # noqa: E402
import desktop  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
WORK = ROOT / "demo" / "out"
OUT = ROOT / "docs" / "demo"
BIN = Path(os.environ.get("GPUI_PLAYGROUND_BIN", ROOT / "target" / "debug" / "gpui_playground"))
SCALE = desktop.SCALE
FONT = "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"

# ---------------------------------------------------------------------------
# Fast direct X11 root-window capture via libX11 XGetImage
# ---------------------------------------------------------------------------

class _XImage(ctypes.Structure):
    _fields_ = [
        ("width", ctypes.c_int),
        ("height", ctypes.c_int),
        ("xoffset", ctypes.c_int),
        ("format", ctypes.c_int),
        ("data", ctypes.c_void_p),
        ("byte_order", ctypes.c_int),
        ("bitmap_unit", ctypes.c_int),
        ("bitmap_bit_order", ctypes.c_int),
        ("bitmap_pad", ctypes.c_int),
        ("depth", ctypes.c_int),
        ("bytes_per_line", ctypes.c_int),
        ("bits_per_pixel", ctypes.c_int),
    ]


class X11Grabber:
    """Fast root-window grabber using libX11 XGetImage (~6-12 ms/frame)."""

    def __init__(self, display_str: str):
        self.x11 = ctypes.CDLL("libX11.so.6")
        self.x11.XOpenDisplay.restype = ctypes.c_void_p
        self.x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
        self.x11.XDefaultScreen.argtypes = [ctypes.c_void_p]
        self.x11.XRootWindow.argtypes = [ctypes.c_void_p, ctypes.c_int]
        self.x11.XRootWindow.restype = ctypes.c_ulong
        self.x11.XGetImage.argtypes = [
            ctypes.c_void_p, ctypes.c_ulong,
            ctypes.c_int, ctypes.c_int, ctypes.c_uint, ctypes.c_uint,
            ctypes.c_ulong, ctypes.c_int,
        ]
        self.x11.XGetImage.restype = ctypes.POINTER(_XImage)
        self.x11.XDestroyImage.argtypes = [ctypes.POINTER(_XImage)]
        self.x11.XDestroyImage.restype = ctypes.c_int
        self.x11.XCloseDisplay.argtypes = [ctypes.c_void_p]

        self.dpy = self.x11.XOpenDisplay(display_str.encode())
        if not self.dpy:
            raise RuntimeError(f"XOpenDisplay({display_str!r}) failed")
        screen = self.x11.XDefaultScreen(self.dpy)
        self.root = self.x11.XRootWindow(self.dpy, screen)

    def grab_raw(self, x: int, y: int, w: int, h: int) -> tuple[bytes, int, int, int]:
        """Captures `(x, y, w, h)` from root window and returns `(bgrx_bytes, w, h, stride)`."""
        all_planes = 0xFFFFFFFFFFFFFFFF
        z_pixmap = 2
        ximg = self.x11.XGetImage(self.dpy, self.root, x, y, w, h, all_planes, z_pixmap)
        if not ximg:
            raise RuntimeError("XGetImage failed")
        try:
            img_s = ximg.contents
            stride = img_s.bytes_per_line
            raw = ctypes.string_at(img_s.data, stride * img_s.height)
            return raw, img_s.width, img_s.height, stride
        finally:
            self.x11.XDestroyImage(ximg)

    def close(self):
        if self.dpy:
            self.x11.XCloseDisplay(self.dpy)
            self.dpy = None


_GRABBER: X11Grabber | None = None


def get_grabber() -> X11Grabber:
    global _GRABBER
    if _GRABBER is None:
        _GRABBER = X11Grabber(os.environ["DISPLAY"])
    return _GRABBER


def private_display(backdrop_png: Path):
    """Starts Xvfb + xcompmgr + desktop backdrop on a free private X display."""
    global _GRABBER
    n = next(
        n
        for n in range(90, 200)
        if not Path(f"/tmp/.X11-unix/X{n}").exists() and not Path(f"/tmp/.X{n}-lock").exists()
    )
    proc = subprocess.Popen(
        ["Xvfb", f":{n}", "-screen", "0", f"{desktop.W}x{desktop.H}x24", "-nolisten", "tcp"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    for _ in range(50):
        if Path(f"/tmp/.X11-unix/X{n}").exists():
            break
        time.sleep(0.1)
    os.environ["DISPLAY"] = f":{n}"
    os.environ.pop("WAYLAND_DISPLAY", None)
    os.environ["XDG_SESSION_TYPE"] = "x11"
    lavapipe = Path("/usr/share/vulkan/icd.d/lvp_icd.json")
    if lavapipe.exists():
        os.environ.setdefault("VK_ICD_FILENAMES", str(lavapipe))
    procs = [proc]
    backdrop.set_root_pixmap(f":{n}", str(backdrop_png))
    if shutil.which("xcompmgr"):
        procs.append(
            subprocess.Popen(
                ["xcompmgr", "-c", "-r", "14", "-o", "0.45", "-l", "-14", "-t", "-10"],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
        )
    time.sleep(0.5)
    _GRABBER = X11Grabber(f":{n}")
    return procs


def close_display(procs):
    global _GRABBER
    if _GRABBER is not None:
        _GRABBER.close()
        _GRABBER = None
    for proc in reversed(procs):
        proc.terminate()


def run(*args, **kw):
    return subprocess.run(
        [str(a) for a in args], check=True, capture_output=True, text=True, **kw
    ).stdout


class Win:
    """An X11 window: id, title, absolute position and size in device pixels."""

    def __init__(self, wid, name, x, y, w, h):
        self.id, self.name, self.x, self.y, self.w, self.h = wid, name, x, y, w, h

    def __repr__(self):
        return f"Win({self.id}, {self.name!r}, {self.x},{self.y} {self.w}x{self.h})"


def top_level():
    tree = run("xwininfo", "-root", "-children")
    return [line.split()[0] for line in tree.splitlines() if line.strip().startswith("0x")]


def window_info(wid):
    info = run("xwininfo", "-id", wid)
    field = lambda label: int(info.split(label)[1].split()[0])  # noqa: E731
    name = info.split('"')[1] if info.count('"') >= 2 else ""
    mapped = "Map State: IsViewable" in info
    return (
        Win(
            wid,
            name,
            field("Absolute upper-left X:"),
            field("Absolute upper-left Y:"),
            field("Width:"),
            field("Height:"),
        ),
        mapped,
    )


def wait_window(pred, known, timeout=20.0):
    end = time.time() + timeout
    while time.time() < end:
        for wid in top_level():
            if wid not in known:
                try:
                    w, mapped = window_info(wid)
                except subprocess.CalledProcessError:
                    continue
                if mapped and pred(w):
                    return w
        time.sleep(0.12)
    raise RuntimeError("window did not appear in time")


class App:
    """Runs the real `gpui_playground` binary."""

    running = []

    def __init__(
        self,
        page: str | None = None,
        theme: str | None = None,
        accent: str | None = None,
        size: tuple[int, int] = (desktop.WIN_LOGICAL_W, desktop.WIN_LOGICAL_H),
    ):
        self.env = dict(
            os.environ,
            GPUI_X11_SCALE_FACTOR=str(SCALE),
        )
        cmd = [str(BIN), f"--size={size[0]}x{size[1]}"]
        if page:
            cmd.append(f"--page={page}")
        if theme:
            cmd.append(f"--theme={theme}")
        if accent:
            cmd.append(f"--accent={accent}")

        self.known = set(top_level())
        self.log = open(WORK / "app.log", "w")
        self.proc = subprocess.Popen(
            cmd,
            env=self.env,
            stdout=self.log,
            stderr=subprocess.STDOUT,
        )
        App.running.append(self)
        self.win = wait_window(lambda w: w.w >= 800 and w.h >= 500, self.known)
        # Allow fonts, shaders, and initial layout to settle.
        time.sleep(0.85)
        self.win, _ = window_info(self.win.id)

    @classmethod
    def close_all(cls):
        for app in list(cls.running):
            app.close()

    def close(self):
        if self not in App.running:
            return
        App.running.remove(self)
        self.proc.terminate()
        try:
            self.proc.wait(5)
        except subprocess.TimeoutExpired:
            self.proc.kill()
        self.log.close()


def ease(t: float) -> float:
    return 0.5 - math.cos(math.pi * t) / 2


class Rec:
    """Drives `gpui_playground` and captures composed root frames around `win`."""

    def __init__(
        self,
        win: Win,
        name: str,
        show_cursor: bool = True,
        pad_x: int = 44,
        pad_top: int = 34,
        pad_bottom: int = 68,
    ):
        self.win = win
        self.name = name
        self.dir = WORK / "frames" / name
        shutil.rmtree(self.dir, ignore_errors=True)
        self.dir.mkdir(parents=True)
        self.frames = []
        self.show_cursor = show_cursor
        self.pos = (win.w * 0.52, win.h * 0.52)
        self.text = None
        self.settle = 0.055

        self.x0 = max(0, int(win.x - pad_x))
        self.y0 = max(0, int(win.y - pad_top))
        self.x1 = min(desktop.W, int(win.x + win.w + pad_x))
        self.y1 = min(desktop.H, int(win.y + win.h + pad_bottom))
        self.crop_w = self.x1 - self.x0
        self.crop_h = self.y1 - self.y0

        if not show_cursor:
            run("xdotool", "mousemove", "2", "2")
        else:
            self.mouse(self.pos)

    def lp(self, lx: float, ly: float) -> tuple[float, float]:
        """Logical coordinates inside `win` -> device pixels relative to `win`."""
        return (lx * SCALE, ly * SCALE)

    def mouse(self, p: tuple[float, float]):
        run("xdotool", "mousemove", str(self.win.x + int(p[0])), str(self.win.y + int(p[1])))
        self.pos = p

    def _capture(self, ms: int):
        raw, w, h, stride = get_grabber().grab_raw(self.x0, self.y0, self.crop_w, self.crop_h)
        abs_x = self.pos[0] + self.win.x - self.x0
        abs_y = self.pos[1] + self.win.y - self.y0
        self.frames.append(
            dict(
                raw=raw,
                w=w,
                h=h,
                stride=stride,
                ms=ms,
                at=(abs_x, abs_y),
                show_cursor=self.show_cursor,
                caption=self.text,
            )
        )

    def frame(self, ms: int):
        if self.settle > 0:
            time.sleep(self.settle)
        self._capture(ms)

    def burst(self, duration_ms: int, step_ms: int = 45):
        """Captures live animation frames (GPU shaders, streaming text, spinners) at wall-clock pace."""
        end = time.monotonic() + duration_ms / 1000.0
        step_s = step_ms / 1000.0
        while True:
            t0 = time.monotonic()
            if t0 >= end:
                break
            self._capture(step_ms)
            dt = time.monotonic() - t0
            rem = step_s - dt
            if rem > 0.002:
                time.sleep(rem)

    def pause(self, ms: int):
        self.frame(ms)

    def caption(self, text: str | None):
        self.text = text

    def goto(self, p: tuple[float, float], ms: int = 340):
        self.show_cursor = True
        start = self.pos
        steps = max(1, ms // 42)
        for i in range(1, steps + 1):
            t = ease(i / steps)
            self.mouse((start[0] + (p[0] - start[0]) * t, start[1] + (p[1] - start[1]) * t))
            self.frame(42)

    def hover_sweep(self, points: list[tuple[float, float]], leg_ms: int = 320):
        self.show_cursor = True
        for p in points:
            self.goto(p, leg_ms)

    def click(self, p: tuple[float, float] | None = None, ms: int = 300, hold_ms: int = 180):
        self.show_cursor = True
        if p is not None:
            self.goto(p, ms)
        run("xdotool", "mousedown", "1")
        time.sleep(0.04)
        run("xdotool", "mouseup", "1")
        time.sleep(0.16)
        self._capture(hold_ms)

    def click_and_burst(
        self,
        p: tuple[float, float] | None = None,
        move_ms: int = 280,
        burst_ms: int = 700,
        step_ms: int = 45,
    ):
        """Clicks a control and immediately burst-records the resulting GPU shader or animation."""
        self.show_cursor = True
        if p is not None:
            self.goto(p, move_ms)
        run("xdotool", "mousedown", "1")
        time.sleep(0.035)
        run("xdotool", "mouseup", "1")
        self.burst(burst_ms, step_ms=step_ms)

    def right_click(self, p: tuple[float, float] | None = None, ms: int = 300, hold_ms: int = 260):
        self.show_cursor = True
        if p is not None:
            self.goto(p, ms)
        run("xdotool", "mousedown", "3")
        time.sleep(0.04)
        run("xdotool", "mouseup", "3")
        time.sleep(0.18)
        self._capture(hold_ms)

    def drag(
        self,
        a: tuple[float, float],
        b: tuple[float, float],
        move_ms: int = 260,
        drag_ms: int = 520,
        step_ms: int = 40,
        end_hold_ms: int = 200,
    ):
        self.show_cursor = True
        self.goto(a, move_ms)
        run("xdotool", "mousedown", "1")
        self.frame(70)
        steps = max(1, drag_ms // step_ms)
        for i in range(1, steps + 1):
            t = ease(i / steps)
            self.mouse((a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t))
            self.frame(step_ms)
        run("xdotool", "mouseup", "1")
        self.frame(end_hold_ms)

    def drag_path(
        self,
        points: list[tuple[float, float]],
        move_ms: int = 260,
        leg_ms: int = 420,
        step_ms: int = 42,
        end_hold_ms: int = 220,
    ):
        """Presses mouse at points[0], smoothly drags through points[1:], and releases."""
        self.show_cursor = True
        self.goto(points[0], move_ms)
        run("xdotool", "mousedown", "1")
        self.frame(60)
        for idx in range(len(points) - 1):
            a, b = points[idx], points[idx + 1]
            steps = max(1, leg_ms // step_ms)
            for i in range(1, steps + 1):
                t = ease(i / steps)
                self.mouse((a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t))
                self.frame(step_ms)
        run("xdotool", "mouseup", "1")
        self.frame(end_hold_ms)

    def scroll(self, p: tuple[float, float] | None, clicks: int, per_click_ms: int = 55):
        """Positive `clicks` scrolls down (X11 button 5); negative scrolls up (button 4)."""
        if p is not None:
            self.mouse(p)
        btn = "5" if clicks > 0 else "4"
        for _ in range(abs(clicks)):
            run("xdotool", "click", btn)
            self.frame(per_click_ms)

    def scroll_instant(self, p: tuple[float, float] | None, clicks: int):
        """Scrolls cleanly without recording intermediate ticks."""
        if p is not None:
            self.mouse(p)
        btn = "5" if clicks > 0 else "4"
        for _ in range(abs(clicks)):
            run("xdotool", "click", btn)
            time.sleep(0.02)
        time.sleep(0.18)

    def key(self, name: str, ms: int = 240):
        run("xdotool", "key", name)
        time.sleep(0.12)
        self._capture(ms)

    def type(self, text: str, per_char: int = 75):
        special = {":": "shift+semicolon"}
        for ch in text:
            if ch in special:
                run("xdotool", "key", special[ch])
            else:
                run("xdotool", "type", "--delay", "0", ch)
            self.frame(per_char)

    def save(self, width: int = 920):
        w, h = self.crop_w, self.crop_h
        out_w = min(width, w) // 2 * 2
        out_h = round(h * out_w / w) // 2 * 2
        arrow, (hx, hy) = cursor_sprite()

        frames_dir = self.dir / "png"
        frames_dir.mkdir()
        entries, last_hash = [], None
        for f in self.frames:
            img = Image.frombuffer(
                "RGB", (f["w"], f["h"]), f["raw"], "raw", "BGRX", f["stride"], 1
            ).copy()
            if f["show_cursor"]:
                img.paste(arrow, (int(f["at"][0] - hx), int(f["at"][1] - hy)), arrow)
            img = img.resize((out_w, out_h), Image.LANCZOS)
            if f["caption"]:
                draw_caption(img, f["caption"])
            digest = hashlib.md5(img.tobytes()).hexdigest()
            if digest == last_hash:
                entries[-1][1] += f["ms"]
                continue
            last_hash = digest
            path = frames_dir / f"{len(entries):04d}.png"
            img.save(path)
            entries.append([path, f["ms"]])

        listing = self.dir / "frames.txt"
        with open(listing, "w") as fh:
            fh.write("ffconcat version 1.0\n")
            for path, ms in entries:
                fh.write(f"file '{path}'\nduration {ms / 1000:.3f}\n")
            fh.write(f"file '{entries[-1][0]}'\n")

        OUT.mkdir(parents=True, exist_ok=True)
        gif = OUT / f"{self.name}.gif"
        palette = (
            "split[a][b];"
            "[a]palettegen=stats_mode=diff:max_colors=255[p];"
            "[b][p]paletteuse=dither=sierra2_4a:diff_mode=rectangle"
        )
        run(
            "ffmpeg",
            "-y",
            "-loglevel",
            "error",
            "-f",
            "concat",
            "-safe",
            "0",
            "-i",
            listing,
            "-vf",
            palette,
            "-loop",
            "0",
            gif,
        )
        print(
            f"{gif.relative_to(ROOT)}: {out_w}x{out_h}, {len(entries)} frames, "
            f"{gif.stat().st_size / 1e6:.2f} MB",
            flush=True,
        )


def cursor_sprite():
    s = SCALE
    pts = [(0, 0), (0, 17), (4, 13), (7, 20), (9.5, 19), (6.5, 12), (12, 12)]
    img = Image.new("RGBA", (int(16 * s), int(24 * s)), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    poly = [(1.5 * s + x * s, 1.5 * s + y * s) for x, y in pts]
    d.polygon(poly, fill=(20, 20, 20, 255), outline=(255, 255, 255, 255), width=max(1, int(1.4 * s)))
    return img, (int(1.5 * s), int(1.5 * s))


def draw_caption(img: Image.Image, text: str):
    d = ImageDraw.Draw(img)
    f = ImageFont.truetype(FONT, max(14, img.width // 56))
    tw = d.textlength(text, font=f)
    pad_x, pad_y = f.size * 0.9, f.size * 0.48
    w, h = tw + 2 * pad_x, f.size + 2 * pad_y
    x, y = (img.width - w) / 2, img.height - h - f.size * 0.55
    overlay = Image.new("RGBA", img.size, (0, 0, 0, 0))
    ImageDraw.Draw(overlay).rounded_rectangle(
        (x, y, x + w, y + h), h / 2, fill=(12, 15, 22, 224), outline=(255, 255, 255, 42), width=1
    )
    img.paste(overlay, (0, 0), overlay)
    d.text((x + pad_x, y + pad_y - f.size * 0.08), text, font=f, fill=(248, 250, 252))


if __name__ == "__main__":
    sys.modules["record"] = sys.modules[__name__]
    import scenes

    WORK.mkdir(parents=True, exist_ok=True)
    fixtures = desktop.build_all(WORK)
    wanted = sys.argv[1:] or list(scenes.ALL)
    display = private_display(fixtures["desktop_png"])
    try:
        for name in wanted:
            print(f"recording {name}...", flush=True)
            scenes.ALL[name]()
    finally:
        App.close_all()
        close_display(display)
