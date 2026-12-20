#!/usr/bin/env python3
"""Sets the X11 root window background pixmap on the private Xvfb display.

Setting the root pixmap (and `_XROOTPMAP_ID` / `ESETROOT_PMAP_ID` for xcompmgr)
gives GPUI's windows and translucent popups a crisp desktop behind them without
creating a second X11 window that could steal input focus.
"""

import ctypes
import sys

from PIL import Image


def set_root_pixmap(display_str: str, img_path: str) -> None:
    x11 = ctypes.CDLL("libX11.so.6")
    x11.XOpenDisplay.restype = ctypes.c_void_p
    x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
    dpy = x11.XOpenDisplay(display_str.encode())
    if not dpy:
        raise RuntimeError(f"XOpenDisplay({display_str!r}) failed")

    x11.XDefaultScreen.argtypes = [ctypes.c_void_p]
    screen = x11.XDefaultScreen(dpy)
    x11.XRootWindow.argtypes = [ctypes.c_void_p, ctypes.c_int]
    x11.XRootWindow.restype = ctypes.c_ulong
    root = x11.XRootWindow(dpy, screen)
    x11.XDefaultVisual.argtypes = [ctypes.c_void_p, ctypes.c_int]
    x11.XDefaultVisual.restype = ctypes.c_void_p
    visual = x11.XDefaultVisual(dpy, screen)
    x11.XDefaultDepth.argtypes = [ctypes.c_void_p, ctypes.c_int]
    depth = x11.XDefaultDepth(dpy, screen)

    im = Image.open(img_path).convert("RGBA")
    w, h = im.size
    r, g, b, a = im.split()
    bgra = Image.merge("RGBA", (b, g, r, a)).tobytes()
    buf = ctypes.create_string_buffer(bgra)

    x11.XCreatePixmap.argtypes = [
        ctypes.c_void_p, ctypes.c_ulong, ctypes.c_uint, ctypes.c_uint, ctypes.c_uint,
    ]
    x11.XCreatePixmap.restype = ctypes.c_ulong
    pixmap = x11.XCreatePixmap(dpy, root, w, h, depth)

    x11.XCreateGC.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_void_p]
    x11.XCreateGC.restype = ctypes.c_void_p
    gc = x11.XCreateGC(dpy, pixmap, 0, None)

    x11.XCreateImage.argtypes = [
        ctypes.c_void_p, ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_int,
        ctypes.c_char_p, ctypes.c_uint, ctypes.c_uint, ctypes.c_int, ctypes.c_int,
    ]
    x11.XCreateImage.restype = ctypes.c_void_p
    ximg = x11.XCreateImage(dpy, visual, depth, 2, 0, buf, w, h, 32, w * 4)
    if not ximg:
        raise RuntimeError("XCreateImage failed")

    x11.XPutImage.argtypes = [
        ctypes.c_void_p, ctypes.c_ulong, ctypes.c_void_p, ctypes.c_void_p,
        ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_uint, ctypes.c_uint,
    ]
    x11.XPutImage(dpy, pixmap, gc, ximg, 0, 0, 0, 0, w, h)

    x11.XSetWindowBackgroundPixmap.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_ulong]
    x11.XSetWindowBackgroundPixmap(dpy, root, pixmap)

    x11.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
    x11.XInternAtom.restype = ctypes.c_ulong
    x11.XChangeProperty.argtypes = [
        ctypes.c_void_p, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_ulong,
        ctypes.c_int, ctypes.c_int, ctypes.c_void_p, ctypes.c_int,
    ]
    pmap_val = ctypes.c_ulong(pixmap)
    for atom_name in (b"_XROOTPMAP_ID", b"ESETROOT_PMAP_ID"):
        atom = x11.XInternAtom(dpy, atom_name, 0)
        x11.XChangeProperty(dpy, root, atom, 20, 32, 0, ctypes.byref(pmap_val), 1)

    x11.XClearWindow.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
    x11.XClearWindow(dpy, root)
    x11.XSetCloseDownMode.argtypes = [ctypes.c_void_p, ctypes.c_int]
    x11.XSetCloseDownMode(dpy, 1)  # RetainPermanent so pixmap persists after close
    x11.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
    x11.XSync(dpy, 0)


if __name__ == "__main__":
    set_root_pixmap(sys.argv[1], sys.argv[2])
