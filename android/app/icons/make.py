# Each app's own launcher icon on Android (the activity-aliases in AndroidManifest.xml): the
# desktop's per-app artwork (packaging/icons/apps/<app>-1024.png) as an adaptive icon, so the
# phone shows the same icon for Notes, Reminders, Photos and Drive as the desktop's launchers.
#   foreground: the artwork trimmed to what it draws and set in the middle, as wide as Skykeep's
#               own logo is in ic_launcher_foreground (inside the mask's safe zone), per density
#   background: the light tone behind Skykeep's logo (@color/ic_launcher_background)
#   monochrome: the app's own mark, res/drawable/ic_<app>.xml (android/icons.py), for themed icons
# New artwork: replace packaging/icons/apps/<app>-1024.png (or point ART at it) and run again.
# Run from the repository (needs ImageMagick's `magick`): python3 android/app/icons/make.py
import os, subprocess

ART = "packaging/icons/apps/{app}-1024.png"
RES = "android/app/src/main/res"
APPS = ["notes", "reminders", "photos", "drive"]
# The adaptive icon is 108 dp square; the mask shows the middle 72 dp and keeps a 66 dp circle
# whole. Skykeep's logo spans 242 of 432 px across (about 60 dp), centred: the apps match it.
WIDTH = 242 / 432
DENSITIES = {"mdpi": 1, "hdpi": 1.5, "xhdpi": 2, "xxhdpi": 3, "xxxhdpi": 4}

def magick(*args):
  return subprocess.run(["magick", *args], check=True, capture_output=True, text=True).stdout

for app in APPS:
  art = ART.format(app=app)
  for density, scale in DENSITIES.items():
    side = round(108 * scale)
    out = f"{RES}/mipmap-{density}/ic_launcher_{app}_foreground.png"
    # -trim: the artwork's own bounds (its transparent margins go); then fitted to the width,
    # the height following, and centred on a transparent square the size of the whole icon.
    magick(art, "-trim", "+repage", "-filter", "Lanczos", "-resize", f"{round(side * WIDTH)}x{round(side * WIDTH)}",
           "-background", "none", "-gravity", "center", "-extent", f"{side}x{side}", "-strip", out)
  # The mark is 24 dp; inset so it stands 48 dp across in the 108 dp layer, as Android's own
  # themed icons draw their glyphs.
  with open(f"{RES}/drawable/ic_launcher_{app}_monochrome.xml", "w") as f:
    f.write('<?xml version="1.0" encoding="utf-8"?>\n'
            f'<!-- {app.capitalize()}\'s mark for themed icons; made by android/app/icons/make.py. -->\n'
            '<inset xmlns:android="http://schemas.android.com/apk/res/android"\n'
            f'    android:drawable="@drawable/ic_{app}" android:inset="27.7%" />\n')
  for name in (f"ic_launcher_{app}", f"ic_launcher_{app}_round"):
    with open(f"{RES}/mipmap-anydpi-v26/{name}.xml", "w") as f:
      f.write('<?xml version="1.0" encoding="utf-8"?>\n'
              f'<!-- {app.capitalize()}\'s launcher icon (its activity-alias in AndroidManifest.xml), the\n'
              f'     desktop\'s {app}-1024.png on Skykeep\'s light tone; made by android/app/icons/make.py. -->\n'
              '<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">\n'
              '    <background android:drawable="@color/ic_launcher_background" />\n'
              f'    <foreground android:drawable="@mipmap/ic_launcher_{app}_foreground" />\n'
              f'    <monochrome android:drawable="@drawable/ic_launcher_{app}_monochrome" />\n'
              '</adaptive-icon>\n')
  print(app)
