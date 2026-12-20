"""Capture only this test process's dashboard, then close that same window."""
from pathlib import Path
import ctypes
from ctypes import wintypes
import sys
import time

from PIL import ImageGrab

pid = int(sys.argv[1])
output = Path(sys.argv[2])
output.parent.mkdir(parents=True, exist_ok=True)
user32 = ctypes.windll.user32
user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))

found = []
EnumWindowsProc = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)


@EnumWindowsProc
def enum_window(hwnd, _):
    if not user32.IsWindowVisible(hwnd):
        return True
    length = user32.GetWindowTextLengthW(hwnd)
    title = ctypes.create_unicode_buffer(length + 1)
    user32.GetWindowTextW(hwnd, title, length + 1)
    window_pid = wintypes.DWORD()
    user32.GetWindowThreadProcessId(hwnd, ctypes.byref(window_pid))
    if window_pid.value == pid and title.value == "Nolux · 零光":
        found.append(hwnd)
        return False
    return True


user32.EnumWindows(enum_window, 0)
if not found:
    raise SystemExit(f"No visible dashboard found for test PID {pid}")
hwnd = found[0]
try:
    user32.SetForegroundWindow(hwnd)
    time.sleep(0.4)
    rect = wintypes.RECT()
    if not user32.GetWindowRect(hwnd, ctypes.byref(rect)):
        raise SystemExit("GetWindowRect failed")
    bounds = (rect.left, rect.top, rect.right, rect.bottom)
    image = ImageGrab.grab(bbox=bounds, all_screens=True)
    image.save(output)
    print(f"Captured {image.width}x{image.height} dashboard to {output}")
    SW_MINIMIZE = 6
    user32.ShowWindow(hwnd, SW_MINIMIZE)
    time.sleep(0.8)
    if not user32.IsWindow(hwnd):
        raise SystemExit("Minimize destroyed the dashboard instead of hiding it")
    if user32.IsWindowVisible(hwnd):
        raise SystemExit("Minimized dashboard is still visible instead of being in the tray")
    print("Verified native minimize hides the live dashboard to the tray")
finally:
    WM_CLOSE = 0x0010
    user32.PostMessageW(hwnd, WM_CLOSE, 0, 0)
