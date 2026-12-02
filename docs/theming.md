# Themes

Skykeep can wear a theme: your own colours and fonts, or a palette your desktop or a tool writes
for it (Kestrel, Matugen, pywal). Skykeep ships no themes of its own; it reads yours. A theme is a small JSON file. It only names colours and fonts, and
Skykeep draws them through its own design, so a theme can't break with an update, can't run
anything, and can't make text unreadable.

Choose one in **Settings › General › Theme**: Skykeep's own look, **Match Desktop** (just your
desktop's accent colour, live, on Skykeep's own window), or a theme file. **Themes Folder**
opens the folder theme files live in:

| How Skykeep is installed | Themes folder |
|---|---|
| Linux: .deb, .rpm, AppImage, AUR, COPR | `~/.config/skykeep/themes/` |
| Linux: Flatpak | `~/.config/skykeep/themes/` (the app is allowed this one folder of your config) |
| Linux: Snap | `~/snap/skykeep/current/.config/skykeep/themes/` (a Snap can't reach `~/.config`) |
| Windows: any installer, the Microsoft Store too | `Documents\Skykeep\Themes\` |

Save a file there and it shows in the list. Edit the theme in use and Skykeep draws it again
within two seconds, so you can tune it with the app open beside your editor. A file caught
half-saved keeps showing its last good version.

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
| `sidebar` | Every app's sidebar, Settings' own and Home's tiles, drawn as glass | |
| `text` | Text | 7:1 on the window, a sheet, a field and the sidebar |
| `secondaryText` | Dates, counts, second lines | 4.5:1 on the window, a sheet and the sidebar |
| `tertiaryText` | The quietest text | 4.5:1 on the window, a sheet and the sidebar |
| `separator` | Lines between rows; may carry alpha, `#rrggbbaa` | |
| `accent` | Buttons, selection, links, in every app but Notes and Calendar | its text shade 4.5:1, its filled shade under white 4.5:1 |
| `notes` | Notes' own colour (Skykeep's is amber) | as `accent` |
| `calendar` | Calendar's own colour (Skykeep's is red) | as `accent` |
| `danger` | Delete and warnings | 4.5:1 on the window and a sheet |

Colours are `#rgb` or `#rrggbb`. Skykeep works out everything else from these: the glass of
sidebars (unless `sidebar` sets it) and menus, hover and press shades, focus rings, and each accent's shades.

### Fonts

`fonts.ui` is the interface's font and `fonts.mono` the fixed-width one, each by name. Skykeep's
own fonts stand behind them, so a font that isn't installed falls back to Skykeep's. Sizes
aren't part of a theme: they follow your system's text size and Skykeep's zoom.

### A frosted window

```json
"window": { "material": "frosted", "tint": 0.72 }
```

A frosted theme makes Skykeep's windows see-through, with your desktop blurring what is behind
them, as Kestrel, Hyprland or KDE do for other apps. Everything that sits on the window goes
see-through with it, in the theme's own colours:

- **The window** keeps `tint` of its `background` colour.
- **Sidebars**, Settings' own and Home's tiles are glass laid on it at 40%, so a card still reads
  as a card while your desktop shows through it: your `sidebar` colour, or, left out, the glass
  colour Skykeep works out from your `sheet` (and in Light, your `background` too), so it never
  clashes with the window.
- **What scrolls under a heading** fades under it rather than being hidden by a bar: Photos'
  header lays the window's own see-through colour over the photos only while photos are under
  it, and Contacts' letters scroll with the names, as Notes' headings do.
- **The photo viewer** shows the photo over your desktop's frost.
- **Menus, popovers, sheets and fields** keep their own solid material, so text never sits over
  text.

`tint` is how much of the window's own colour stays over what is behind, from 0 to 1. Skykeep
raises it to the least at which every text colour still reads over any wallpaper, white or
black, blurred or not (for a typical dark theme about 0.79), so frosted can't make Skykeep
unreadable. The glass of the sidebars is checked the same way, laid over the window, and raised
where a theme's text would need it.

- **Where:** Linux on Wayland (Hyprland, KDE Plasma, GNOME, COSMIC, Sway…). On X11 and on
  Windows the window stays solid for now.
- **When:** a window is made see-through as it opens, so turning frosted on or off takes effect
  when Skykeep starts again; Settings offers **Restart**.
- **Solid regardless:** Pure Black, Increase Contrast, Reduce Transparency, and Windows' high
  contrast. **Settings › General › Frosted Window › Off** keeps it solid too.

## Readable, always

Every text colour is checked against what it sits on, with the WCAG 2 contrast ratios in the
table. One that falls short has only its lightness moved, keeping its hue, until it reads.
Settings says how many colours were moved, and **Details** lists each one, from and to. A file
Skykeep can't read, or a key it doesn't know, is said there too, in your language.

Your other settings keep their say:

- **Pure Black** still blacks out the window in Dark; the theme's text and accent stay.
- **Increase Contrast** (your desktop's, or Windows') keeps its own firmer secondary and tertiary
  text, separators and edges; the theme's main text, accent (its text shade at 7:1) and red stay.
- **Match Desktop** is its own choice: it uses Skykeep's window with your desktop's accent. To
  combine your desktop's colours with a whole palette, have your desktop or a tool write a theme
  file (below).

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
pywal writes it to `~/.cache/wal/skykeep.json`; copy it into the themes folder each time, for
example with pywal's `-o` hook running:

```sh
mkdir -p ~/.config/skykeep/themes
cp ~/.cache/wal/skykeep.json ~/.config/skykeep/themes/pywal.json
```

A symlink works too, except in the Flatpak, which can't see `~/.cache`. pywal's light mode
(`wal -l`) writes its colours into the same `dark` block; Skykeep reads which way they run from
the window itself, so they read either way.

### Kestrel

Kestrel writes `~/.config/skykeep/themes/kestrel.json` itself whenever your wallpaper changes.
Choose **Kestrel** once.

### Just the accent

If you only want your desktop's accent colour (GNOME 47+, KDE Plasma 6, COSMIC, Kestrel or
Windows), you don't need a theme: choose **Settings › General › Theme › Match Desktop**. Older
desktops (XFCE, Cinnamon, MATE, GNOME before 47) don't share one; Settings says so.

## Sharing

A theme is one file with nothing in it but colours and names, so it's safe to share and to use
from anyone. Post the file, or its text, wherever you like.
