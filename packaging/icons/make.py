# Skykeep's own icon at every size every platform asks for, made from the approved masters in
# packaging/icons/masters (1024 px RGBA PNGs, transparent outside the tile):
#   logo.png       the app icon: the porcelain tile with the black slab and its sky-blue window
#   logo-bare.png  the same mark without the tile (notifications, Android's foreground)
#   notes.png, reminders.png, calendar.png, contacts.png, drive.png, photos.png, send.png
#                  each app's icon, whose object that app's notifications show
# Outputs (overwritten every run, so new artwork is: replace the master, run again):
#   packaging/icons/skykeep-1024.png        the README, the Store's tiles (msix/pack.ps1)
#   src-tauri/icons/{16..64}x*.png, 128x128(@2x).png, icon.png (512), icon.ico (16-256, PNG)
#                                           the window, the bundles and every Linux package
#   src-tauri/icons/tray*.png               the tray (lib.rs): the logo's tile, filling the square
#   src-tauri/icons/notify*.png             notifications (alerts.rs)
#   android/.../mipmap-*/ic_launcher_foreground.png and @color/ic_launcher_background
#   android/.../mipmap-*/ic_launcher_monochrome.png  the themed icon (Android 13+)
# The tray and notifications show the tile itself, filling the square (bars and notification
# servers draw icons square). Android's adaptive mask keeps only a circle whole, so its foreground
# alone is fitted inside the inscribed circle. Small sizes get a light sharpen after the
# downscale so the cloud stays readable at 16 px.
# Each app's icon (packaging/icons/apps) comes from packaging/icons/apps/make.py.
# Run from the repository (needs Pillow and NumPy): python3 packaging/icons/make.py
import io, os, re, struct, sys
import numpy as np
from PIL import Image, ImageFilter

M = "packaging/icons/masters"
ICONS = "src-tauri/icons"
RES = "android/app/src/main/res"


def load(name):
    return Image.open(f"{M}/{name}.png").convert("RGBA")


def resize(img, size):
    """Downscale with Lanczos in premultiplied alpha (no dark fringes), sharpened when small."""
    out = img.resize((size, size), Image.LANCZOS, reducing_gap=3.0)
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


def save(img, path):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    img.save(path, optimize=True)


def ico(img, path, sizes=(16, 24, 32, 48, 64, 128, 256)):
    """A Windows .ico with every size PNG-compressed (Vista+)."""
    images = []
    for s in sizes:
        b = io.BytesIO()
        resize(img, s).save(b, "PNG", optimize=True)
        images.append((s, b.getvalue()))
    offset, dirs, data = 6 + 16 * len(images), b"", b""
    for s, image in images:
        dirs += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(image), offset + len(data))
        data += image
    with open(path, "wb") as f:
        f.write(struct.pack("<HHH", 0, 1, len(images)) + dirs + data)


def tile_colour(tile):
    """The tile's own tone: the median of a band just inside its edge, clear of the object."""
    a = np.asarray(tile).astype(float)
    band = np.concatenate([a[160:864, 140:170].reshape(-1, 4), a[160:864, 854:884].reshape(-1, 4)])
    band = band[band[:, 3] > 250]
    return np.median(band[:, :3], axis=0)


def circle_fit(mark, size):
    """The mark centred and scaled so all it draws sits inside the circle inscribed in a size px
    square, even each drawn pixel's far corner: shrunk a step at a time until the resampled (and
    sharpened) result passes circle_check, anything outside the circle cleared to transparent."""
    margin = 0.98
    while True:
        out = place(mark, size, margin)
        if reach(out) <= 1.0:
            return out
        margin -= 0.01


def place(mark, size, margin):
    a = np.asarray(mark)[..., 3]
    ys, xs = np.nonzero(a > 0)
    h, w = a.shape
    cy, cx = (ys.min() + ys.max() + 1) / 2, (xs.min() + xs.max() + 1) / 2
    r = np.sqrt((ys + 0.5 - cy) ** 2 + (xs + 0.5 - cx) ** 2).max()
    big = 1024
    scale = (big / 2 * margin) / r
    m = mark.resize((max(1, round(w * scale)), max(1, round(h * scale))), Image.LANCZOS)
    canvas = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    canvas.alpha_composite(m, (round(big / 2 - cx * scale), round(big / 2 - cy * scale)))
    return clear_outside(resize(canvas, size))


def clear_outside(img):
    n = img.size[0]
    a = np.asarray(img).copy()
    yy, xx = np.mgrid[0:n, 0:n] + 0.5
    a[np.hypot(yy - n / 2, xx - n / 2) > n / 2, 3] = 0
    return Image.fromarray(a, "RGBA")


def reach(img):
    return circle_check(img)[1]


def circle_check(img):
    """(pixels drawn outside the inscribed circle, the farthest drawn pixel's corner / radius)."""
    a = np.asarray(img.convert("RGBA"))[..., 3]
    n = a.shape[0]
    yy, xx = np.mgrid[0:n, 0:n] + 0.5
    d = np.hypot(yy - n / 2, xx - n / 2)
    outside = int(((d > n / 2) & (a > 0)).sum())
    # The pixel's far corner, not its centre: the strictest reading of "inside the circle".
    reach = (d[a > 0] + 0.7071).max() / (n / 2)
    return outside, reach


logo, bare = fill(load("logo")), load("logo-bare")

# The app icon.
save(logo, "packaging/icons/skykeep-1024.png")
for name, s in [("16x16", 16), ("24x24", 24), ("32x32", 32), ("48x48", 48), ("64x64", 64),
                ("128x128", 128), ("128x128@2x", 256), ("icon", 512)]:
    save(resize(logo, s), f"{ICONS}/{name}.png")
ico(logo, f"{ICONS}/icon.ico")

# The tray (lib.rs picks the size the panel asks for; tray.png is the fallback): Skykeep's own
# logo, the app icon's tile cropped to its own edges so it fills the whole square, sharpened at
# each small size. Bars draw tray icons square at about 16-22 px (kestrel, waybar, KDE, GNOME's
# AppIndicator): a mark squeezed into a circle, or a black tile on a black bar, read as a speck.
def tray_mark(size):
    a = np.asarray(logo)[..., 3]
    ys, xs = np.where(a > 8)
    tile = logo.crop((xs.min(), ys.min(), xs.max() + 1, ys.max() + 1))
    return resize(tile, size)
for s in (16, 22, 24, 32, 48, 64):
    save(tray_mark(s), f"{ICONS}/tray-{s}.png")
save(tray_mark(64), f"{ICONS}/tray.png")

# Notifications: each app's own icon, its tile cropped to its edges so it fills the square
# notification servers draw (kestrel, GNOME, KDE, mako, swaync draw the icon square): a reminder
# shows Reminders', an event Calendar's, a finished send Send's, the account's own Skykeep's.
def tile_of(img, size):
    a = np.asarray(img)[..., 3]
    ys, xs = np.where(a > 8)
    return resize(img.crop((xs.min(), ys.min(), xs.max() + 1, ys.max() + 1)), size)
save(tile_of(logo, 256), f"{ICONS}/notify.png")
for name in ("notes", "reminders", "calendar", "contacts", "drive", "photos", "send"):
    save(tile_of(load(name), 256), f"{ICONS}/notify-{name}.png")

# Android: the adaptive icon is 108 dp square and its mask keeps a 66 dp circle whole, so the
# bare mark is fitted to that circle, on the tile's own tone (the background colour).
for density, scale in {"mdpi": 1, "hdpi": 1.5, "xhdpi": 2, "xxhdpi": 3, "xxxhdpi": 4}.items():
    side, safe = round(108 * scale), round(66 * scale)
    canvas = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    canvas.alpha_composite(circle_fit(bare, safe), ((side - safe) // 2, (side - safe) // 2))
    save(canvas, f"{RES}/mipmap-{density}/ic_launcher_foreground.png")

# Android 13+ themed icons: the launcher tints this layer's alpha in the wallpaper's colours. It is
# the mark's own shape, the slab solid with its cloud window cut out, fitted to the foreground's
# circle at THEMED of its size, as the launcher's own themed glyphs sit smaller than colour marks.
THEMED = 0.8


def monochrome(mark):
    a = np.asarray(mark)
    rgb = a[..., :3].astype(int)
    # The window: every coloured pixel (the slab is grey), closed over the dark inner wall
    # between the sky and the rim, widened onto the rim, its edge softened.
    sky = Image.fromarray(((rgb.max(-1) - rgb.min(-1) > 30) * 255).astype(np.uint8), "L")
    sky = sky.filter(ImageFilter.MaxFilter(41)).filter(ImageFilter.MinFilter(41))
    sky = sky.filter(ImageFilter.MaxFilter(7)).filter(ImageFilter.GaussianBlur(1.5))
    out = np.zeros(a.shape, np.uint8)
    out[..., :3] = 255
    out[..., 3] = np.round(a[..., 3] * (1 - np.asarray(sky) / 255)).astype(np.uint8)
    return Image.fromarray(out, "RGBA")


mono = monochrome(bare)
for density, scale in {"mdpi": 1, "hdpi": 1.5, "xhdpi": 2, "xxhdpi": 3, "xxxhdpi": 4}.items():
    side, safe = round(108 * scale), round(66 * scale * THEMED)
    canvas = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    canvas.alpha_composite(circle_fit(mono, safe), ((side - safe) // 2, (side - safe) // 2))
    save(canvas, f"{RES}/mipmap-{density}/ic_launcher_monochrome.png")
tone = "#%02X%02X%02X" % tuple(int(round(c)) for c in tile_colour(load("logo")))  # the master: its band coordinates
for path in [f"{RES}/values/{f}" for f in sorted(os.listdir(f"{RES}/values"))]:
    text = open(path).read()
    if 'name="ic_launcher_background"' in text:
        text = re.sub(r'(<color name="ic_launcher_background">)#[0-9A-Fa-f]{6}(</color>)', rf"\g<1>{tone}\2", text)
        open(path, "w").write(text)

print("launcher background", tone)
