"""Does a Steam overlay open over the game, in both views? (Windows CI)

smoke.py <package> <out>: <package> is the Steam player with the GSE emulator's experimental
steam_api64.dll, whose overlay hooks the swap chains of the player's process, as Steam's does.
The fixture page is plain green, so any other colour after Shift+Tab is the overlay.
"""
import ctypes
import os
import subprocess
import sys
import time
from ctypes import wintypes
from pathlib import Path

from PIL import ImageGrab

VIEWS = {
    "offscreen": ["--roves-view=offscreen"],
    # The runner has no GPU: a Direct3D 11 swap chain on WARP instead of software compositing.
    "window": ["--roves-view=window", "--ignore-gpu-blocklist", "--use-angle=d3d11-warp"],
}
SHIFT, TAB, KEY_UP = 0x10, 0x09, 2
user32 = ctypes.WinDLL("user32")


def window_area(pid):
    """The visible part of the process' window, without its frame."""
    areas = []

    def each(window, _):
        owner, rect = wintypes.DWORD(), wintypes.RECT()
        user32.GetWindowThreadProcessId(window, ctypes.byref(owner))
        user32.GetWindowRect(window, ctypes.byref(rect))
        if owner.value == pid and user32.IsWindowVisible(window) and rect.right - rect.left > 300:
            areas.append((max(rect.left, 0) + 20, max(rect.top, 0) + 60, rect.right - 20, rect.bottom - 60))
        return True

    user32.EnumWindows(ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)(each), 0)
    return areas[0]


def message_box(pid):
    """Title of a standard message box that the process shows, or None."""
    titles = []

    def each(window, _):
        owner, name, title = wintypes.DWORD(), ctypes.create_unicode_buffer(64), ctypes.create_unicode_buffer(256)
        user32.GetWindowThreadProcessId(window, ctypes.byref(owner))
        user32.GetClassNameW(window, name, 64)
        user32.GetWindowTextW(window, title, 256)
        if owner.value == pid and name.value == "#32770" and user32.IsWindowVisible(window):
            titles.append(title.value)
        return True

    user32.EnumWindows(ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)(each), 0)
    return titles[0] if titles else None


def page_green(area, path):
    """Share of the page's own green in the left half of the window."""
    screen = ImageGrab.grab().convert("RGB")
    screen.save(path)
    left, top, right, bottom = area
    part = screen.crop((left, top, (left + min(right, screen.width)) // 2, min(bottom, screen.height - 60)))
    green = sum(n for n, (r, g, b) in part.getcolors(1 << 24) if r < 12 and b < 12 and 90 < g < 120)
    return green / (part.width * part.height)


def key(code, flags=0):
    user32.keybd_event(code, user32.MapVirtualKeyW(code, 0), flags, 0)
    time.sleep(0.7)


def check(package, out, view, arguments):
    log = out / f"{view}.log"
    process = subprocess.Popen(
        [package / "play.exe", "--roves-isolated-profile", "--roves-no-error-dialog", "--roves-timeout-ms=60000",
         "--roves-auto-close-ms=45000", f"--roves-log={log}", *arguments], cwd=out)
    try:
        deadline = time.time() + 60
        while not (log.exists() and "startup released" in log.read_text("utf8", "replace")):
            assert process.poll() is None and time.time() < deadline, f"{view}: the game did not start"
            time.sleep(0.2)
        time.sleep(20)  # hook_delay_sec=10: only what still presents is found, not the startup screen
        area = window_area(process.pid)
        user32.SetCursorPos((area[0] + area[2]) // 2, (area[1] + area[3]) // 2)
        user32.mouse_event(2, 0, 0, 0, 0)
        user32.mouse_event(4, 0, 0, 0, 0)
        time.sleep(1)
        before = page_green(area, out / f"{view}-before.png")
        # The overlay reads the keys once per frame, and off-screen this runner shows few of them.
        for _ in range(3):
            for code, flags in ((SHIFT, 0), (TAB, 0), (TAB, KEY_UP), (SHIFT, KEY_UP)):
                key(code, flags)
            time.sleep(2)
            after = page_green(area, out / f"{view}-after.png")
            if after < 0.05:
                break
        box = None
        try:
            exit_code = process.wait(60)
        except subprocess.TimeoutExpired:
            # In about 1 exit of 13 the emulator's overlay stops on an assertion of its own, in a
            # message box nobody can close here (README "Windowed view"). The player shows none
            # with --roves-no-error-dialog, and never hung in 80 exits without the overlay.
            box = message_box(process.pid)
            if box is None or "closing imported" not in log.read_text("utf8", "replace"):
                raise
            exit_code = 0
    finally:
        if process.poll() is None:
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(process.pid)], capture_output=True)
    # The emulator's overlay, once opened, often crashes the process while it is torn down: with
    # Steam shut down before the player's device, after it or never (README "Windowed view"). Only
    # that is accepted: an access violation after the player shut Steam down.
    emulator_crash = exit_code == 0xC0000005 and "steam shutdown complete" in log.read_text("utf8", "replace")
    # Chromium's GPU code runs in the player only in the windowed view (README "Windowed view").
    raised = "priority-raised=true" in log.read_text("utf8", "replace")
    if raised != (view == "window"):
        report(False, f"{view}: priority-raised={raised}")
        return False
    ok = before > 0.95 and after < 0.05 and (exit_code == 0 or emulator_crash)
    report(ok, f"{view}: page green {before:.0%} before and {after:.0%} after Shift+Tab, exit={exit_code}"
           + ("" if exit_code == 0 else crash(log)) + ("" if box is None else f" emulator message box: {box!r}"))
    return ok


def crash(log):
    """Where a crashed player stopped: Windows' own report, then the end of the player's log."""
    time.sleep(5)  # Windows writes its report after the process ended
    query = ("(Get-WinEvent -FilterHashtable @{LogName='Application';ProviderName='Application Error'} "
             "-MaxEvents 1).Properties[0,3,6,7].Value -join ' '")
    event = subprocess.run(["powershell", "-NoProfile", "-Command", query], capture_output=True, text=True)
    last = log.read_text("utf8", "replace").splitlines()[-4:]
    return f" crash: {event.stdout.strip()} log: {' / '.join(last)}"


def report(ok, text):
    print(f"::{'notice' if ok else 'error'}::overlay (GSE) {text}", flush=True)
    # The job is past the annotations GitHub shows: the next job repeats this (step output).
    if "GITHUB_OUTPUT" in os.environ:
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf8") as output:
            output.write(f"{text.split(':')[0]}={text}\n")


def run(package, out, view, arguments):
    try:
        return check(package, out, view, arguments)
    except Exception as error:
        report(False, f"{view}: {type(error).__name__} {error}".replace("\n", " "))
        return False


if __name__ == "__main__":
    package, out = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    out.mkdir(parents=True)
    sys.exit(0 if all([run(package, out, *view) for view in VIEWS.items()]) else 1)
