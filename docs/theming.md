# Themes

Skykeep can wear a theme: your own colours and fonts, or a palette your desktop or a tool writes
for it (Kestrel, Matugen, pywal). Skykeep ships no themes of its own; it reads yours. A theme is a small JSON file. It only names colours, fonts and a few
numbers and choices for the shape of Skykeep's parts, and Skykeep draws them through its own
design, so a theme can't break with an update, can't run anything, and can't make text
unreadable.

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
as soon as it is saved (Skykeep watches the folder, and the file a theme links to), so you can
tune it with the app open beside your editor. A file caught half-saved keeps showing its last
good version, in every window, one opened meanwhile too.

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
| `text` | Text | 4.5:1 (WCAG AA) on the window, a sheet, a field and the sidebar; 7:1 under Increase Contrast |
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
them where it blurs see-through windows (below). Everything that sits on the window goes
see-through with it, in the theme's own colours:

- **The window** keeps `tint` of its `background` colour.
- **Sidebars**, Settings' own and Home's tiles are glass laid on it at 40%, so a card still reads
  as a card while your desktop shows through it: your `sidebar` colour, or, left out, the glass
  colour Skykeep works out from your `sheet` (and in Light, your `background` too), so it never
  clashes with the window.
- **What scrolls under a heading** fades under it rather than being hidden by a bar: Photos'
  header lays the window's own see-through colour over the photos only while photos are under
  it, and Contacts' letters scroll with the names, as Notes' headings do.
- **Lines** (a solid `separator`) are drawn in your text colour, see-through, at the same step
  from your `background`: on the window's own colour the same line, over the wallpaper never a
  dark rule.
- **Toolbar capsules, round buttons and a segmented control's chosen segment** are glass a
  shade lighter than the window, not your `sheet`, and Calendar's events are tinted over the
  window as it is drawn.
- **The photo viewer** shows the photo over your desktop's frost.
- **Menus, popovers, sheets and fields** keep their own solid material, so text never sits over
  text.

`tint` is how much of the window's own colour stays over what is behind, from 0 to 1, kept
exactly as the theme sets it, as your desktop's own windows keep theirs. Left out, Skykeep uses
the least tint at which every text colour still reads over any wallpaper, white or black (for a
typical dark theme about 0.79).

- **Where:** Linux on Wayland (Hyprland, KDE Plasma, GNOME, COSMIC, Sway…). On X11 and on
  Windows the window stays solid for now.
- **Blurred:** the window is see-through everywhere above, but blurred only where your desktop
  blurs see-through windows by itself: Hyprland (`decoration:blur`), SwayFX, Wayfire with its
  blur plugin. KDE Plasma, GNOME, COSMIC and niri blur only a window that asks them to, which
  Skykeep doesn't yet, and Sway blurs nothing: there your wallpaper shows through sharp. Leave
  `tint` out on those desktops: Skykeep then keeps enough of the window's colour for text to
  read over any wallpaper.
- **When:** each window is made see-through as it opens: one already open when the theme changes
  follows the next time it opens. There is no setting to turn on.
- **Solid regardless:** Pure Black (in Dark), Increase Contrast, Reduce Transparency, and Windows' high
  contrast.

### Design

Colours aside, a theme can give Skykeep the shape and states of your desktop's own apps: their
corners, a sidebar that is part of the window or a card on it, filled or outlined groups, how a
hover or a selection is shaded, and how a segmented control and a switch show what is chosen.
These are data like the colours, nothing desktop-specific is built in, and every key is
optional: one left out is Skykeep's own, and a theme with no `design` draws Skykeep exactly as
it is.

```json
"design": {
  "radius": { "window": 24, "card": 12, "row": 12, "control": 8 },
  "pill": true,
  "sidebar": "flush",
  "cards": { "style": "filled", "fill": 0.08 },
  "states": { "hover": 0.06, "press": 0.12, "selected": 0.14, "selection": "neutral" },
  "segmented": { "chosen": "raised", "track": 0.08, "cap": 0.14 },
  "switchKnob": "on-accent",
  "type": { "title": 17, "titleWeight": 600, "rowWeight": 500 },
  "headings": "label"
}
```

| Key | What it shapes | Range or choices | Skykeep's own |
|---|---|---|---|
| `radius.window` | Sheets, menus, popovers and toasts, in px | 0 to 28 | 12 |
| `radius.card` | Settings' groups, Home's tiles, a sidebar drawn as a card, Photos' months and years | 0 to 24 | 10 |
| `radius.row` | A row's highlight: every sidebar, and Notes', Contacts' and Drive's lists | 0 to 14 | 7 |
| `radius.control` | Fields, icon buttons, pop-up buttons; buttons too when `pill` is false | 0 to 14 | 7 |
| `pill` | Buttons, chips, segmented controls, search and toolbar capsules as pills; `false` gives them the control's corner | `true`, `false` | `true` |
| `sidebar` | `inset`: a card 8px in from the window's edges. `flush`: part of the window, one hairline at its side, in the window's colour or your `sidebar` colour | `inset`, `flush` | `inset` |
| `cards.style` | `outlined`: a fill with an edge. `filled`: the fill alone, the hairlines between rows inset to the rows' padding | `outlined`, `filled` | `outlined` |
| `cards.fill` | The card's fill: your text colour at this strength over the window, or `"sheet"` for your `sheet` colour | 0 to 0.2, or `"sheet"` | 0.04 |
| `states.hover` | A row or control under the pointer: your text colour at this strength over what it is on | 0 to 0.3 | 0.06 |
| `states.press` | The same, held down | 0 to 0.3 | 0.12 |
| `states.selected` | A chosen row, a pressed toggle | 0 to 0.3 | 0.11 |
| `states.selection` | A sidebar's chosen row: shaded (`neutral`) or filled with the accent, its words in the colour that reads on it (`accent`) | `neutral`, `accent` | `neutral` |
| `segmented.chosen` | `raised`: a cap over the track. `sunken`: pressed into it, with an inner shadow | `raised`, `sunken` | `raised` |
| `segmented.track` | The track, as your text colour over what it is on | 0 to 0.3 | 0.07 |
| `segmented.cap` | The chosen segment, as your text colour laid on the track. Left out: `raised` is the sheet colour on a soft shadow, `sunken` the `selected` strength | 0 to 0.3 | |
| `switchKnob` | `light`: a white knob on the accent's deep shade. `on-accent`: the switch in the accent itself, its knob in the colour that reads on it | `light`, `on-accent` | `light` |
| `type.title` | A pane's title, in px at the default text size; it still follows your system's text size | 15 to 28 | 22 |
| `type.titleWeight` | Its weight | 400 to 800 | 700 |
| `type.rowWeight` | The words of a sidebar's rows and of Settings' rows | 400 to 700 | 400 |
| `headings` | A section of Settings: a `heading` above its card, or a small quiet `label` at the inset of the card's words | `heading`, `label` | `heading` |

A number outside its range is drawn at its nearest end; a value of the wrong kind or a key
Skykeep doesn't have is left out. Settings says each one, as it says a colour moved. The design
is the same in Light and Dark; the strengths are laid in each appearance's own text colour, so
one theme reads either way.

Every fill a design key makes is checked as the colours are: a card, a hover, a press, a
selection, a segmented track and its cap are laid over everything they can sit on (the window,
a sheet, a sidebar, a card; a frosted window's tint over any wallpaper), and a strength at which
any text on it would fall short (every text colour, the red and accent text 4.5:1; Skykeep's own
text 7:1) is eased down until it reads. Increase Contrast keeps its own firmer fills and edges.

## Readable, always

Every text colour is checked against what it sits on, with the WCAG 2 contrast ratios in the
table. One that falls short has only its lightness moved, keeping its hue, until it reads.
Settings says how many colours were moved, and **Details** lists each one, from and to. A file
Skykeep can't read, or a key it doesn't know, is said there too, in your language.

Your other settings keep their say:

- **Pure Black** still blacks out the window in Dark; the theme's text and accent stay. It only
  ever applies to a dark window: Light keeps its own window (and its frost), and so does a
  theme whose `dark` colours are light.
- **Increase Contrast** (your desktop's, or Windows') keeps its own firmer secondary and tertiary
  text, separators and edges; the theme's main text (at 7:1 there), accent (its text shade at 7:1) and red stay.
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

A theme is one file with nothing in it but colours, names and a few numbers, so it's safe to
share and to use from anyone. Post the file, or its text, wherever you like.
