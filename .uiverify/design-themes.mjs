// Three themes that use every design key (docs/theming.md, Design), each written the way a
// desktop of that family would write it: Skykeep draws all three through the same keys, with no
// look of any of them built in. Used by theme-design.mjs and themes.test.mjs.

// Kestrel's own Settings (its Black look): a flush sidebar, filled borderless cards at radius 12
// with inset hairlines, a raised chosen segment of ink 14% on an ink 8% track, the switch's knob
// on the accent, medium row labels, small quiet section labels, radii 24/12/12/8, pills.
export const KESTREL = {
  schema: 1,
  name: "Kestrel design",
  dark: { background: "#000000", sheet: "#141414", field: "#272727", separator: "#2e2e2e", text: "#f5f5f5", accent: "#69b2ff" },
  light: { background: "#f4f4f5", sheet: "#ffffff", field: "#ffffff", separator: "#dcdce0", text: "#101012", accent: "#1f6fd6" },
  design: {
    radius: { window: 24, card: 12, row: 12, control: 8 },
    pill: true,
    sidebar: "flush",
    cards: { style: "filled", fill: 0.08 },
    states: { hover: 0.06, press: 0.12, selected: 0.14, selection: "neutral" },
    segmented: { chosen: "raised", track: 0.08, cap: 0.14 },
    switchKnob: "on-accent",
    type: { title: 17, titleWeight: 600, rowWeight: 500 },
    headings: "label",
  },
};

// GNOME's libadwaita: a flush sidebar in its own shade, boxed lists filled with the card colour,
// 6px controls that aren't pills, a raised toggle, a light switch knob, bold titles.
export const ADWAITA = {
  schema: 1,
  name: "Adwaita-like",
  light: { background: "#fafafb", sheet: "#ffffff", field: "#ffffff", sidebar: "#ebebed", separator: "#0000061f", text: "#2e2e33", accent: "#3584e4" },
  dark: { background: "#222226", sheet: "#36363a", field: "#3a3a3e", sidebar: "#2e2e32", separator: "#ffffff17", text: "#ffffff", accent: "#78aeed" },
  design: {
    radius: { window: 12, card: 12, row: 6, control: 6 },
    pill: false,
    sidebar: "flush",
    cards: { style: "filled", fill: "sheet" },
    states: { hover: 0.07, press: 0.16, selected: 0.1, selection: "neutral" },
    segmented: { chosen: "raised", track: 0.08 },
    switchKnob: "light",
    type: { title: 20, titleWeight: 800, rowWeight: 400 },
    headings: "heading",
  },
};

// KDE's Breeze: a flush view-coloured sidebar, framed (outlined) groups on the view colour, small
// 3px corners, the selection in the accent, a sunken chosen toggle.
export const BREEZE = {
  schema: 1,
  name: "Breeze-like",
  light: { background: "#eff0f1", sheet: "#ffffff", field: "#ffffff", sidebar: "#ffffff", separator: "#bcbebf", text: "#232629", accent: "#3daee9" },
  dark: { background: "#202326", sheet: "#141618", field: "#141618", sidebar: "#141618", separator: "#3f4448", text: "#fcfcfc", accent: "#3daee9" },
  design: {
    radius: { window: 8, card: 5, row: 3, control: 3 },
    pill: false,
    sidebar: "flush",
    cards: { style: "outlined", fill: "sheet" },
    states: { hover: 0.08, press: 0.14, selected: 0.12, selection: "accent" },
    segmented: { chosen: "sunken", track: 0.05, cap: 0.12 },
    switchKnob: "light",
    type: { title: 18, titleWeight: 600, rowWeight: 400 },
    headings: "heading",
  },
};

export const DESIGN_THEMES = { kestrel: KESTREL, adwaita: ADWAITA, breeze: BREEZE };
