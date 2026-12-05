/**
 * Themes: small JSON files of colours and font names that anyone can make (docs/theming.md),
 * read from Skykeep's themes folder (themes.rs) and drawn through Skykeep's own design.
 *
 * A theme can only say what its public keys say: each appearance's window, sheet, field, sidebar,
 * three text colours, separator, accent, Notes' and Calendar's colours and the red for
 * danger, and the fonts by name. Everything else (glass, fills, hover and press shades,
 * focus rings) is worked out from those, as Skykeep's own look is. Nothing in a theme is run
 * and nothing is fetched, so a theme can't break with an update the way stylesheets aimed
 * at an app's insides do, or carry anything but colours. Its `design` (themeDesign.ts) is the
 * same kind of data: a few checked numbers and choices for the shape and states of Skykeep's
 * shared parts, drawn through custom properties and root marks Skykeep's own look already uses.
 *
 * And every theme reads: each text colour is checked against what it sits on (WCAG 2 AA,
 * 4.5:1, for every text colour a theme sets; Skykeep's own main text, and the main text under
 * Increase Contrast, 7:1), the accent's shades are worked out
 * as the desktop's are (palette.ts), and a colour that falls short has only its lightness
 * moved until it reads. What was moved is said in Settings, from and to.
 */
import { accentShades, contrast, hexRgb, luminance, readableAgainst, rgbHex, type Rgb, type Scheme } from "./palette.ts";
import { DESIGN_ATTRS, OWN_ACCENT_TEXT, OWN_SEEDS, designSheet, designSurfaces, parseDesign, type Design, type DesignNote, type Ground, type Laid } from "./themeDesign.ts";

export { DESIGN, inkCeiling } from "./themeDesign.ts";

export const SCHEMA = 1;
export const KEY = "skykeep.theme";
/** What the app says when the themes folder changed (themes.rs, CHANGED). */
const CHANGED = "quince://themes";

const COLOUR_KEYS = [
  "background",
  "sheet",
  "field",
  "sidebar",
  "text",
  "secondaryText",
  "tertiaryText",
  "separator",
  "accent",
  "notes",
  "calendar",
  "danger",
] as const;
type ColourKey = (typeof COLOUR_KEYS)[number];
export type Colours = Partial<Record<ColourKey, string>>;

export interface Theme {
  file: string;
  name: string;
  author?: string;
  fonts: { ui?: string; mono?: string };
  light?: Colours;
  dark?: Colours;
  /** A see-through window the compositor blurs behind (frost.rs, lib/frost.ts), and how much of
   *  the window's own colour to keep over it: a request, raised to what keeps text readable. */
  window?: { material: "opaque" | "frosted"; tint?: number };
  /** The shape and states of Skykeep's shared parts (themeDesign.ts). */
  design?: Design;
}

/** Something to say about a file, said by Settings in the reader's language (settings.themeMsg.*). */
export interface Note {
  code: "notJson" | "notObject" | "newer" | "setsNothing" | "noSchema" | "fontUnknown" | "fontName" | "fontsShape" | "schemeShape" | "colourUnknown" | "notColour" | "notPart" | "windowShape" | DesignNote["code"];
  params?: Record<string, string | number>;
}

export interface Parsed {
  theme: Theme | null;
  /** Why the file can't be used at all. */
  error?: Note;
  /** What in it was left out, and why: unknown keys, values that aren't colours or names. */
  warnings: Note[];
}

export interface Adjustment {
  key: string;
  from: string;
  to: string;
  needed: number;
  /** A design value (themeDesign.ts) rather than a colour: brought into range, or eased to read. */
  kind?: "design";
}

/** Skykeep's own values for each appearance, as tokens.css draws them. */
const DEFAULTS: Record<Scheme, Required<Omit<Colours, "separator" | "sidebar" | "accent" | "notes" | "calendar">>> = {
  light: {
    background: "#eef2f7",
    sheet: "#ffffff",
    field: "#ffffff",
    text: "#151a22",
    secondaryText: "#475161",
    tertiaryText: "#556070",
    danger: "#c1121f",
  },
  dark: {
    background: "#151a22",
    sheet: "#1e242e",
    field: "#10141a",
    text: "#eef2f7",
    secondaryText: "#b4bdc9",
    tertiaryText: "#9aa4b2",
    danger: "#ff6b6b",
  },
};

/** Skykeep's own glass colour (tokens.css --veil-rgb), where a theme leaves its surfaces as they are. */
const VEIL: Record<Scheme, number[]> = { light: [246, 248, 252], dark: [34, 40, 50] };
/** How much of the glass colour a frosted window's plates keep: enough to read as a card of
 *  its own, little enough that the desktop still shows through it as it does the window. */
const PLATE = 0.4;
/** How much of the window's colour a header keeps over what scrolls under it: words under it
 *  show at a tenth, at about 1.2:1, too faint to read as a second line of text. */
const SCRIM = 0.9;

const HEX = /^#(?:[0-9a-f]{3}|[0-9a-f]{6})$/i;
const HEX_ALPHA = /^#(?:[0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/i;
/** A font is named, nothing more: letters, digits, spaces and a few marks, never CSS. */
const FONT = /^[\p{L}\p{N} ._-]{1,64}$/u;

const normal = (hex: string) => {
  const h = hex.toLowerCase();
  return h.length === 4 ? `#${h[1]}${h[1]}${h[2]}${h[2]}${h[3]}${h[3]}` : h;
};

/** A theme file, checked: what can be used, and what was left out. */
export function parseTheme(file: string, text: string): Parsed {
  const warnings: Note[] = [];
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch (e) {
    return { theme: null, error: { code: "notJson", params: { detail: (e as Error).message } }, warnings };
  }
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    return { theme: null, error: { code: "notObject" }, warnings };
  }
  const o = raw as Record<string, unknown>;
  if (typeof o.schema === "number" && o.schema > SCHEMA) {
    return { theme: null, error: { code: "newer", params: { schema: String(o.schema), reads: SCHEMA } }, warnings };
  }
  if (o.schema === undefined) warnings.push({ code: "noSchema", params: { reads: SCHEMA } });
  const theme: Theme = {
    file,
    name: typeof o.name === "string" && o.name.trim() ? o.name.trim().slice(0, 60) : file,
    fonts: {},
  };
  if (typeof o.author === "string" && o.author.trim()) theme.author = o.author.trim().slice(0, 60);

  const fonts = o.fonts;
  if (fonts !== undefined) {
    if (fonts && typeof fonts === "object" && !Array.isArray(fonts)) {
      for (const [k, v] of Object.entries(fonts as Record<string, unknown>)) {
        if (k !== "ui" && k !== "mono") warnings.push({ code: "fontUnknown", params: { key: `fonts.${k}` } });
        else if (typeof v === "string" && FONT.test(v.trim())) theme.fonts[k] = v.trim();
        else warnings.push({ code: "fontName", params: { key: `fonts.${k}` } });
      }
    } else warnings.push({ code: "fontsShape" });
  }

  for (const scheme of ["light", "dark"] as const) {
    const given = o[scheme];
    if (given === undefined) continue;
    if (!given || typeof given !== "object" || Array.isArray(given)) {
      warnings.push({ code: "schemeShape", params: { key: scheme } });
      continue;
    }
    const colours: Colours = {};
    for (const [k, v] of Object.entries(given as Record<string, unknown>)) {
      if (!(COLOUR_KEYS as readonly string[]).includes(k)) {
        warnings.push({ code: "colourUnknown", params: { key: `${scheme}.${k}` } });
        continue;
      }
      const ok = k === "separator" ? HEX_ALPHA : HEX;
      if (typeof v === "string" && ok.test(v.trim())) colours[k as ColourKey] = normal(v.trim());
      else warnings.push({ code: "notColour", params: { key: `${scheme}.${k}`, value: shownValue(v) } });
    }
    theme[scheme] = colours;
  }
  for (const k of Object.keys(o)) {
    if (!["schema", "name", "author", "fonts", "light", "dark", "window", "design", "$schema"].includes(k)) warnings.push({ code: "notPart", params: { key: k.slice(0, 40) } });
  }
  // The window: opaque, or frosted with an optional tint from 0 to 1. Anything else is said and
  // read as opaque, so a theme made for a later Skykeep keeps every colour here.
  const w = o.window;
  if (w !== undefined) {
    const m = w && typeof w === "object" && !Array.isArray(w) ? (w as Record<string, unknown>) : null;
    const material = m?.material;
    const tint = m?.tint;
    if (!m || (material !== "opaque" && material !== "frosted") || (tint !== undefined && !(typeof tint === "number" && tint >= 0 && tint <= 1))) {
      warnings.push({ code: "windowShape" });
    }
    if (material === "frosted") {
      theme.window = { material, ...(typeof tint === "number" && tint >= 0 && tint <= 1 ? { tint } : {}) };
    }
  }
  if (o.design !== undefined) {
    const said: DesignNote[] = [];
    const design = parseDesign(o.design, said);
    warnings.push(...said);
    if (design) theme.design = design;
  }
  if (!theme.light && !theme.dark && !theme.fonts.ui && !theme.fonts.mono && !theme.window && !theme.design) {
    return { theme: null, error: { code: "setsNothing" }, warnings };
  }
  return { theme, warnings };
}

const rgb = (hex: string) => hexRgb(hex);
const NONE: Laid = { cards: [], rows: [], controls: [] };
const towards = (bg: Rgb): "darker" | "lighter" => (luminance(bg) > 0.18 ? "darker" : "lighter");
const mix = (a: Rgb, b: Rgb, t: number): Rgb => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
const triple = (c: Rgb) => c.map((v) => Math.round(v)).join(" ");
/**
 * Which way an appearance's window really runs: by its own background where the theme sets one
 * (a theme's "dark" can be light: pywal's light mode writes there), else the appearance's. What
 * the theme leaves out is Skykeep's own for a window that way, as tokens.css draws it
 * (data-ground, look.ts), and is read so here.
 */
const runsOf = (colours: Colours | undefined, scheme: Scheme): Scheme =>
  colours?.background ? (towards(rgb(colours.background)) === "darker" ? "light" : "dark") : scheme;
/**
 * What the main text must reach: a theme's own text colour is kept wherever it reads at WCAG
 * AA, 4.5:1, as its secondary text is; Skykeep's own text, drawn on a theme's colours, at 7:1 as
 * on its own. Held to 7:1, a palette's text was moved by a shade nobody could see (Catppuccin
 * Latte's at 6.6:1 on its own sheet), and every fill laid under it eased to keep that.
 */
export const textNeed = (colours: Colours): number => (colours.text ? 4.5 : 7);

export interface Resolved {
  /** Custom properties for the window and sheets (left to Pure Black in Dark). */
  surfaces: Record<string, string>;
  /** Text, separator and the red (left to Increase Contrast's own where it sets them). */
  text: Record<string, string>;
  firm: Record<string, string>;
  /** The accent for every app but Notes and Calendar, Notes', Calendar's; and under Increase Contrast. */
  accent: { all?: Record<string, string>; notes?: Record<string, string>; calendar?: Record<string, string> };
  accentMore: { all?: Record<string, string>; notes?: Record<string, string>; calendar?: Record<string, string> };
  adjusted: Adjustment[];
}

/** One appearance of a theme, as custom properties, every text colour made to read. */
/**
 * `extra`: what a theme's design lays under text (themeDesign.ts designSurfaces): its cards, under
 * every text, the red and the accent's text; and its rows' hover, press and selection, its
 * segmented tracks and caps, under the three text colours. Text is moved to read on them too.
 */
export function resolve(colours: Colours, scheme: Scheme, extra: Laid = NONE): Resolved {
  const runs = runsOf(colours, scheme);
  const d = DEFAULTS[runs];
  const adjusted: Adjustment[] = [];
  const out: Resolved = { surfaces: {}, text: {}, firm: {}, accent: {}, accentMore: {}, adjusted };
  const bg = rgb(colours.background ?? d.background);
  const sheet = rgb(colours.sheet ?? d.sheet);
  // A theme that sets its window but no field: its fields take its sheet, not Skykeep's field,
  // which belongs to Skykeep's window and would be checked (and drawn) against the wrong one.
  const surfacesSet = Boolean(colours.background || colours.sheet || colours.field || colours.sidebar);
  const fieldHex = colours.field ?? (surfacesSet ? (colours.sheet ?? colours.background ?? d.field) : d.field);
  const field = rgb(fieldHex);
  const way = towards(bg);
  const extraSet = extra.cards.length + extra.rows.length + extra.controls.length > 0;

  if (colours.background) out.surfaces["--bg"] = colours.background;
  if (colours.sheet) out.surfaces["--sheet"] = colours.sheet;
  if (surfacesSet) out.surfaces["--field"] = fieldHex;
  // The sidebars' own colour (every app's, Settings' and Home's tiles), drawn as their glass is;
  // left out, it is the glass worked out below from the window and the sheet.
  const sidebar = colours.sidebar ? rgb(colours.sidebar) : null;
  if (sidebar) out.surfaces["--plate-rgb"] = triple(sidebar);
  if (colours.background || colours.sheet) {
    // The glass, from the same surfaces, as tokens.css tints Skykeep's own.
    if (runs === "light") {
      const veil = mix(bg, sheet, 0.5);
      out.surfaces["--veil-rgb"] = triple(veil);
      out.surfaces["--veil-sheer-rgb"] = triple(sheet);
      out.surfaces["--veil"] = `rgb(${triple(veil)} / 0.58)`;
    } else {
      const text = rgb(colours.text ?? d.text);
      const veil = mix(sheet, text, 0.02);
      out.surfaces["--veil-rgb"] = triple(veil);
      out.surfaces["--veil-sheer-rgb"] = triple(mix(bg, sheet, 0.5));
      out.surfaces["--veil"] = `rgb(${triple(veil)} / 0.56)`;
    }
  }

  // A colour moved until it reads against everything it is drawn on: the way the window asks
  // (darker on a light one); where no shade that way reads, the other way, and where neither
  // does (a mid grey window), the shade that reads best.
  const readable = (start: Rgb, against: Rgb[], needed: number) => {
    const least = (c: Rgb) => Math.min(...against.map((bg) => contrast(c, bg)));
    const first = readableAgainst(start, against, needed, way);
    const other = readableAgainst(start, against, needed, way === "darker" ? "lighter" : "darker");
    return least(first) >= needed || least(first) >= least(other) ? first : other;
  };
  // Each text colour, against everything it is drawn on, read or moved until it reads.
  const check = (key: string, token: string, given: string | undefined, fallback: string, against: Rgb[], needed: number) => {
    if (!given && !surfacesSet && !extraSet) return;
    const start = rgb(given ?? fallback);
    const hex = rgbHex(readable(start, against, needed));
    if (hex !== rgbHex(start)) adjusted.push({ key: `${scheme}.${key}`, from: rgbHex(start), to: hex, needed });
    if (given || hex !== rgbHex(start)) out.text[token] = hex;
  };
  const on = (...c: Rgb[]) => (sidebar ? [...c, sidebar] : c);
  const lay = [...extra.cards, ...extra.rows];
  check("text", "--text", colours.text, d.text, [...on(bg, sheet, field), ...lay, ...extra.controls], textNeed(colours));
  check("secondaryText", "--text-2", colours.secondaryText, d.secondaryText, [...on(bg, sheet), ...lay], 4.5);
  check("tertiaryText", "--text-3", colours.tertiaryText, d.tertiaryText, [...on(bg, sheet), ...lay], 4.5);
  check("danger", "--danger", colours.danger, d.danger, [bg, sheet, ...extra.cards], 4.5);
  if (colours.separator) out.text["--separator"] = colours.separator;
  // Increase Contrast keeps its own firmer secondary text and edges; the main text and the red
  // stay the theme's (each already checked against the theme's own window, which Increase
  // Contrast's red, tuned for Skykeep's, never was), the text at 7:1 there, on the surfaces
  // alone (no design fill is drawn under Increase Contrast).
  if (out.text["--text"]) out.firm["--text"] = rgbHex(readable(rgb(out.text["--text"]), on(bg, sheet, field), 7));
  if (out.text["--danger"]) out.firm["--danger"] = out.text["--danger"];

  const shades = (seed: string, more: boolean) => {
    // Under Increase Contrast no design fill is drawn, so its shades read on the surfaces alone.
    const s = accentShades(rgb(seed), scheme, { more, surfaces: more ? on(bg, sheet) : [...on(bg, sheet), ...extra.cards] });
    return {
      "--accent": s.accent,
      "--accent-strong": s.strong,
      "--accent-deep": s.deep,
      "--accent-fill": s.deep,
      "--on-accent": s.on,
      "--on-accent-2": s.on2,
    };
  };
  for (const [part, key] of [["all", "accent"], ["notes", "notes"], ["calendar", "calendar"]] as const) {
    const seed = colours[key];
    if (!seed) continue;
    out.accent[part] = shades(seed, false);
    // Not said as an adjustment: an accent always has a deeper shade for text, Skykeep's own too.
    out.accentMore[part] = shades(seed, true);
  }
  return out;
}

/**
 * The least of the window's own colour a frosted window can keep and still have every text
 * colour read: text over the tint laid on whatever is behind, a wallpaper of any colour. A
 * colour composited at alpha a over a backdrop lies, channel by channel, between the tint over
 * black and the tint over white, and contrast falls as the backdrop nears the text's own
 * lightness, so if every role reads over both, it reads over anything. Found by halving,
 * blended in encoded sRGB as CSS and compositors blend.
 */
export function frostFloor(bgHex: string, roles: [string, number][]): number {
  return layerFloor(bgHex, [[0, 0, 0], [255, 255, 255]], roles);
}

/**
 * The same least, for a see-through layer laid on something already see-through: a frosted
 * window's sidebar on the window's own tint. What is under it lies, channel by channel, between
 * `under`'s two ends (the window's tint over black and over white), so the layer is read over
 * both, as frostFloor reads the window over black and white.
 */
export function layerFloor(layerHex: string, under: [Rgb, Rgb], roles: [string, number][]): number {
  const layer = hexRgb(layerHex);
  const over = (a: number, back: Rgb): Rgb => layer.map((c, i) => a * c + (1 - a) * back[i]) as unknown as Rgb;
  const reads = (a: number) =>
    under.every((back) => roles.every(([text, need]) => contrast(hexRgb(text), over(a, back)) >= need));
  if (reads(0)) return 0;
  if (!reads(1)) return 1;
  let lo = 0;
  let hi = 1;
  for (let i = 0; i < 24; i++) {
    const mid = (lo + hi) / 2;
    if (reads(mid)) hi = mid;
    else lo = mid;
  }
  return Math.ceil(hi * 1000) / 1000;
}

/** The root marks that say an appearance's window runs the other way (themeSheet): `data-ground-dark="light"`. */
export const GROUND_ATTRS = { light: "groundLight", dark: "groundDark" } as const;

const block = (selector: string, vars: Record<string, string> | undefined) => {
  if (!vars || Object.keys(vars).length === 0) return "";
  return `${selector} { ${Object.entries(vars).map(([k, v]) => `${k}: ${v};`).join(" ")} }\n`;
};

const DEFAULT_UI = 'Inter, "Inter Variable", "Adwaita Sans", system-ui, "Segoe UI Variable", "Segoe UI", Roboto, sans-serif';
const DEFAULT_MONO = 'ui-monospace, "JetBrains Mono", "Cascadia Mono", monospace';

/**
 * A theme as one stylesheet: weighty enough to win over tokens.css, yet below the desktop's
 * accent (look.ts) when that is chosen, below Pure Black's surfaces in Dark, and below
 * Increase Contrast's firmer secondary text and edges.
 */
export function themeSheet(theme: Theme): { css: string; adjusted: Adjustment[]; attrs: Record<string, string> } {
  let css = "";
  const adjusted: Adjustment[] = [];
  const fonts: Record<string, string> = {};
  if (theme.fonts.ui) fonts["--font-ui"] = `"${theme.fonts.ui}", ${DEFAULT_UI}`;
  if (theme.fonts.mono) fonts["--font-mono"] = `"${theme.fonts.mono}", ${DEFAULT_MONO}`;
  css += block(":root:root:root", fonts);
  const others = ':not([data-app="notes"]):not([data-app="calendar"])';
  // What the design lays under text, so text is moved to read on it as on the window (resolve).
  // The fills are laid in the text colour itself, so once text is moved they are worked out
  // again from it, and the text checked on those too, until the text stops moving (a pass or
  // two; text only ever moves away from the window, so it settles).
  const none = NONE;
  const laid = (scheme: Scheme) => {
    if (!theme.design) return none;
    let all: Laid = none;
    let was = "";
    for (let pass = 0; pass < 4; pass++) {
      const g = ground(theme, scheme, all);
      const now = [g.text, g.text2, g.text3, g.danger, g.accentText].map((c) => rgbHex(c)).join();
      if (now === was) break;
      was = now;
      const more = designSurfaces(theme.design, g);
      all = { cards: [...all.cards, ...more.cards], rows: [...all.rows, ...more.rows], controls: [...all.controls, ...more.controls] };
    }
    return all;
  };
  const extras = { light: laid("light"), dark: laid("dark") };
  for (const scheme of ["light", "dark"] as const) {
    const extra = extras[scheme];
    const colours = theme[scheme] ?? (extra.cards.length + extra.rows.length + extra.controls.length ? {} : null);
    if (!colours) continue;
    const r = resolve(colours, scheme, extra);
    adjusted.push(...r.adjusted);
    const at = `:root:root:root[data-scheme="${scheme}"]`;
    css += block(scheme === "dark" ? `${at}:not([data-black])` : at, r.surfaces);
    css += block(`${at}:not([data-contrast="more"])`, r.text);
    css += block(`${at}[data-contrast="more"]`, r.firm);
    css += block(`${at}${others}:not([data-contrast="more"])`, r.accent.all);
    css += block(`${at}${others}[data-contrast="more"]`, r.accentMore.all);
    for (const app of ["notes", "calendar"] as const) {
      css += block(`${at}[data-app="${app}"]:not([data-contrast="more"])`, r.accent[app]);
      css += block(`${at}[data-app="${app}"][data-contrast="more"]`, r.accentMore[app]);
    }
  }
  // Frosted: the window's own colour at the theme's tint, or where it sets none at the floor at
  // which its text reads over any backdrop. Only where the window was made see-through and nothing
  // asks for solid (lib/frost.ts marks the root data-frost); Pure Black and Increase Contrast
  // keep their solid window.
  //
  // What sits on the window goes see-through with it, each from the theme's own colours:
  //   --plate  the glass cards on the window (every sidebar, Settings' own, Home's tiles): the
  //            theme's `sidebar`, or else the glass colour worked out from the sheet (resolve's
  //            --veil-rgb), at PLATE, so the
  //            desktop still shows through it, raised to what reads over the window's tint;
  //   --cover  what hides something under it and should look like the window (a reminder's
  //            line where the line for now runs through it): the window's colour at the floor,
  //            at which text reads over anything under it;
  //   --scrim  what a header lays over content scrolling under it (Photos' header): the window's
  //            colour at SCRIM, or the floor where that is more, so a heading passing under the
  //            title is gone rather than a ghost of words behind words. Laid only while content
  //            is under it (photos.css); Contacts' letters scroll with the names (app.css).
  //   --separator  the theme's lines, where it gave them solid, as the same step from the window
  //            in its text colour, see-through: a solid grey drawn for a black window is a black
  //            line across every list over a see-through one (Kestrel's #2e2e2e ruled Drive, Notes
  //            and Calendar's hours in black over the wallpaper). On its own window it is the
  //            same grey as before.
  for (const scheme of ["light", "dark"] as const) {
    const f = frostOf(theme, scheme);
    if (!f) continue;
    const rgba = (c: readonly number[], a: number) => `rgba(${c.map((v) => Math.round(v)).join(", ")}, ${a.toFixed(3)})`;
    const colours = theme[scheme] ?? {};
    const line = colours.separator && HEX.test(colours.separator)
      ? seeThroughLine(rgb(colours.separator), f.own, rgb(resolve(colours, scheme).text["--text"] ?? colours.text ?? DEFAULTS[runsOf(colours, scheme)].text))
      : null;
    css += block(
      `:root:root:root[data-scheme="${scheme}"][data-frost]:not([data-black]):not([data-contrast="more"])`,
      {
        "--window-tint": rgba(f.own, f.alpha), "--plate": rgba(f.glass, f.plate), "--cover": rgba(f.own, f.floor), "--scrim": rgba(f.own, Math.max(SCRIM, f.floor)),
        ...(line ? { "--separator": rgba(line.ink, line.alpha) } : {}),
      },
    );
  }
  // The design (themeDesign.ts): shapes on the root for every appearance; fills per appearance,
  // each eased until the theme's text reads on it, and left to Increase Contrast's own firmer
  // fills there; the switch per app, as the accent is.
  const attrs: Record<string, string> = {};
  // Which way each appearance's window really runs, said on the root where it isn't the way its
  // name says: a theme's "dark" can be light (pywal's light mode writes there). What Skykeep
  // draws for a light or a dark window (data-ground, look.ts) is read from this, never the name.
  for (const scheme of ["light", "dark"] as const) {
    const runs = runsOf(theme[scheme], scheme);
    if (runs !== scheme) attrs[GROUND_ATTRS[scheme]] = runs;
  }
  if (theme.design) {
    const d = designSheet(theme.design, { light: ground(theme, "light", extras.light), dark: ground(theme, "dark", extras.dark) });
    adjusted.push(...d.adjusted);
    Object.assign(attrs, d.attrs);
    css += block(":root:root:root", d.all);
    for (const scheme of ["light", "dark"] as const) {
      const at = `:root:root:root[data-scheme="${scheme}"]`;
      const plain = { ...d.scheme[scheme].plain };
      // A flush sidebar is the window itself, or the theme's own sidebar colour where it sets one.
      // A sidebar colour that is the window's own adds nothing: laid on the frosted window, it
      // was a second coat, a darker band where the theme asked for none.
      const own = theme[scheme]?.sidebar;
      if (theme.design.sidebar === "flush" && own && own !== (theme[scheme]?.background ?? DEFAULTS[scheme].background)) plain["--side-flush"] = "var(--plate)";
      css += block(`${at}:not([data-contrast="more"])`, plain);
      css += block(`${at}${others}`, d.scheme[scheme].parts.all);
      for (const app of ["notes", "calendar"] as const) css += block(`${at}[data-app="${app}"]`, d.scheme[scheme].parts[app]);
    }
  }
  return { css, adjusted, attrs };
}

interface Frost {
  own: Rgb;
  /** The theme set the tint itself: its desktop, which blurs and tones what is behind, answers
   * for what shows through, so the theme's colours are read as they are drawn there. */
  asked: boolean;
  /** How much of the window's colour is kept, and the least at which text reads. */
  alpha: number;
  floor: number;
  /** The sidebars' glass colour, and how much of it they keep over the window. */
  glass: Rgb;
  plate: number;
}

/**
 * A solid line colour as the text colour laid see-through on the window: the alpha at which the
 * text over the window comes nearest the line (least squares over the three channels), kept
 * between a line that still shows and one that is not yet a rule.
 */
export function seeThroughLine(line: Rgb, window: Rgb, ink: Rgb): { ink: Rgb; alpha: number } {
  let num = 0;
  let den = 0;
  for (let i = 0; i < 3; i++) {
    const d = ink[i] - window[i];
    num += (line[i] - window[i]) * d;
    den += d * d;
  }
  const alpha = den === 0 ? 0.12 : Math.min(0.4, Math.max(0.06, num / den));
  return { ink, alpha };
}

/** A frosted window's tint and its glass, for one appearance; null when the window is solid. */
function frostOf(theme: Theme, scheme: Scheme): Frost | null {
  if (theme.window?.material !== "frosted") return null;
  // A theme leaves an appearance it has no colours for as Skykeep's own, frost included: a
  // dark-only theme made Light see-through in Skykeep's light colours.
  const colours = theme[scheme];
  if (!colours) return null;
  const r = resolve(colours, scheme);
  const runs = runsOf(colours, scheme);
  const d = DEFAULTS[runs];
  const bg = colours.background ?? d.background;
  const text = (token: string, fallback: string) => r.text[token] ?? fallback;
  const accent = r.accent.all?.["--accent-strong"];
  const roles: [string, number][] = [
    [text("--text", d.text), textNeed(colours)],
    [text("--text-2", d.secondaryText), 4.5],
    [text("--text-3", d.tertiaryText), 4.5],
    [text("--danger", d.danger), 4.5],
    ...(accent ? ([[accent, 4.5]] as [string, number][]) : []),
  ];
  const floor = frostFloor(bg, roles);
  // A tint the theme sets is the glass the desktop asked for, kept exactly as the desktop's own
  // windows keep it (Kestrel's bar, kitty, Zed): raised to the floor, the window came out far
  // darker than everything beside it. A theme without one gets the floor, where text reads over
  // any backdrop.
  const asked = theme.window.tint;
  const alpha = Math.min(1, Math.max(0, asked ?? floor));
  const own = hexRgb(bg);
  const under: [Rgb, Rgb] = [
    own.map((c) => alpha * c) as unknown as Rgb,
    own.map((c) => alpha * c + (1 - alpha) * 255) as unknown as Rgb,
  ];
  const glass = ((r.surfaces["--plate-rgb"] ?? r.surfaces["--veil-rgb"])?.split(" ").map(Number) ?? VEIL[runs]) as unknown as Rgb;
  const plate = asked === undefined ? Math.max(PLATE, layerFloor(rgbHex(glass), under, roles)) : PLATE;
  return { own, alpha, floor, glass, plate, asked: asked !== undefined };
}

/** One appearance as the design's checks see it: every surface a fill can sit on, every text role. */
function ground(theme: Theme, scheme: Scheme, extra?: Laid): Ground {
  const colours = theme[scheme] ?? {};
  const r = resolve(colours, scheme, extra);
  const runs = runsOf(colours, scheme);
  const d = DEFAULTS[runs];
  const bg = rgb(colours.background ?? d.background);
  const sheet = rgb(colours.sheet ?? d.sheet);
  const f = frostOf(theme, scheme);
  // A frosted window whose theme set no tint is read at its worst, its tint over black and over
  // white. One whose theme set it is read as the theme's own window colour: the desktop that
  // wrote the theme blurs and tones what is behind (Kestrel, KDE, Hyprland), as it does for its
  // own bar and every other app. Read over white, nothing passed, and every text colour came out
  // white and every hover, press and selection fill 0%: no selection could be seen.
  const window: Rgb[] = f && !f.asked ? [mix([0, 0, 0], f.own, f.alpha), mix([255, 255, 255], f.own, f.alpha)] : [bg];
  const glass = f?.glass ?? ((r.surfaces["--plate-rgb"] ?? r.surfaces["--veil-rgb"])?.split(" ").map(Number) ?? VEIL[runs]) as unknown as Rgb;
  // The glass as drawn: frosted at its plate over the window's tint, solid at 0.96 (--plate).
  const onWindow = (c: Rgb) => (f ? window.map((w) => mix(w, c, f.plate)) : [mix(bg, c, 0.96)]);
  const sidebar = colours.sidebar ? rgb(colours.sidebar) : null;
  const seed = (key: "accent" | "notes" | "calendar", own: string) => colours[key] ?? own;
  return {
    scheme,
    window,
    sheet,
    sidebarInset: onWindow(glass),
    sidebarFlush: sidebar ? onWindow(sidebar) : window,
    text: rgb(r.text["--text"] ?? colours.text ?? d.text),
    textNeed: textNeed(colours),
    text2: rgb(r.text["--text-2"] ?? colours.secondaryText ?? d.secondaryText),
    text3: rgb(r.text["--text-3"] ?? colours.tertiaryText ?? d.tertiaryText),
    danger: rgb(r.text["--danger"] ?? colours.danger ?? d.danger),
    accentText: rgb(r.accent.all?.["--accent-strong"] ?? OWN_ACCENT_TEXT[runs]),
    seeds: { all: seed("accent", OWN_SEEDS[runs].all), notes: seed("notes", OWN_SEEDS[runs].notes), calendar: seed("calendar", OWN_SEEDS[runs].calendar) },
    surfaces: sidebar ? [bg, sheet, sidebar] : [bg, sheet],
  };
}


/** Whether a theme asks for a frosted window. */
export const wantsFrost = (theme: Theme | null | undefined) => theme?.window?.material === "frosted";

// ---- The chosen theme, kept and drawn in every window.

export const storedThemeFile = (): string | null => {
  try {
    return window.localStorage.getItem(KEY);
  } catch {
    return null;
  }
};

export interface Found {
  file: string;
  parsed: Parsed;
  /** The last version of this file that could be read and drawn. A file caught half-saved
   *  (an editor truncates, then writes) keeps showing this rather than flashing back to
   *  Skykeep's look; Settings still says what is wrong with the file as it is now. */
  drawn: Theme | null;
}

/** The chosen theme's stylesheet as last drawn, kept so the next window draws it before its
 *  first paint, before the folder has been read (a round trip that races the window being
 *  shown, so every window opened in Skykeep's colours, then turned). */
const CACHE = "skykeep.themeCss";

/**
 * The theme the chosen file last drew, as every window keeps it (CACHE, `theme`): the last
 * good version for a window that has never read the file whole. One opened while the file is
 * caught half-saved, or while it can't be read, drew Skykeep's look and dropped the stylesheet
 * the next window starts from; it now draws what the others do. Read back through the parser,
 * so what is kept can never be more than a file could say.
 */
function keptTheme(file: string): Theme | null {
  try {
    const cached = JSON.parse(window.localStorage.getItem(CACHE) ?? "null");
    if (!cached || cached.file !== file || !cached.theme || typeof cached.theme !== "object") return null;
    return parseTheme(file, JSON.stringify(cached.theme)).theme;
  } catch {
    return null;
  }
}

/**
 * Any value from a file, as a few characters for a note. `String()` runs an object's own
 * `toString`, which a file can make anything (`{ "toString": 0 }` throws), so a file's objects
 * are named by kind, never asked to describe themselves.
 */
function shownValue(v: unknown): string {
  if (v === null || ["string", "number", "boolean"].includes(typeof v)) return String(v).slice(0, 40);
  return Array.isArray(v) ? "a list" : "an object";
}

let found: Found[] = [];
const heard = new Set<() => void>();
export const themesFound = (): Found[] => found;
export function onThemes(fn: () => void): () => void {
  heard.add(fn);
  return () => heard.delete(fn);
}

/** The chosen theme drawn, or Skykeep's own look when none is chosen or it can't be read. */
export function applyThemeFile() {
  let sheet = document.getElementById("sk-theme") as HTMLStyleElement | null;
  if (!sheet) {
    sheet = document.createElement("style");
    sheet.id = "sk-theme";
    // Before the accent's sheet (look.ts), so the desktop's accent, when chosen, wins.
    const accent = document.getElementById("sk-accent");
    if (accent) document.head.insertBefore(sheet, accent);
    else document.head.appendChild(sheet);
  }
  const chosen = storedThemeFile();
  let css = "";
  let attrs: Record<string, string> = {};
  if (chosen && !everRead) {
    // Not read yet this run: what this theme drew last time, if it is the one still chosen.
    try {
      const cached = JSON.parse(window.localStorage.getItem(CACHE) ?? "null");
      if (cached && cached.file === chosen && typeof cached.css === "string") {
        css = cached.css;
        if (cached.attrs && typeof cached.attrs === "object") attrs = cached.attrs;
      }
    } catch {
      /* drawn when the folder is read */
    }
  } else if (chosen) {
    const theme = found.find((f) => f.file === chosen)?.drawn ?? null;
    if (theme) ({ css, attrs } = themeSheet(theme));
    try {
      // The theme itself too, without its file name (the key says it): the last good version
      // for a window that opens while the file can't be read (keptTheme).
      const kept = theme ? (({ file: _, ...rest }) => rest)(theme) : null;
      if (css || Object.keys(attrs).length) window.localStorage.setItem(CACHE, JSON.stringify({ file: chosen, css, attrs, theme: kept }));
      else window.localStorage.removeItem(CACHE);
    } catch {
      /* drawn without the head start next time */
    }
  }
  const root = document.documentElement;
  // The design's marks on the root (themeDesign.ts) and which way its windows run: each one the
  // theme doesn't set is removed, so Skykeep's own shape comes back whole.
  for (const name of [...DESIGN_ATTRS, ...Object.values(GROUND_ATTRS)]) {
    const v = attrs[name];
    if (typeof v === "string" && v) root.dataset[name] = v;
    else delete root.dataset[name];
  }
  const drawn = css || Object.keys(attrs).length ? (chosen ?? "") : "";
  if (sheet.textContent === css && (root.dataset.themeFile ?? "") === drawn) return;
  sheet.textContent = css;
  // The window's own colour (tint.ts) follows the page's: told whenever the sheet changes,
  // an edit to the theme in use included.
  root.dataset.themeFile = drawn;
  root.dataset.themeRev = String(Number(root.dataset.themeRev ?? "0") + 1);
}
let everRead = false;
/** Whether the themes folder has been read at least once in this window. */
export const themesRead = () => everRead;

export function chooseThemeFile(file: string | null) {
  try {
    if (file) window.localStorage.setItem(KEY, file);
    else window.localStorage.removeItem(KEY);
  } catch {
    // Applies for now.
  }
  applyThemeFile();
  // Everything that follows the theme hears at once (the accent, frosted), not only when the
  // folder is next read.
  for (const fn of heard) fn();
  paceThemes();
}

let reading: Promise<void> | null = null;
let lastStamp: string | null = null;
/**
 * The themes folder read again, but only when it changed: its stamp (each file's name, size
 * and time written, one directory listing) is asked first, and the files' text only when that
 * differs from the last. `force` reads regardless.
 */
export function readThemes(force = false): Promise<void> {
  reading ??= import("@tauri-apps/api/core")
    .then(async ({ invoke }) => {
      const stamp = await invoke<string>("themes_stamp");
      if (!force && stamp === lastStamp) return;
      const files = (await invoke<{ file: string; text: string }[]>("themes_read")) ?? [];
      const before = new Map(found.map((f) => [f.file, f.drawn]));
      // Each file on its own: one a parser can't take is that file's error, never the end of
      // every theme for the rest of the run.
      found = files.map((f) => {
        let parsed: Parsed;
        try {
          parsed = parseTheme(f.file, f.text);
        } catch {
          parsed = { theme: null, error: { code: "notObject" }, warnings: [] };
        }
        return { file: f.file, parsed, drawn: parsed.theme ?? before.get(f.file) ?? keptTheme(f.file) };
      });
      // Only once read in full: a read cut short is tried again at the next look.
      lastStamp = stamp;
      everRead = true;
      applyThemeFile();
      for (const fn of heard) fn();
    })
    .catch(() => {})
    .finally(() => {
      reading = null;
    });
  return reading;
}

/** Whether this window is on screen: a hidden window (an app put away) asks nothing. */
const seen = () => document.visibilityState !== "hidden";

let watchers = 0;
/** Whether this window needs the folder: a theme is chosen, or Settings lists them. */
const wanted = () => watchers > 0 || storedThemeFile() !== null;

/** The folder read while asked (Settings open), so a theme being made shows as it is saved. */
export function watchThemes(): () => void {
  watchers++;
  void readThemes(true);
  paceThemes();
  return () => {
    watchers--;
    paceThemes();
  };
}

/**
 * Every window: the theme drawn at start, read again whenever the app says the themes folder
 * changed (themes.rs watches it for every window: a theme being edited shows as it is saved),
 * and a choice made in another window followed. Nothing is asked on a timer: a window that
 * needs no theme, is put away, or sees no change does no work at all.
 */
export function followThemeFiles() {
  // Only where the app's word can't be heard (outside the app), the folder is asked every two
  // seconds while it is needed, as before the app watched it.
  let timer: number | undefined;
  let heardFromApp = false;
  const pace = () => {
    const poll = !heardFromApp && wanted();
    if (poll && timer === undefined) {
      timer = window.setInterval(() => {
        if (seen()) void readThemes();
      }, 2000);
    } else if (!poll && timer !== undefined) {
      window.clearInterval(timer);
      timer = undefined;
    }
  };
  paceThemes = pace;
  void import("@tauri-apps/api/event")
    .then(({ listen }) =>
      listen(CHANGED, () => {
        // Put away, it catches up when shown (below); the stamp says whether anything is new.
        if (wanted() && seen()) void readThemes();
      }),
    )
    .then(
      () => {
        heardFromApp = true;
        pace();
      },
      () => pace(),
    );
  if (storedThemeFile() !== null) void readThemes(true);
  // Shown again after being put away: caught up at once, if the folder changed meanwhile.
  document.addEventListener("visibilitychange", () => {
    if (seen() && wanted()) void readThemes();
  });
  window.addEventListener("storage", (e) => {
    if (e.key === KEY || e.key === null) {
      applyThemeFile();
      pace();
      if (storedThemeFile() !== null) void readThemes(true);
    }
  });
}
let paceThemes = () => {};

/** The theme a file draws, its last good version while it is caught half-saved. */
export const themeDrawn = (file: string): Theme | null => found.find((f) => f.file === file)?.drawn ?? null;

/** Whether a colour reads on another, for Settings' notes on a theme. */
export const ratio = (a: string, b: string) => contrast(hexRgb(a), hexRgb(b));
