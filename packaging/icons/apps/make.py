# Each app's own icon at every size, made from its approved master in packaging/icons/masters
# (<app>.png: 1024 px RGBA, the app's object on Skykeep's porcelain tile, transparent outside
# it). Six apps, and a seventh, send.png, Send to iPhone's in the file managers' menus.
# Outputs, all here (overwritten every run, so new artwork is: replace the master, run again):
#   <app>-1024.png  the Store package's tiles (msix/pack.ps1) and Android's launchers
#                   (android/app/icons/make.py)
#   <app>-256.png   the app's window icon (src-tauri/src/apps.rs) and the README; a copy, as
#                   src/assets/apps/<app>.png, is the app's tile in Skykeep's own launcher
#   <app>.ico       Windows shortcuts, 16-256 px, every size PNG-compressed (Vista+)
#   hicolor/<n>x<n>/apps/io.github.yashwanthkamireddi.Skykeep.<App>.png, 16-512 px: the icon
#                   theme's own layout, copied whole into /usr/share/icons by every Linux
#                   package. The theme spec asks each app for at least a 48 px PNG, and
#                   launchers that look only in sized folders showed every app blank (#18).
# Skykeep's own icon, the tray and notifications come from packaging/icons/make.py.
# Run from the repository (needs Pillow): python3 packaging/icons/apps/make.py
import io, os, struct
from PIL import Image, ImageFilter

MASTERS, OUT = "packaging/icons/masters", "packaging/icons/apps"
APPS = ["notes", "reminders", "calendar", "contacts", "drive", "photos", "send"]


def resize(img, size):
    """Lanczos downscale, sharpened a little when small so the object keeps its edges."""
    out = img if size == img.size[0] else img.resize((size, size), Image.LANCZOS, reducing_gap=3.0)
    if size <= 64:
        out = out.filter(ImageFilter.UnsharpMask(radius=0.6, percent=60 if size <= 32 else 40, threshold=0))
    return out


# The masters keep the Mac's icon grid: the tile fills 76% of the canvas. Linux launchers and
# the Windows Start menu and taskbar draw icons that fill nearly the whole square (Spotify's
# circle reaches 94%), so beside them ours looked a size smaller. Every size made here is the
# tile cropped to its own edges and set at 94% of the square, a 3% margin all round.
FILL = 0.94


def fill(img):
    import numpy as _np
    a = _np.asarray(img)[..., 3]
    ys, xs = _np.where(a > 8)
    tile = img.crop((xs.min(), ys.min(), xs.max() + 1, ys.max() + 1))
    n = img.size[0]
    side = round(n * FILL)
    out = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    out.alpha_composite(tile.resize((side, side), Image.LANCZOS), ((n - side) // 2, (n - side) // 2))
    return out


def png(img, size):
    b = io.BytesIO()
    resize(img, size).save(b, "PNG", optimize=True)
    return b.getvalue()


for app in APPS:
    art = fill(Image.open(f"{MASTERS}/{app}.png").convert("RGBA"))
    open(f"{OUT}/{app}-1024.png", "wb").write(png(art, 1024))
    open(f"{OUT}/{app}-256.png", "wb").write(png(art, 256))
    if app != "send":
        open(f"src/assets/apps/{app}.png", "wb").write(png(art, 256))
    images = [(s, png(art, s)) for s in (16, 24, 32, 48, 64, 256)]
    offset, dirs, data = 6 + 16 * len(images), b"", b""
    for s, image in images:
        dirs += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(image), offset + len(data))
        data += image
    open(f"{OUT}/{app}.ico", "wb").write(struct.pack("<HHH", 0, 1, len(images)) + dirs + data)
    for s in (16, 24, 32, 48, 64, 128, 256, 512):
        d = f"{OUT}/hicolor/{s}x{s}/apps"
        os.makedirs(d, exist_ok=True)
        open(f"{d}/io.github.yashwanthkamireddi.Skykeep.{app.capitalize()}.png", "wb").write(png(art, s))
    print(app)
