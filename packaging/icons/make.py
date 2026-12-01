"""Every Skykeep icon, made from this one file so none can drift from another.

The logo is the keep: a tower with three merlons and an arched door, white on a blue plate,
the name drawn without letters (approved 1 Dec 2026, replacing the "sk" lettermark). Each
app's icon shares the plate and its drawing style, with one solid symbol of its own outline,
so at 16 px each is still told apart by its shape, not its colour alone:

    Notes      a page with its corner folded          amber, its symbol a deep brown
    Reminders  a ring with a tick                     blue
    Calendar   a date card with binder tabs           red
    Contacts   a head and shoulders                   green
    Drive      a folder                               sky blue
    Photos     a sun over two hills                   violet
    Send       an arrow leaving along an arc          orange

White reads on every plate at 3.35:1 or better through its middle (Microsoft asks 3:1 of an
app icon's symbol); on Notes' amber no white could, so its symbol is a brown at 6.5:1. Nothing
here copies Apple's icons: no white cloud on blue, no lined yellow pad, no phone.

The plate is a superellipse, the shape every platform cuts or expects; a gentle top-to-bottom
gradient, a darker band at the foot and a faint sheen at the top give it depth without a drawn
shadow. Symbols are solid shapes, not stroked interface glyphs scaled up.

Run from the repository, with rsvg-convert installed:

    python3 packaging/icons/make.py

It writes:
    packaging/icons/skykeep.svg, -1024.png, -tray.svg, -tray-1024.png, -notify.svg
    packaging/icons/apps/<app>.svg, -256.png, -1024.png, .ico, hicolor/<n>x<n>/apps/*.png
    src-tauri/icons/ (the bundles', the tray's and the notification's)
    src/assets/apps/<app>.svg, src/assets/skykeep-mark.png (the in-app launcher and Settings)
    android/app/src/main/res/drawable/ic_launcher_{foreground,background,monochrome}.xml, skykeep_logo.xml
"""

import math
import os
import struct
import subprocess

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
ICONS = os.path.join(ROOT, "packaging", "icons")
APPS_OUT = os.path.join(ICONS, "apps")
TAURI = os.path.join(ROOT, "src-tauri", "icons")
ASSETS = os.path.join(ROOT, "src", "assets")
ANDROID = os.path.join(ROOT, "android", "app", "src", "main", "res", "drawable")
APP_ID = "io.github.yashwanthkamireddi.Skykeep"


def squircle(size=1024, inset=64, n=5.0, steps=256):
    """The plate: a superellipse, softer than a rounded rectangle."""
    c = size / 2
    r = c - inset
    pts = []
    for i in range(steps):
        t = 2 * math.pi * i / steps
        ct, st = math.cos(t), math.sin(t)
        x = c + r * math.copysign(abs(ct) ** (2 / n), ct)
        y = c + r * math.copysign(abs(st) ** (2 / n), st)
        pts.append(f"{x:.1f},{y:.1f}")
    return "M" + " L".join(pts) + " Z"


PLATE = squircle()


def rrect(x, y, w, h, r):
    return (
        f"M{x + r},{y} H{x + w - r} A{r},{r} 0 0 1 {x + w},{y + r} V{y + h - r} "
        f"A{r},{r} 0 0 1 {x + w - r},{y + h} H{x + r} A{r},{r} 0 0 1 {x},{y + h - r} "
        f"V{y + r} A{r},{r} 0 0 1 {x + r},{y} Z"
    )


def circle(cx, cy, r):
    return f"M{cx - r},{cy} A{r},{r} 0 1 0 {cx + r},{cy} A{r},{r} 0 1 0 {cx - r},{cy} Z"


# The keep, in the 1024 canvas: 320 wide, 480 tall, its door an arch.
KEEP = (
    "M352,300 H412 V360 H482 V300 H542 V360 H612 V300 H672 V780 H352 Z "
    "M462,780 V644 A50,50 0 0 1 562,644 V780 Z"
)

# Each symbol: its solid shape (holes by even-odd), and any shading drawn over it.
SYMBOLS = {
    "skykeep": (KEEP, ""),
    "notes": (
        "M330,250 H600 L726,376 V722 A52,52 0 0 1 674,774 H330 A52,52 0 0 1 278,722 V302 A52,52 0 0 1 330,250 Z "
        f"{rrect(350, 470, 250, 44, 22)} {rrect(350, 570, 300, 44, 22)} {rrect(350, 670, 190, 44, 22)}",
        '<path d="M600,250 V340 A36,36 0 0 0 636,376 H726 Z" fill="#000" fill-opacity="0.2"/>',
    ),
    "reminders": (f"{circle(512, 512, 262)} M396,520 L470,594 L636,428 L680,472 L470,682 L352,564 Z", ""),
    "calendar": (
        f"{rrect(262, 300, 500, 462, 70)} {rrect(262, 404, 500, 30, 0)} {rrect(556, 560, 128, 128, 26)} "
        f"{rrect(362, 236, 52, 128, 26)} {rrect(610, 236, 52, 128, 26)}",
        "",
    ),
    "contacts": (f"{circle(512, 404, 132)} M268,780 C268,640 380,566 512,566 C644,566 756,640 756,780 Z", ""),
    "drive": (
        "M250,342 A56,56 0 0 1 306,286 H448 A40,40 0 0 1 478,300 L522,352 H718 A56,56 0 0 1 774,408 V706 "
        "A56,56 0 0 1 718,762 H306 A56,56 0 0 1 250,706 Z",
        '<path d="M250,430 H774 V452 H250 Z" fill="#000" fill-opacity="0.14"/>',
    ),
    "photos": (
        f"{circle(620, 372, 86)} M236,760 L428,474 Q452,440 476,474 L566,604 L628,522 Q652,490 676,522 L788,760 Z",
        "",
    ),
    "send": (
        "M300,700 C300,520 420,402 600,392 L600,300 L780,456 L600,612 L600,516 C490,522 404,590 380,700 Z",
        "",
    ),
}

# Each plate's gradient, top to foot, and its symbol's colour.
PLATES = {
    "skykeep": ("#3a7bff", "#1a3fae", "#ffffff"),
    "notes": ("#ffcf5c", "#f2a516", "#3d2c00"),
    "reminders": ("#5c86f5", "#3459dc", "#ffffff"),
    "calendar": ("#f2625a", "#d42a36", "#ffffff"),
    "contacts": ("#1fae92", "#0a8069", "#ffffff"),
    "drive": ("#3a9ff0", "#156bd0", "#ffffff"),
    "photos": ("#a576f7", "#6a3fdc", "#ffffff"),
    "send": ("#f47d33", "#d4500c", "#ffffff"),
}
APPS = ["notes", "reminders", "calendar", "contacts", "drive", "photos", "send"]


def icon_svg(name):
    top, foot, ink = PLATES[name]
    shape, shading = SYMBOLS[name]
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">
<defs>
<linearGradient id="plate" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{top}"/><stop offset="1" stop-color="{foot}"/></linearGradient>
<linearGradient id="foot" x1="0" y1="0" x2="0" y2="1"><stop offset="0.82" stop-color="#000" stop-opacity="0"/><stop offset="1" stop-color="#000" stop-opacity="0.16"/></linearGradient>
<linearGradient id="sheen" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity="0.22"/><stop offset="0.5" stop-color="#fff" stop-opacity="0"/></linearGradient>
</defs>
<path d="{PLATE}" fill="url(#plate)"/>
<path d="{PLATE}" fill="url(#foot)"/>
<path d="{PLATE}" fill="url(#sheen)"/>
<path d="{shape}" fill="{ink}" fill-rule="evenodd"/>
{shading}
</svg>
"""


def png(svg_path, size):
    return subprocess.run(
        ["rsvg-convert", "-w", str(size), "-h", str(size), svg_path], check=True, capture_output=True
    ).stdout


def write(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb" if isinstance(data, bytes) else "w") as f:
        f.write(data)


def ico(svg_path, out, sizes=(16, 20, 24, 32, 40, 48, 64, 256)):
    """A Windows .ico of every size Explorer, the taskbar and the Start menu draw, PNG-compressed."""
    images = [(s, png(svg_path, s)) for s in sizes]
    offset, dirs, data = 6 + 16 * len(images), b"", b""
    for s, image in images:
        dirs += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(image), offset + len(data))
        data += image
    write(out, struct.pack("<HHH", 0, 1, len(images)) + dirs + data)


# ---- Skykeep's own icon: everywhere the app itself is shown.
logo = os.path.join(ICONS, "skykeep.svg")
write(logo, icon_svg("skykeep"))
write(os.path.join(ICONS, "skykeep-1024.png"), png(logo, 1024))
# The tray and the notifications show the same mark: the plate keeps it legible on any panel.
for name in ("skykeep-tray.svg", "skykeep-notify.svg"):
    write(os.path.join(ICONS, name), icon_svg("skykeep"))
write(os.path.join(ICONS, "skykeep-tray-1024.png"), png(logo, 1024))

for size in (16, 24, 32, 48, 64, 128):
    write(os.path.join(TAURI, f"{size}x{size}.png"), png(logo, size))
write(os.path.join(TAURI, "128x128@2x.png"), png(logo, 256))
write(os.path.join(TAURI, "icon.png"), png(logo, 512))
ico(logo, os.path.join(TAURI, "icon.ico"))
for size in (16, 22, 24, 32, 48, 64):
    write(os.path.join(TAURI, f"tray-{size}.png"), png(logo, size))
write(os.path.join(TAURI, "tray.png"), png(logo, 64))
write(os.path.join(TAURI, "notify.png"), png(logo, 256))
write(os.path.join(ASSETS, "skykeep-mark.png"), png(logo, 512))

# ---- Each app's icon.
for app in APPS:
    svg = os.path.join(APPS_OUT, f"{app}.svg")
    write(svg, icon_svg(app))
    write(os.path.join(APPS_OUT, f"{app}-256.png"), png(svg, 256))
    # The Store package's tiles are drawn from this (its largest is about 744 px).
    write(os.path.join(APPS_OUT, f"{app}-1024.png"), png(svg, 1024))
    ico(svg, os.path.join(APPS_OUT, f"{app}.ico"))
    # Every size the launchers ask for, in the icon theme's own layout: the SVG alone left
    # launchers that draw no SVG showing every app blank (#18).
    for s in (16, 24, 32, 48, 64, 128, 256, 512):
        write(os.path.join(APPS_OUT, "hicolor", f"{s}x{s}", "apps", f"{APP_ID}.{app.capitalize()}.png"), png(svg, s))
    if app != "send":
        write(os.path.join(ASSETS, "apps", f"{app}.svg"), icon_svg(app))

# ---- Android's adaptive icon, as vectors: the plate's gradient behind, the keep in front,
# inside the 66 dp safe zone of the 108 dp canvas whatever mask the launcher cuts, and the
# keep alone as the monochrome layer that themed icons tint.
SCALE = 52 / 480  # the keep 52 dp tall; its corners 31 dp from the centre, inside the 33 dp zone
TX, TY = 54 - 512 * SCALE, 54 - 540 * SCALE
top, foot, _ = PLATES["skykeep"]


def keep_vector(colour):
    return f"""<?xml version="1.0" encoding="utf-8"?>
<!-- Made by packaging/icons/make.py: the keep, inside the adaptive icon's safe zone. -->
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="108dp" android:height="108dp"
    android:viewportWidth="108" android:viewportHeight="108">
    <group android:scaleX="{SCALE:.5f}" android:scaleY="{SCALE:.5f}"
        android:translateX="{TX:.3f}" android:translateY="{TY:.3f}">
        <path android:fillColor="{colour}" android:fillType="evenOdd"
            android:pathData="{KEEP}" />
    </group>
</vector>
"""


write(os.path.join(ANDROID, "ic_launcher_foreground.xml"), keep_vector("#FFFFFFFF"))
write(os.path.join(ANDROID, "ic_launcher_monochrome.xml"), keep_vector("#FF000000"))
write(
    os.path.join(ANDROID, "ic_launcher_background.xml"),
    f"""<?xml version="1.0" encoding="utf-8"?>
<!-- Made by packaging/icons/make.py: the logo's plate, top to foot. -->
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    xmlns:aapt="http://schemas.android.com/aapt"
    android:width="108dp" android:height="108dp"
    android:viewportWidth="108" android:viewportHeight="108">
    <path android:pathData="M0,0h108v108h-108z">
        <aapt:attr name="android:fillColor">
            <gradient android:type="linear"
                android:startX="54" android:startY="0" android:endX="54" android:endY="108">
                <item android:offset="0" android:color="#FF{top[1:].upper()}" />
                <item android:offset="1" android:color="#FF{foot[1:].upper()}" />
            </gradient>
        </aapt:attr>
    </path>
</vector>
""",
)
# The whole logo, plate and keep, for the app's own screens (sign-in, setup).
write(
    os.path.join(ANDROID, "skykeep_logo.xml"),
    f"""<?xml version="1.0" encoding="utf-8"?>
<!-- Made by packaging/icons/make.py: Skykeep's logo, for the app's own screens. -->
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    xmlns:aapt="http://schemas.android.com/aapt"
    android:width="1024dp" android:height="1024dp"
    android:viewportWidth="1024" android:viewportHeight="1024">
    <path android:pathData="{PLATE}">
        <aapt:attr name="android:fillColor">
            <gradient android:type="linear"
                android:startX="512" android:startY="64" android:endX="512" android:endY="960">
                <item android:offset="0" android:color="#FF{top[1:].upper()}" />
                <item android:offset="1" android:color="#FF{foot[1:].upper()}" />
            </gradient>
        </aapt:attr>
    </path>
    <path android:fillColor="#FFFFFFFF" android:fillType="evenOdd" android:pathData="{KEEP}" />
</vector>
""",
)
print("icons made")
