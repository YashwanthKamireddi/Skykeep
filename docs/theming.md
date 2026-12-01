# Themes

Skykeep can wear a theme: your own colours and fonts, or a palette a tool like Matugen or pywal
writes from your wallpaper. A theme is a small JSON file. It only names colours and fonts, and
Skykeep draws them through its own design, so a theme can't break with an update, can't run
anything, and can't make text unreadable.

Choose one in **Settings › General › Theme**. **Themes Folder** opens the folder they live in:

| System | Folder |
|---|---|
| Linux | `~/.config/skykeep/themes/` |
| Windows | `%APPDATA%\skykeep\themes\` |

Save a file there and it shows in the list. Edit the theme in use and Skykeep draws it again
within two seconds, so you can tune it with the app open beside your editor.

## A theme

```json
{
  "$schema": "https://raw.githubusercontent.com/YashwanthKamireddi/Skykeep/main/docs/theme.schema.json",
  "schema": 1,
  "name": "Dusk",
  "author": "You",
  "fonts": { "ui": "Inter", "mono": "JetBrains Mono" },
  "dark": {
    "background": "#1c1a29",
    "sheet": "#25223a",
    "text": "#ebe6f7",
    "accent": "#c4a7e7"
  }
}
```

Everything but `schema` is optional. What a theme leaves out stays Skykeep's own: a theme with
only `dark` leaves Light as it is, and one with only an `accent` changes nothing else. The
`$schema` line lets editors such as VS Code and Zed check the file and suggest keys as you type.

### Colours

Each of `light` and `dark` can set:

| Key | What it colours | Kept readable at |
|---|---|---|
| `background` | The window, behind everything | |
| `sheet` | Panes, cards and sheets on the window | |
| `field` | Text fields and search | |
| `text` | Text | 7:1 on the window, a sheet and a field |
| `secondaryText` | Dates, counts, second lines | 4.5:1 on the window and a sheet |
| `tertiaryText` | The quietest text | 4.5:1 on the window and a sheet |
| `separator` | Lines between rows; may carry alpha, `#rrggbbaa` | |
| `accent` | Buttons, selection, links, in every app but Notes and Calendar | its text shade 4.5:1, its filled shade under white 4.5:1 |
| `notes` | Notes' own colour (Skykeep's is amber) | as `accent` |
| `calendar` | Calendar's own colour (Skykeep's is red) | as `accent` |
| `danger` | Delete and warnings | 4.5:1 on the window and a sheet |

Colours are `#rgb` or `#rrggbb`. Skykeep works out everything else from these: the glass of
sidebars and menus, hover and press shades, focus rings, and each accent's shades.

### Fonts

`fonts.ui` is the interface's font and `fonts.mono` the fixed-width one, each by name. Skykeep's
own fonts stand behind them, so a font that isn't installed falls back to Skykeep's. Sizes
aren't part of a theme: they follow your system's text size and Skykeep's zoom.

## Readable, always

Every text colour is checked against what it sits on, with the WCAG 2 contrast ratios in the
table. One that falls short has only its lightness moved, keeping its hue, until it reads.
Settings says how many colours were moved; hover over that line to see each one, from and to.
A file Skykeep can't read, or a key it doesn't know, is said there too.

Your other settings keep their say:

- **Accent Colour › Desktop** wins over a theme's accent.
- **Pure Black** still blacks out the window in Dark; the theme's text and accent stay.
- **Increase Contrast** (your desktop's, or Windows') keeps its own firmer secondary text and
  edges, and the accent's text shade reads at 7:1.

## From your wallpaper

### Matugen

Copy [templates/matugen.json](themes/templates/matugen.json) beside your Matugen config and add
to `config.toml`:

```toml
[templates.skykeep]
input_path = "~/.config/matugen/templates/skykeep.json"
output_path = "~/.config/skykeep/themes/wallpaper.json"
```

Choose **Wallpaper** in Settings once. Each time Matugen runs, Skykeep follows.

### pywal

Copy [templates/pywal.json](themes/templates/pywal.json) to `~/.config/wal/templates/skykeep.json`.
pywal writes it to `~/.cache/wal/skykeep.json`; link that into the themes folder:

```sh
mkdir -p ~/.config/skykeep/themes
ln -sf ~/.cache/wal/skykeep.json ~/.config/skykeep/themes/pywal.json
```

### Just the accent

If you only want your desktop's accent colour (Kestrel's wallpaper colour, GNOME's, KDE's or
Windows'), you don't need a theme: choose **Settings › General › Accent Colour › Desktop**.

## Examples

[Dusk](themes/dusk.json), [Paper](themes/paper.json) and [Midnight](themes/midnight.json). Copy
one into your themes folder to start from.

## Sharing

A theme is one file with nothing in it but colours and names, so it's safe to share and to use
from anyone. Post the file, or its text, wherever you like.
