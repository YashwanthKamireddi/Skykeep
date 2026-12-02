# Skykeep's own icon at every size every platform asks for, made from the approved masters in
# packaging/icons/masters (1024 px RGBA PNGs, transparent outside the tile):
#   logo.png       the app icon: the porcelain tile with the black slab and its sky-blue window
#   logo-bare.png  the same mark without the tile (notifications, Android's foreground)
#   tray.svg       the mark drawn flat, for the tray's 16-64 px
#   reminders.png, calendar.png  their apps' icons, whose objects their notifications show
# Outputs (overwritten every run, so new artwork is: replace the master, run again):
#   packaging/icons/skykeep-1024.png        the README, the Store's tiles (msix/pack.ps1)
#   src-tauri/icons/{16..64}x*.png, 128x128(@2x).png, icon.png (512), icon.ico (16-256, PNG)
#                                           the window, the bundles and every Linux package
#   src-tauri/icons/tray*.png               the tray (main.rs), from tray.svg (flat, for 16-64 px)
#   src-tauri/icons/notify*.png             notifications (alerts.rs)
#   android/.../mipmap-*/ic_launcher_foreground.png and @color/ic_launcher_background
# Panels crop tray icons to a circle at about 16-22 px, and some notification servers do the
# same, so those marks are scaled until no drawn pixel falls outside the inscribed circle; the
# script measures that on every output and fails if one does. Small sizes get a light sharpen
# after the downscale so the cloud stays readable at 16 px.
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


def disc(tile, size):
    """An app's notification icon: its tile cropped to a disc round the object it shows (the
    object on its own porcelain, its shadow included), so it reads as the app's icon at
    notification sizes and the round crops some servers apply cut nothing. The object is what
    stands well apart from the tile's tone, inside the tile's rounded, shaded rim."""
    a = np.asarray(tile).astype(float)
    dist = np.sqrt(((a[..., :3] - tile_colour(tile)) ** 2).sum(-1))
    mask = (dist > 48) & (a[..., 3] > 250)
    keep = np.zeros_like(mask)
    keep[200:824, 200:824] = True
    ys, xs = np.nonzero(mask & keep)
    cy, cx = (ys.min() + ys.max() + 1) / 2, (xs.min() + xs.max() + 1) / 2
    r = np.sqrt((ys + 0.5 - cy) ** 2 + (xs + 0.5 - cx) ** 2).max() * 1.04
    # The disc stays on the tile (its opaque square is 120-904), moved in rather than cut flat.
    lo, hi = 132, 892
    r = min(r, (hi - lo) / 2)
    cy, cx = min(max(cy, lo + r), hi - r), min(max(cx, lo + r), hi - r)
    crop = tile.crop((round(cx - r), round(cy - r), round(cx + r), round(cy + r)))
    # An antialiased rim, every drawn pixel's far corner inside the circle.
    a = np.asarray(resize(crop, size)).astype(float)
    yy, xx = np.mgrid[0:size, 0:size] + 0.5
    d = np.hypot(yy - size / 2, xx - size / 2) + 0.7072
    a[..., 3] *= np.clip(size / 2 - d, 0, 1)
    return Image.fromarray(a.round().astype(np.uint8), "RGBA")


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

# The tray (main.rs picks the size the panel asks for; tray.png is the fallback): the flat
# vector mark (masters/tray.svg), drawn at each size, not the 3D render scaled down: at 16-22 px
# a render's shadow and tilt left a speck. Its slab fills the icon and stays inside the circle.
import subprocess
TRAY_SVG = open(f"{M}/tray.svg").read()
def flat(size):
    """The mark at this size, as large as it can be with nothing drawn outside the circle: at
    16 px the slab's antialiased corners reach further than at 64, so each size finds its own."""
    head, body = TRAY_SVG.split("</defs>", 1)
    for k in [1 - i / 200 for i in range(40)]:
        svg = f'{head}</defs><g transform="translate(50 50) scale({k:.3f}) translate(-50 -50)">{body.replace("</svg>", "")}</g></svg>'
        png = subprocess.run(["rsvg-convert", "-w", str(size), "-h", str(size)], input=svg.encode(),
                             check=True, capture_output=True).stdout
        img = Image.open(io.BytesIO(png)).convert("RGBA")
        if circle_check(img)[0] == 0:
            return img
    raise SystemExit(f"tray mark does not fit the circle at {size} px")
checks = []
for s in (16, 22, 24, 32, 48, 64):
    save(flat(s), f"{ICONS}/tray-{s}.png")
    checks.append(f"{ICONS}/tray-{s}.png")
save(flat(64), f"{ICONS}/tray.png")
checks.append(f"{ICONS}/tray.png")

# Notifications: Skykeep's mark, and Reminders' bell and Calendar's calendar on their porcelain.
save(circle_fit(bare, 256), f"{ICONS}/notify.png")
save(disc(load("reminders"), 256), f"{ICONS}/notify-reminders.png")
save(disc(load("calendar"), 256), f"{ICONS}/notify-calendar.png")
checks += [f"{ICONS}/notify.png", f"{ICONS}/notify-reminders.png", f"{ICONS}/notify-calendar.png"]

# Android: the adaptive icon is 108 dp square and its mask keeps a 66 dp circle whole, so the
# bare mark is fitted to that circle, on the tile's own tone (the background colour).
for density, scale in {"mdpi": 1, "hdpi": 1.5, "xhdpi": 2, "xxhdpi": 3, "xxxhdpi": 4}.items():
    side, safe = round(108 * scale), round(66 * scale)
    canvas = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    canvas.alpha_composite(circle_fit(bare, safe), ((side - safe) // 2, (side - safe) // 2))
    save(canvas, f"{RES}/mipmap-{density}/ic_launcher_foreground.png")
tone = "#%02X%02X%02X" % tuple(int(round(c)) for c in tile_colour(load("logo")))  # the master: its band coordinates
for path in [f"{RES}/values/{f}" for f in sorted(os.listdir(f"{RES}/values"))]:
    text = open(path).read()
    if 'name="ic_launcher_background"' in text:
        text = re.sub(r'(<color name="ic_launcher_background">)#[0-9A-Fa-f]{6}(</color>)', rf"\g<1>{tone}\2", text)
        open(path, "w").write(text)

bad = False
for path in checks:
    outside, far = circle_check(Image.open(path))
    bad |= outside > 0 or far > 1.0
    print(f"{path}: {outside} px outside the circle, farthest drawn pixel corner at {far:.3f} of the radius")
print("launcher background", tone)
sys.exit(1 if bad else 0)
