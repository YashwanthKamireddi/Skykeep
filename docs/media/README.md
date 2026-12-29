# Media for the README

Every image the top-level `README.md` shows lives here. They're taken from the real interface by `.uiverify/readme-shots.mjs`, using the demo library in `.uiverify/readme-fixture.mjs` and the pictures drawn by `.uiverify/readme-pictures.mjs`.

```sh
node .uiverify/readme-shots.mjs                  # every still, the hero and the social preview
node .uiverify/readme-shots.mjs notes hero       # only those scenes
PNG=1 OUT=~/shots node .uiverify/readme-shots.mjs   # full 2x PNGs, not scaled down, for posts
PORT=4330 node .uiverify/readme-shots.mjs        # preview on another port
ICONS=~/icons node .uiverify/readme-shots.mjs    # a new icon set: ~/icons/<app>.png (LOGO=file.png for the logo)
POSTER_FONT=path/to/InstrumentSans.ttf node .uiverify/readme-shots.mjs social   # the preview's type
node .uiverify/media-check.mjs                   # sizes, limits and light/dark pairs
```

Needs ImageMagick (and ffmpeg for the opt-in `hero-anim` scene). Each app still is a 1200 × 760 window drawn at 2x, framed, then written 1676 px wide (sharp at the README's 838 px column on a 2x screen) as WebP at quality 90, method 6, metadata stripped. The script waits for fonts and every picture in view before it takes a still. The social preview's wordmark is set in Instrument Sans when `POSTER_FONT` points at it, otherwise in the system's sans.

## Files

| File | Shows | Limit |
|---|---|---|
| `hero-light.webp`, `hero-dark.webp` | The seven icons (six apps and Send to iPhone) on the brand's flat field, above one real window: Notes in light, Photos in dark | 450 KB |
| `notes-light.webp`, `notes-dark.webp` | Folders, pinned notes, and a note with a #tag, a link, a picture, a checklist and a table | 200 KB |
| `reminders-light.webp`, `reminders-dark.webp` | A list with sections, subtasks, a priority, flags, tags, a link and a place; smart lists and tags beside it | 200 KB |
| `calendar-light.webp`, `calendar-dark.webp` | A week with four calendars, an all-day trip, a birthday and reminders | 200 KB |
| `contacts-light.webp`, `contacts-dark.webp` | Contacts with photos, lists, and a full card with related names | 200 KB |
| `drive-light.webp`, `drive-dark.webp` | A folder in grid view with picture and document thumbnails | 200 KB |
| `photos-light.webp`, `photos-dark.webp` | The library by month, with videos, favourites and albums | 200 KB |
| `connections-light.webp`, `connections-dark.webp` | An AI app asking to add three reminders, on Skykeep's own card with Deny and Allow, in a 1000 × 640 window | 200 KB |
| `icons/{notes,reminders,calendar,contacts,drive,photos}.png` | The six app icons the README's app grid shows at 24 px, written at 128 px from the `ICONS` set (scene `icons`) | 30 KB |
| `icons/logo.png` | The README's header logo (shown at 96 px), written at 192 px from `LOGO` (scene `icons`) | 30 KB |
| `social-preview.png` | GitHub's social preview, 1280 × 640: the name, the line, one Notes window and three app icons. Not shown in the README; set by hand in the repository's settings (Social preview) | under 1 MB |
| `screenshots/{skykeep,notes,reminders,calendar,photos}-light.png` | The metainfo's screenshots (Flathub, GNOME Software, Discover): the window alone with its own shadow on a transparent canvas, no backdrop and no words, at most 2000 × 1400. `skykeep-light.png` is still the earlier framed shot until the `settings` scene is re-run | 1 MB |

`hero-anim-light.webp` and `hero-anim-dark.webp` are the README's hero: Skykeep's Home, then each of the six apps opening from its card in a window of its own, on the icons' porcelain sweep. Made only when asked for (`node .uiverify/readme-shots.mjs hero-anim`, needs ffmpeg); `hero-light/dark.webp` are their stills.

## Rules for every image

- **Demo data only.** Invented names, `example.com` emails and 555-01xx phone numbers. Nothing real from anyone's library, no school or workplace names.
- **Pictures** are all drawn by the harness (`readme-pictures.mjs`): photos, thumbnails, the note's picture and the contacts' illustrated portraits. No photo file is read. Never a personal photo.
- Look over every frame before committing: sidebars, avatars, toasts and window titles.

## Android

`android/` holds the three Android stills the README shows: the app's own screens drawn on the JVM over an invented demo library (Robolectric and Roborazzi, `./gradlew :app:testDebugUnitTest --tests '*Shots*' -Pshots=<folder>`, as #436 added), each written 720 px wide as WebP.

| File | Shows |
|---|---|
| `android/calendar-light.webp`, `android/calendar-dark.webp` | Calendar: the month, with the day's events under it |
| `android/notes-light.webp`, `android/notes-dark.webp` | Notes grouped by when they changed, pinned first |
| `android/photos-light.webp`, `android/photos-dark.webp` | The library by month |
