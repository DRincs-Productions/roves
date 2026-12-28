"""The overlay of the real, signed-in Steam client over the fixture (by hand, not in CI).

real_client.py <package> <out> <offscreen|window>: how to prepare the PC and the package is in
the player's README, "Steam overlay with the real client". It drives mouse and keyboard for about
half a minute. It never sends input to, nor captures, a window that is not the game's.
Needs Pillow and psutil.
"""
import ctypes
import subprocess
import sys
import time
from ctypes import wintypes
from pathlib import Path

import psutil
from PIL import ImageGrab

from smoke import KEY_UP, SHIFT, TAB, key, user32, window_area

HWND_TOPMOST, NOSIZE_NOMOVE_NOACTIVATE = -1, 0x13
SHIFT_TAB = ((SHIFT, 0), (TAB, 0), (TAB, KEY_UP), (SHIFT, KEY_UP))
KEY_A = ((0x41, 0), (0x41, KEY_UP))
ctypes.windll.shcore.SetProcessDpiAwareness(2)
user32.WindowFromPoint.argtypes, user32.WindowFromPoint.restype = [wintypes.POINT], wintypes.HWND
user32.SetWindowPos.argtypes = [wintypes.HWND, wintypes.HWND] + [ctypes.c_int] * 4 + [ctypes.c_uint]


class Game:
    def __init__(self, package, out, view):
        self.log, self.out, self.view = out / f"{view}.log", out, view
        self.process = subprocess.Popen(
            [package / "play.exe", "--roves-isolated-profile", "--roves-no-error-dialog",
             "--roves-auto-close-ms=35000", f"--roves-log={self.log}", f"--roves-view={view}"], cwd=out)

    def text(self):
        return self.log.read_text("utf8", "replace") if self.log.exists() else ""

    def owns(self, window):
        owner = wintypes.DWORD()
        user32.GetWindowThreadProcessId(window, ctypes.byref(owner))
        game = psutil.Process(self.process.pid)
        return owner.value in {game.pid, *(child.pid for child in game.children(recursive=True))}

    def raise_window(self):
        def each(window, _):
            if user32.IsWindowVisible(window) and self.owns(window):
                user32.SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, NOSIZE_NOMOVE_NOACTIVATE)
            return True

        user32.EnumWindows(ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)(each), 0)
        time.sleep(1)

    def area(self):
        """The window's area, only while nothing else covers it."""
        left, top, right, bottom = area = window_area(self.process.pid)
        points = [(left + (right - left - 1) * i // 8, top + (bottom - top - 1) * j // 8)
                  for i in range(9) for j in range(9)]
        assert all(self.owns(user32.WindowFromPoint(wintypes.POINT(*point))) for point in points), \
            "another window covers the game"
        return area

    def green(self, name):
        image = ImageGrab.grab(self.area()).convert("RGB")
        image.save(self.out / f"{self.view}-{name}.png")
        green = sum(n for n, (r, g, b) in image.getcolors(1 << 24) if r < 12 and b < 12 and 90 < g < 120)
        return green / (image.width * image.height)

    def click(self):
        left, top, right, bottom = self.area()
        user32.SetCursorPos((left + right) // 2, (top + bottom) // 2)
        user32.mouse_event(2, 0, 0, 0, 0)
        user32.mouse_event(4, 0, 0, 0, 0)
        time.sleep(1)

    def keys(self, strokes):
        assert self.owns(user32.GetForegroundWindow()), "the game is not in the foreground"
        for code, flags in strokes:
            key(code, flags)
        time.sleep(2)


def main():
    package, out, view = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), sys.argv[3]
    out.mkdir(parents=True, exist_ok=True)
    (out / f"{view}.log").unlink(missing_ok=True)
    game = Game(package, out, view)
    try:
        deadline = time.time() + 60
        while "startup released" not in game.text():
            assert game.process.poll() is None and time.time() < deadline, "the game did not start"
            time.sleep(0.2)
        assert "steam initialized" in game.text(), \
            next((line for line in game.text().splitlines() if "steam unavailable" in line), "no Steam in this package")
        time.sleep(5)
        game.raise_window()
        game.click()
        before = game.green("before")
        game.keys(SHIFT_TAB)
        opened = game.green("open")
        game.keys(SHIFT_TAB)
        closed = game.green("closed")
        game.keys(KEY_A)
        exit_code = game.process.wait(60)
    finally:
        if game.process.poll() is None:
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(game.process.pid)], capture_output=True)
    ok = before > 0.95 and opened < 0.05 and closed > 0.95 and exit_code == 0
    print(f"{'ok' if ok else 'FAILED'} {view}: page green {before:.0%} before, {opened:.0%} with the overlay, "
          f"{closed:.0%} after closing it, exit={exit_code}")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
