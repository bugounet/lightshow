"""Windows end-to-end smoke test, on a disposable Lightshow profile.

Run with: py scripts/test_windows_console.py target/release/lightshow.exe
All mouse messages go directly to our own application's window.
"""
import ctypes as c
from ctypes import wintypes as w
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

user = c.WinDLL("user32", use_last_error=True)
gdi = c.WinDLL("gdi32", use_last_error=True)
user.SetProcessDPIAware()


def api(dll, name, ret, *args):
    method = getattr(dll, name)
    method.argtypes = args
    method.restype = ret
    return method


callback_t = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
enum = api(user, "EnumWindows", w.BOOL, callback_t, w.LPARAM)
pid_of = api(user, "GetWindowThreadProcessId", w.DWORD, w.HWND, c.POINTER(w.DWORD))
classname = api(user, "GetClassNameW", c.c_int, w.HWND, w.LPWSTR, c.c_int)
client = api(user, "GetClientRect", w.BOOL, w.HWND, c.POINTER(w.RECT))
control_by_id = api(user, "GetDlgItem", w.HWND, w.HWND, c.c_int)
dpi_for = api(user, "GetDpiForWindow", w.UINT, w.HWND)
send = api(user, "SendMessageTimeoutW", c.c_ssize_t, w.HWND, w.UINT, w.WPARAM, w.LPARAM, w.UINT, w.UINT, c.c_void_p)
post = api(user, "PostMessageW", w.BOOL, w.HWND, w.UINT, w.WPARAM, w.LPARAM)
get_dc = api(user, "GetDC", w.HDC, w.HWND)
release_dc = api(user, "ReleaseDC", c.c_int, w.HWND, w.HDC)
dc_for = api(gdi, "CreateCompatibleDC", w.HDC, w.HDC)
bitmap_for = api(gdi, "CreateCompatibleBitmap", w.HBITMAP, w.HDC, c.c_int, c.c_int)
select = api(gdi, "SelectObject", w.HANDLE, w.HDC, w.HANDLE)
delete = api(gdi, "DeleteObject", w.BOOL, w.HANDLE)
delete_dc = api(gdi, "DeleteDC", w.BOOL, w.HDC)
pixel = api(gdi, "GetPixel", w.DWORD, w.HDC, c.c_int, c.c_int)
print_window = api(user, "PrintWindow", w.BOOL, w.HWND, w.HDC, w.UINT)
resize = api(user, "SetWindowPos", w.BOOL, w.HWND, w.HWND, c.c_int, c.c_int, c.c_int, c.c_int, w.UINT)


def wait_for(fn, timeout=6):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        try:
            result = fn()
        except (FileNotFoundError, PermissionError):
            # Windows may be replacing the preferences file atomically.
            result = None
        if result:
            return result
        time.sleep(0.05)
    raise RuntimeError(f"Condition not met after {timeout}s: {fn.__name__}")


def window_for(pid, window_class="Lightshow.Regie.Native.1"):
    matches = []

    @callback_t
    def visit(hwnd, _):
        owner = w.DWORD()
        pid_of(hwnd, c.byref(owner))
        if owner.value == pid:
            name = c.create_unicode_buffer(160)
            classname(hwnd, name, len(name))
            if name.value == window_class:
                matches.append(hwnd)
        return True

    enum(visit, 0)
    return matches[0] if matches else None


class Desk:
    def __init__(self, exe, profile):
        self.process = subprocess.Popen([exe], env={**os.environ, "LOCALAPPDATA": str(profile)})
        try:
            self.hwnd = wait_for(lambda: window_for(self.process.pid), 20)
            time.sleep(0.4)
            self.measure()
        except BaseException:
            self.process.terminate()
            self.process.wait()
            raise

    def measure(self):
        rect = w.RECT()
        assert client(self.hwnd, c.byref(rect))
        self.width, self.height = rect.right, rect.bottom
        self.dpi = max(48, min(max(96, dpi_for(self.hwnd)), self.width * 96 // 890, self.height * 96 // 615))
        self.w, self.h = self.width * 96 // self.dpi, self.height * 96 // self.dpi
        self.x = 24
        self.rw = self.w - 48
        self.right_w = max(365, min(640, self.rw * 43 // 100))
        self.left_w = self.rw - self.right_w - 20
        self.right = self.x + self.left_w + 20

    def px(self, v):
        return round(v * self.dpi / 96)

    def mouse(self, msg, x, y):
        point = self.px(x) | (self.px(y) << 16)
        if not send(self.hwnd, msg, int(msg != 0x202), point, 2, 2500, None):
            raise RuntimeError("The window is unresponsive.")

    def click(self, x, y):
        self.mouse(0x201, x, y)
        self.mouse(0x202, x, y)
        time.sleep(0.13)

    def colors(self, points):
        src = get_dc(self.hwnd)
        dc = dc_for(src)
        bitmap = bitmap_for(src, self.width, self.height)
        old = select(dc, bitmap)
        try:
            assert print_window(self.hwnd, dc, 1), "PrintWindow failed"
            return [pixel(dc, self.px(x), self.px(y)) for x, y in points]
        finally:
            select(dc, old)
            delete(bitmap)
            delete_dc(dc)
            release_dc(self.hwnd, src)

    def close(self):
        post(self.hwnd, 0x10, 0, 0)
        self.process.wait(timeout=15)
        assert self.process.returncode == 0


def run(exe, profile):
    cfg = profile / "Lightshow" / "regie-v1.conf"
    desk = Desk(exe, profile)
    try:
        assert desk.colors([(8, 96)]) == [0], "The app background must be pure black"
        label_pixels = desk.colors([(x, y) for x in range(24, 128) for y in range(453, 473)])
        assert len(set(label_pixels)) > 8, "The tempo label should contain antialiased edges"
        desk.click(95, 162)  # Configure two sources, keeping manual tempo.
        desk.click(95, 276)
        desk.click(110, 494)
        post(desk.hwnd, 0x100, 35, 1)  # End, then Enter selects Spotify.
        post(desk.hwnd, 0x100, 13, 1)
        wait_for(lambda: cfg.exists() and "clock 1" in cfg.read_text(encoding="utf-8"))
        desk.click(110, 494)
        desk.click(110, 530)  # First row resets to manual tempo.
        wait_for(lambda: "clock 3" in cfg.read_text(encoding="utf-8"))
        desk.click(desk.w - 100, desk.h - 38)
        desk.click(490, 201)  # Configure Hue zones in the Hue output.
        time.sleep(0.5)
        desk.click(95, 69)  # Back to outputs.
        desk.click(95, 69)  # Previous wizard step.
        desk.click(desk.w - 100, desk.h - 38)
        desk.click(desk.w - 140, desk.h - 92)  # Offline simulation.
        wait_for(lambda: cfg.exists() and "sim true" in cfg.read_text(encoding="utf-8"))
        first_device = "effect_patch " + "simulation/demo-0".encode().hex()
        desk.click(42, 310)  # Uncheck the first simulation light.
        wait_for(lambda: first_device + " false" in cfg.read_text(encoding="utf-8"))
        desk.click(140, 310)  # The device name also toggles its checkbox.
        wait_for(lambda: first_device + " true" in cfg.read_text(encoding="utf-8"))
        desk.click(desk.w - 110, desk.h - 38)
        wait_for(lambda: "done true" in cfg.read_text(encoding="utf-8"))
        def cues():
            return json.loads(next(row[9:] for row in cfg.read_text(encoding="utf-8").splitlines() if row.startswith("tableaux ")))
        desk.click(75, desk.h - 79)  # Duplicate Intro.
        wait_for(lambda: len(cues()[1]) == 2)
        desk.mouse(0x201, 65, 151)
        desk.mouse(0x200, 65, 114)
        desk.mouse(0x202, 65, 114)
        wait_for(lambda: cues()[0] == 0 and cues()[1][1]["name"] == "Intro")
        # Typing updates the cue while the accented name still has focus.
        desk.click(203, 108)
        wait_for(lambda: desk.colors([(228, 92)])[0] == 0xC8DE93)
        edit = control_by_id(desk.hwnd, 150)
        assert edit and send(edit, 0xB1, 0, -1, 2, 2500, None)  # EM_SETSEL
        for ch in "Scène été":
            post(edit, 0x102, ord(ch), 1)
        wait_for(lambda: cues()[1][0]["name"] == "Scène été")
        right = max(216, min(300, desk.w // 4))
        ax, ay, aw, ah = 226, 195, desk.w - right - 284, desk.h - 338
        angle = -math.pi / 4
        lx, ly = ax + aw * (0.5 + 0.34 * math.cos(angle)), ay + ah * (0.5 + 0.33 * math.sin(angle))
        desk.mouse(0x201, lx, ly)
        desk.mouse(0x200, ax + aw * 0.23, ay + ah * 0.45)
        desk.mouse(0x202, ax + aw * 0.23, ay + ah * 0.45)

        def saved_position():
            for row in cfg.read_text(encoding="utf-8").splitlines():
                if row.startswith(f"lamp {'simulation/demo-0'.encode().hex()} "):
                    x, y = map(float, row.split()[2:])
                    if abs(x - 0.23) < 0.012 and abs(y - 0.45) < 0.012:
                        return x, y
            return None

        pos = wait_for(saved_position)
        desk.click(desk.w - 90, desk.h - 96)  # Pad editor.
        pad_marker = (45, 445)  # Test pad button.
        pad_color = desk.colors([pad_marker])
        assert pad_color != [0]
        desk.click(desk.w // 2 - 45, 24)  # Active workspace keeps the editor open.
        assert desk.colors([pad_marker]) == pad_color
        desk.click(desk.w - 45, 24)  # Settings, then Interface.
        tab_width = min(156, (desk.w - 210) // 6)
        interface_x = 186 + 5 * tab_width + tab_width // 2
        desk.click(interface_x, 68)
        desk.click(95, 69)
        assert desk.colors([pad_marker]) == pad_color, "Return should restore the pad editor"
        desk.click(95, 69)  # Back to the cue list.
        desk.click(desk.w // 2 + 45, 24)  # Show.
        desk.click(desk.w - 45, 24)
        desk.click(186 + 3 * tab_width + tab_width // 2, 68)  # Shortcuts.
        desk.click(24 + (desk.rw + 6) * 4 // 6 + 20, 118)  # Spot.
        def saved_shortcuts():
            return json.loads(next(row[10:] for row in cfg.read_text(encoding="utf-8").splitlines() if row.startswith("shortcuts ")))
        desk.click(80, 215)
        post(desk.hwnd, 0x100, ord("K"), 1)
        post(desk.hwnd, 0x101, ord("K"), 0xc0000001)
        wait_for(lambda: ["Spot", {"key": ord("K"), "mods": 0}] in saved_shortcuts())
        desk.click(80, 270)  # A duplicate must leave the spot-color binding intact.
        post(desk.hwnd, 0x100, ord("K"), 1)
        post(desk.hwnd, 0x101, ord("K"), 0xc0000001)
        time.sleep(0.15)
        assert not any(cmd == "SpotColor" for cmd, _ in saved_shortcuts())
        desk.click(80, 270)
        post(desk.hwnd, 0x100, 27, 1)  # Cancel a capture.
        desk.click((desk.w - 16) // 2 - 16, 269)  # Clear the spot-color shortcut.
        wait_for(lambda: ["SpotColor", None] in saved_shortcuts())
        desk.click(interface_x, 68)
        desk.click(95, 69)  # The same settings tabs now return to Show.
        spot_marker = (desk.x + desk.left_w - 181, 130)
        before = desk.colors([spot_marker])
        for expected in (True, False):
            post(desk.hwnd, 0x100, ord("K"), 1)
            post(desk.hwnd, 0x101, ord("K"), 0xc0000001)
            wait_for(lambda: (desk.colors([spot_marker]) != before) == expected)
        # Sound mode exposes Options for every effect. The close control is on the panel.
        sound_y = desk.h - 211
        if desk.colors([(desk.w - 28, sound_y)])[0] == 0:
            sound_y -= 24
        desk.click(desk.w - 52, sound_y)
        panel_marker = (desk.x + desk.left_w - 32, 131)
        for close_with_key in (False, True):
            desk.click(desk.w - 56, 132)
            assert desk.colors([panel_marker])[0] != 0
            if close_with_key:
                post(desk.hwnd, 0x100, 27, 1)
            else:
                desk.click(desk.x + desk.left_w - 52, 132)
            wait_for(lambda: desk.colors([panel_marker])[0] == 0)
        desk.click(desk.w - 126, sound_y)  # Restore fixed brightness.
        post(desk.hwnd, 0x100, 9, 1)
        wait_for(lambda: window_for(desk.process.pid, "#32768"))
        post(desk.hwnd, 0x101, 9, 0xc0000001)
        post(desk.hwnd, 0x100, 27, 1)  # Dismiss the list. The active cue stays put.
        wait_for(lambda: not window_for(desk.process.pid, "#32768"))
        assert cues()[0] == 0
        post(desk.hwnd, 0x100, 9, 1)
        post(desk.hwnd, 0x101, 9, 0xc0000001)
        wait_for(lambda: cues()[0] == 1)
        wait_for(lambda: all(s in cfg.read_text(encoding="utf-8") for s in ["done true", "source 0 true", "source 1 true", "clock 3"]))
        print("Setup, normalized drag and saving two sources: OK", flush=True)
        pad_width = (desk.right_w + 8) // 3 - 8
        palette_width = desk.rw // 4
        assert desk.colors([(desk.right + pad_width + 3, 165),
                            (desk.x + palette_width - 2, desk.h - 128)]) == [0, 0], "Gaps between pads and palettes should stay black"
        desk.click(desk.right + pad_width + 26, 165)  # 8 · Wave on Color
        wait_for(lambda: "scenario lightshow.wave" in cfg.read_text(encoding="utf-8"))
        # An unavailable global shortcut adds a status line below the two sliders.
        intensity_y = desk.h - 240
        if desk.colors([(desk.right + 24, intensity_y)])[0] not in (0xC8DE93, 0x4D3F33):
            intensity_y -= 24
        last_row_y = intensity_y - 72
        desk.click(desk.right + pad_width + 26, last_row_y)  # 2 · Auto Blink
        wait_for(lambda: "scenario lightshow.auto" in cfg.read_text(encoding="utf-8"))
        desk.click(desk.right + 20, last_row_y)  # 1 · Color Palette
        desk.click(desk.x + palette_width + 25, desk.h - 128)
        desk.click(desk.right + desk.right_w // 2, intensity_y)
        def palette_and_intensity():
            rows = dict(row.split(" ", 1) for row in cfg.read_text(encoding="utf-8").splitlines())
            return rows["palette"] == "1" and abs(float(rows["intensity"]) - 0.5) < 0.02

        wait_for(palette_and_intensity)
        print("Wave, auto, rotation, palette change and intensity: OK", flush=True)
        dx = desk.x
        dy = desk.h - 63
        dw = (desk.rw - 24) // 4
        lamp = (desk.x + 26 + (desk.left_w - 52) * pos[0], 176 + (desk.h - 391) * pos[1])
        pointer = (dx + 5, dy + 12)
        for i in range(4):
            bx = dx + (desk.rw + 8) * i // 4
            desk.mouse(0x201, bx + dw // 2, dy + 24)
            wait_for(lambda: desk.colors([(bx + 5, pointer[1])])[0] == 0x47552E)
            if i == 0:
                wait_for(lambda: desk.colors([lamp])[0] == 0xFFFFFF)
            desk.mouse(0x202, bx + dw // 2, dy + 24)
            wait_for(lambda: desk.colors([(bx + 5, pointer[1])])[0] == 0x4D3F33)
        first = desk.colors([lamp])[0]
        wait_for(lambda: desk.colors([lamp])[0] != first)
        print("Four mouse drops, white preview and rotation restored: OK", flush=True)
    finally:
        desk.close()

    reopened = Desk(exe, profile)
    try:
        saved = saved_position()
        assert resize(reopened.hwnd, None, 0, 0, 921, 681, 2 | 4 | 0x10)
        time.sleep(0.2)
        reopened.measure()
        lamp = (reopened.x + 26 + (reopened.left_w - 52) * saved[0], 176 + (reopened.h - 391) * saved[1])
        reopened.click(reopened.w // 2 + 45, 24)
        first = reopened.colors([lamp])[0]
        wait_for(lambda: reopened.colors([lamp])[0] != first)
        print("Restart, resize and rotation at the restored position: OK", flush=True)
    finally:
        reopened.close()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="lightshow-gui-") as folder:
        run(str(Path(sys.argv[1]).resolve()), Path(folder))
