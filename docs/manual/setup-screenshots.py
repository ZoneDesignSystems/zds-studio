"""Takes pictures of the setup wizard, and leaves it before anything is installed.
Usage: python setup-screenshots.py <setup.exe> <images folder>. Needs Windows, pywin32 and Pillow."""
import subprocess, sys, time
import win32con, win32gui, win32ui
from ctypes import windll
from PIL import Image

windll.user32.SetProcessDPIAware()
setup, out = sys.argv[1:3]
process = subprocess.Popen([setup])

def windows(title):
    found = []
    win32gui.EnumWindows(lambda h, _: found.append(h) if win32gui.IsWindowVisible(h) and title in win32gui.GetWindowText(h) else None, None)
    return found

def children(window):
    found = []
    win32gui.EnumChildWindows(window, lambda h, _: found.append(h), None)
    return [(h, win32gui.GetWindowText(h)) for h in found if win32gui.IsWindowVisible(h)]

def picture(window, name):
    left, top, right, bottom = win32gui.GetWindowRect(window)
    size = right - left, bottom - top
    screen = win32gui.GetWindowDC(window)
    dc = win32ui.CreateDCFromHandle(screen); memory = dc.CreateCompatibleDC(); bitmap = win32ui.CreateBitmap()
    bitmap.CreateCompatibleBitmap(dc, *size); memory.SelectObject(bitmap)
    windll.user32.PrintWindow(window, memory.GetSafeHdc(), 2)
    image = Image.frombuffer("RGB", size, bitmap.GetBitmapBits(True), "raw", "BGRX", 0, 1)
    image.crop(image.point(lambda v: 255 if v else 0).getbbox()).save(f"{out}/{name}.png")

for _ in range(60):
    time.sleep(0.5)
    if windows("ZDS Studio Setup"): break
window = windows("ZDS Studio Setup")[0]
time.sleep(1)
picture(window, "setup-1")
onward = [h for h, t in children(window) if t.replace("&", "").startswith("Next")]
win32gui.PostMessage(onward[0], win32con.BM_CLICK, 0, 0)
time.sleep(1.5)
parts = children(window)
# "Next" on this page installs at once, so it is never pressed.
assert any(t == "Choose Install Location" for _, t in parts), "this copy is already installed, or the wizard has changed"
folder = [h for h, _ in parts if win32gui.GetClassName(h) == "Edit"][0]
win32gui.SendMessage(folder, win32con.WM_SETTEXT, 0, r"C:\Users\you\AppData\Local\ZDS Studio")
win32gui.InvalidateRect(window, None, True)
time.sleep(2)
picture(window, "setup-2")  # The first one after a change can lack parts.
time.sleep(0.5)
picture(window, "setup-2")
time.sleep(0.5)
win32gui.PostMessage(window, win32con.WM_CLOSE, 0, 0)
time.sleep(1)
for box in windows("ZDS Studio Setup"):
    for h, t in children(box):
        if t.replace("&", "") == "Yes": win32gui.PostMessage(h, win32con.BM_CLICK, 0, 0)
print("closed with", process.wait(20))
