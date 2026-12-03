/**
 * A theme's design: the shape of Skykeep's shared parts and how their states are drawn, as a
 * desktop or a tool writes it (Kestrel, GNOME/libadwaita, KDE Breeze, COSMIC, a Matugen or pywal
 * template). Only data: a few named numbers and choices, each checked against its range, never
 * CSS, so a theme can't reach past the parts listed here or break with an update. Skykeep's own
 * components already draw through the custom properties and root marks this writes
 * (tokens.css), so what a theme leaves out is Skykeep's own, to the pixel.
 *
 * Every fill a design key makes (a card, a row's hover, press and selection, a segmented
 * control's track and chosen segment) is laid in the theme's own ink over what it sits on, and
 * is eased down to the most at which every text on it still reads (text 7:1, secondary and
 * tertiary text, the red and accent text 4.5:1): the same promise the colours keep.
 */
import { accentShades, contrast, hexRgb, type Rgb, type Scheme } from "./palette.ts";

/** A number a theme can give, its range, and Skykeep's own. */
interface Range {
  min: number;
  max: number;
  /** Skykeep's own value, as tokens.css draws it. */
  own: number;
  /** Whole numbers only (pixels, weights). */
  whole?: boolean;
}

/** Every design key, its range or its choices, and Skykeep's own (docs/theming.md, theme.schema.json). */
export const DESIGN = {
  radius: {
    window: { min: 0, max: 28, own: 12, whole: true },
    card: { min: 0, max: 24, own: 10, whole: true },
    row: { min: 0, max: 14, own: 7, whole: true },
    control: { min: 0, max: 14, own: 7, whole: true },
  },
  pill: { own: true },
  sidebar: { of: ["inset", "flush"], own: "inset" },
  cards: {
    style: { of: ["outlined", "filled"], own: "outlined" },
    fill: { min: 0, max: 0.2, own: 0.04 },
  },
  states: {
    hover: { min: 0, max: 0.3, own: 0.06 },
    press: { min: 0, max: 0.3, own: 0.12 },
    selected: { min: 0, max: 0.3, own: 0.11 },
    selection: { of: ["neutral", "accent"], own: "neutral" },
  },
  segmented: {
    chosen: { of: ["raised", "sunken"], own: "raised" },
    track: { min: 0, max: 0.3, own: 0.07 },
    cap: { min: 0, max: 0.3, own: 0.11 },
  },
  switchKnob: { of: ["light", "on-accent"], own: "light" },
  type: {
    title: { min: 15, max: 28, own: 22, whole: true },
    titleWeight: { min: 400, max: 800, own: 700, whole: true },
    rowWeight: { min: 400, max: 700, own: 400, whole: true },
  },
  headings: { of: ["heading", "label"], own: "heading" },
} as const;

export interface Design {
  radius?: { window?: number; card?: number; row?: number; control?: number };
  pill?: boolean;
  sidebar?: "inset" | "flush";
  cards?: { style?: "outlined" | "filled"; fill?: number | "sheet" };
  states?: { hover?: number; press?: number; selected?: number; selection?: "neutral" | "accent" };
  segmented?: { chosen?: "raised" | "sunken"; track?: number; cap?: number };
  switchKnob?: "light" | "on-accent";
  type?: { title?: number; titleWeight?: number; rowWeight?: number };
  headings?: "heading" | "label";
}

export interface DesignNote {
  code: "designUnknown" | "designValue";
  params: Record<string, string>;
}

const isObj = (v: unknown): v is Record<string, unknown> => Boolean(v) && typeof v === "object" && !Array.isArray(v);
const isRange = (s: unknown): s is Range => isObj(s) && typeof s.min === "number";
const isChoice = (s: unknown): s is { of: readonly string[]; own: string } => isObj(s) && Array.isArray(s.of);
const shown = (v: unknown) => (typeof v === "string" ? v : JSON.stringify(v) ?? String(v)).slice(0, 40);

/**
 * A theme's `design`, checked: each key Skykeep has and a value of the right kind is kept (a
 * number as given; it is brought into its range when drawn, and that is said); an unknown key
 * or a value of the wrong kind is left out and said. Returns null when nothing in it is usable.
 */
export function parseDesign(raw: unknown, notes: DesignNote[]): Design | null {
  if (!isObj(raw)) {
    notes.push({ code: "designValue", params: { key: "design", value: shown(raw) } });
    return null;
  }
  const out: Record<string, unknown> = {};
  const one = (key: string, spec: unknown, v: unknown): unknown => {
    if (key === "cards.fill" && v === "sheet") return v;
    if (key === "pill") return typeof v === "boolean" ? v : undefined;
    if (isRange(spec)) return typeof v === "number" && Number.isFinite(v) ? v : undefined;
    if (isChoice(spec)) return typeof v === "string" && spec.of.includes(v) ? v : undefined;
    return undefined;
  };
  for (const [k, v] of Object.entries(raw)) {
    const spec = (DESIGN as Record<string, unknown>)[k];
    if (spec === undefined) {
      notes.push({ code: "designUnknown", params: { key: `design.${k}`.slice(0, 60) } });
      continue;
    }
    const leaf = k === "pill" || isChoice(spec);
    if (leaf) {
      const got = one(k, spec, v);
      if (got === undefined) notes.push({ code: "designValue", params: { key: `design.${k}`, value: shown(v) } });
      else out[k] = got;
      continue;
    }
    if (!isObj(v)) {
      notes.push({ code: "designValue", params: { key: `design.${k}`, value: shown(v) } });
      continue;
    }
    const group: Record<string, unknown> = {};
    for (const [k2, v2] of Object.entries(v)) {
      const spec2 = (spec as Record<string, unknown>)[k2];
      if (spec2 === undefined) {
        notes.push({ code: "designUnknown", params: { key: `design.${k}.${k2}`.slice(0, 60) } });
        continue;
      }
      const got = one(`${k}.${k2}`, spec2, v2);
      if (got === undefined) notes.push({ code: "designValue", params: { key: `design.${k}.${k2}`, value: shown(v2) } });
      else group[k2] = got;
    }
    if (Object.keys(group).length > 0) out[k] = group;
  }
  return Object.keys(out).length > 0 ? (out as Design) : null;
}

/** A design value moved: brought into its range, or eased so text on it reads. */
export interface DesignAdjustment {
  key: string;
  from: string;
  to: string;
  needed: number;
  kind: "design";
}

const mix = (a: Rgb, b: Rgb, t: number): Rgb => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
const pct = (a: number) => `${Math.round(a * 1000) / 10}%`;
const ink = (a: number) => `color-mix(in srgb, var(--text) ${pct(a)}, transparent)`;
const px = (n: number) => `${n}px`;

/**
 * The most ink, up to `wanted`, laid over every one of `bases` at which every role still reads.
 * In steps of half a percent, from what was asked downwards: contrast falls as ink is added, so
 * the first that reads is the most.
 */
export function inkCeiling(wanted: number, inkRgb: Rgb, bases: Rgb[], roles: [Rgb, number][]): number {
  const reads = (a: number) => bases.every((b) => roles.every(([t, need]) => contrast(t, mix(b, inkRgb, a)) >= need));
  let a = wanted;
  while (a > 0 && !reads(a)) a = Math.max(0, Math.round((a - 0.005) * 1000) / 1000);
  return a;
}

/** What one appearance looks like, for the design's checks: the surfaces and every text role. */
export interface Ground {
  scheme: Scheme;
  /** The window, or a frosted window's tint over black and over white. */
  window: Rgb[];
  sheet: Rgb;
  /** Each sidebar: inset, its glass laid on the window; flush, the window or the theme's sidebar colour. */
  sidebarInset: Rgb[];
  sidebarFlush: Rgb[];
  text: Rgb;
  /** What the text must reach on a fill (themes.ts textNeed). */
  textNeed: number;
  text2: Rgb;
  text3: Rgb;
  danger: Rgb;
  accentText: Rgb;
  /** Each app part's accent seed (every app, Notes, Calendar), the theme's or Skykeep's. */
  seeds: { all: string; notes: string; calendar: string };
  surfaces: Rgb[];
}

export interface DesignSheet {
  /** Custom properties for every appearance, on the root. */
  all: Record<string, string>;
  /** Per appearance: what Increase Contrast keeps as its own (fills), and what it doesn't. */
  scheme: Record<Scheme, { plain: Record<string, string>; parts: Record<"all" | "notes" | "calendar", Record<string, string>> }>;
  /** Marks on the root for the parts a key reshapes (tokens.css, kit.css, app.css). */
  attrs: Record<string, string>;
  adjusted: DesignAdjustment[];
}

/** What a design lays under text, by what is drawn on it (designSurfaces). */
export interface Laid {
  /** Cards: every text, the red and the accent's text. */
  cards: Rgb[];
  /** A row's hover, press and selection: the three text colours. */
  rows: Rgb[];
  /** A segmented control's track and its chosen cap: the words of its segments, the text. */
  controls: Rgb[];
}

/**
 * What a design lays under text, at the strengths asked (in range), for the colour guard
 * (themes.ts resolve) to move text until it reads on them, as it does on the window and a
 * sheet, each under only the text drawn on it (Laid). Only what the theme sets: Skykeep's own
 * fills are left as they are.
 */
export function designSurfaces(d: Design, g: Ground): Laid {
  const inRange = (v: number | undefined, r: Range) => (v === undefined ? undefined : Math.min(r.max, Math.max(r.min, v)));
  const over = (bases: Rgb[], a: number) => bases.map((b) => mix(b, g.text, a));
  let cards: Rgb[] = [];
  if (d.cards?.fill === "sheet") cards = [g.sheet];
  else {
    const f = inRange(typeof d.cards?.fill === "number" ? d.cards.fill : undefined, DESIGN.cards.fill) ?? (d.cards?.style === "filled" ? DESIGN.cards.fill.own : undefined);
    if (f !== undefined) cards = over(g.window, f);
  }
  const rows: Rgb[] = [];
  const sidebars = d.sidebar === "flush" ? g.sidebarFlush : g.sidebarInset;
  for (const k of ["hover", "press", "selected"] as const) {
    const a = inRange(d.states?.[k], DESIGN.states[k]);
    if (a !== undefined) rows.push(...over([...g.window, g.sheet, ...sidebars], a));
  }
  // A segmented control's words are the text: under the secondary and tertiary text, its track
  // and cap moved them for nothing (Kestrel's grey moved to near white).
  const controls: Rgb[] = [];
  const track = inRange(d.segmented?.track, DESIGN.segmented.track);
  const cap = inRange(d.segmented?.cap, DESIGN.segmented.cap);
  if (track !== undefined || cap !== undefined) {
    const tracks = over([...g.window, ...cards], track ?? DESIGN.segmented.track.own);
    controls.push(...tracks);
    if (cap !== undefined) controls.push(...tracks.map((t) => mix(t, g.text, cap)));
  }
  return { cards, rows, controls };
}

/** The root marks a design can set; each one absent is Skykeep's own. */
export const DESIGN_ATTRS = ["sidebar", "cards", "selection", "headings"] as const;

/** A theme's design as custom properties and root marks, every value in range and every text reading. */
export function designSheet(d: Design, grounds: Record<Scheme, Ground>): DesignSheet {
  const adjusted: DesignAdjustment[] = [];
  const out: DesignSheet = {
    all: {},
    scheme: {
      light: { plain: {}, parts: { all: {}, notes: {}, calendar: {} } },
      dark: { plain: {}, parts: { all: {}, notes: {}, calendar: {} } },
    },
    attrs: {},
    adjusted,
  };
  const ranged = (key: string, v: number | undefined, r: Range): number | undefined => {
    if (v === undefined) return undefined;
    let n = Math.min(r.max, Math.max(r.min, v));
    if (r.whole) n = Math.round(n);
    if (n !== v) adjusted.push({ key: `design.${key}`, from: String(v), to: String(n), needed: 0, kind: "design" });
    return n;
  };

  // Shape: every appearance alike.
  const R = DESIGN.radius;
  const win = ranged("radius.window", d.radius?.window, R.window);
  const card = ranged("radius.card", d.radius?.card, R.card);
  const row = ranged("radius.row", d.radius?.row, R.row);
  const control = ranged("radius.control", d.radius?.control, R.control);
  // Sheets and what floats over the window (menus, popovers, toasts) share the window's curve.
  if (win !== undefined) Object.assign(out.all, { "--r-window": px(win), "--r-float": px(win) });
  if (card !== undefined) out.all["--r-plateau"] = px(card);
  if (row !== undefined) out.all["--r-row"] = px(row);
  if (control !== undefined) out.all["--r-field"] = px(control);
  // Not pills: buttons, chips and segments take a control's corner, and what holds them (a
  // toolbar's capsule, a segmented track, 2px round them) that corner plus the gap.
  if (d.pill === false) Object.assign(out.all, { "--r-button": "var(--r-field)", "--r-group": "calc(var(--r-field) + 2px)" });
  if (d.sidebar === "flush") out.attrs.sidebar = "flush";
  if (d.cards?.style === "filled") out.attrs.cards = "filled";
  if (d.states?.selection === "accent") out.attrs.selection = "accent";
  if (d.headings === "label") out.attrs.headings = "label";
  const T = DESIGN.type;
  const title = ranged("type.title", d.type?.title, T.title);
  const titleWeight = ranged("type.titleWeight", d.type?.titleWeight, T.titleWeight);
  const rowWeight = ranged("type.rowWeight", d.type?.rowWeight, T.rowWeight);
  // In rem, as every size is, so a title follows the system's text size as the rest does.
  if (title !== undefined) out.all["--title-size"] = `${title / 16}rem`;
  if (titleWeight !== undefined) out.all["--title-weight"] = String(titleWeight);
  if (rowWeight !== undefined) out.all["--row-weight"] = String(rowWeight);

  // Fills, per appearance: each laid in the ink over what it sits on, eased until text reads.
  const C = DESIGN.cards;
  const S = DESIGN.states;
  const G = DESIGN.segmented;
  const fillAsked = typeof d.cards?.fill === "number" ? ranged("cards.fill", d.cards.fill, C.fill) : undefined;
  const hoverAsked = ranged("states.hover", d.states?.hover, S.hover);
  const pressAsked = ranged("states.press", d.states?.press, S.press);
  const selectedAsked = ranged("states.selected", d.states?.selected, S.selected);
  const trackAsked = ranged("segmented.track", d.segmented?.track, G.track);
  const capAsked = ranged("segmented.cap", d.segmented?.cap, G.cap);
  for (const scheme of ["light", "dark"] as const) {
    const g = grounds[scheme];
    const plain = out.scheme[scheme].plain;
    const t = g.textNeed;
    const all: [Rgb, number][] = [[g.text, t], [g.text2, 4.5], [g.text3, 4.5], [g.danger, 4.5], [g.accentText, 4.5]];
    const rowRoles: [Rgb, number][] = [[g.text, t], [g.text2, 4.5], [g.text3, 4.5]];
    // A quiet button's words: the text, or the red.
    const buttonRoles: [Rgb, number][] = [[g.text, t], [g.danger, 4.5]];
    const eased = (key: string, asked: number, bases: Rgb[], roles: [Rgb, number][]) => {
      const a = inkCeiling(asked, g.text, bases, roles);
      if (a !== asked) adjusted.push({ key: `${scheme}.design.${key}`, from: pct(asked), to: pct(a), needed: Math.min(...roles.map((r) => r[1])), kind: "design" });
      return a;
    };
    // Cards sit on the window: the theme's sheet colour, or the ink over the window.
    let cards: Rgb[];
    if (d.cards?.fill === "sheet") {
      plain["--card-fill"] = "var(--sheet)";
      cards = [g.sheet];
    } else {
      const f = fillAsked ?? (d.cards?.style === "filled" ? C.fill.own : undefined);
      if (f !== undefined) {
        const a = eased("cards.fill", f, g.window, all);
        plain["--card-fill"] = ink(a);
        cards = g.window.map((w) => mix(w, g.text, a));
      } else cards = g.window.map((w) => mix(w, g.text, C.fill.own));
    }
    // A row's hover, press and selection: in a sidebar, or a list on the window or a sheet.
    const sidebars = d.sidebar === "flush" ? g.sidebarFlush : g.sidebarInset;
    const rowsOn = [...g.window, g.sheet, ...sidebars];
    const hover = hoverAsked === undefined ? undefined : eased("states.hover", hoverAsked, rowsOn, rowRoles);
    const press = pressAsked === undefined ? undefined : eased("states.press", pressAsked, rowsOn, rowRoles);
    const selected = selectedAsked === undefined ? undefined : eased("states.selected", selectedAsked, rowsOn, rowRoles);
    if (hover !== undefined) plain["--fill-hover"] = ink(hover);
    if (press !== undefined) plain["--fill-press"] = ink(press);
    if (selected !== undefined) plain["--fill-selected"] = ink(selected);
    // A control filled at rest (a quiet button, a chip) steps up from its own fill as Skykeep's
    // does: two thirds of a hover and three quarters of a press above it.
    // Never below the fill at rest, which is drawn whatever the theme says: eased under it, a
    // button under the pointer went paler than at rest, and at 0 lost its fill altogether.
    const rest = 0.07;
    const raised = (a: number) => Math.max(rest, inkCeiling(a, g.text, [...rowsOn, ...cards], buttonRoles));
    if (hover !== undefined) plain["--fill-raised-hover"] = ink(raised(rest + (hover * 2) / 3));
    if (press !== undefined) plain["--fill-raised-press"] = ink(raised(rest + (press * 3) / 4));
    // A segmented control: on the window or in a card; its words on the track, the chosen one's
    // on the cap laid over the track.
    const segOn = [...g.window, ...cards];
    let track: number = G.track.own;
    if (trackAsked !== undefined) {
      track = eased("segmented.track", trackAsked, segOn, [[g.text, t]]);
      plain["--seg-track"] = ink(track);
    }
    const tracks = segOn.map((b) => mix(b, g.text, track));
    const chosen = d.segmented?.chosen ?? "raised";
    if (chosen === "sunken" || capAsked !== undefined) {
      const cap = eased("segmented.cap", capAsked ?? selected ?? S.selected.own, tracks, [[g.text, t]]);
      // Laid over the track (it is drawn on it), so the cap reads as a step up from it.
      plain["--seg-cap"] = ink(cap);
      plain["--seg-cap-shadow"] = chosen === "sunken" ? "inset 0 1px 2px rgba(0, 0, 0, 0.22), inset 0 0 0 var(--hairline) rgba(0, 0, 0, 0.08)" : "none";
    }
    // The switch: on the accent itself, its knob in the colour that reads on it (white, or the
    // ink on a bright accent), for every app's accent.
    if (d.switchKnob === "on-accent") {
      for (const part of ["all", "notes", "calendar"] as const) {
        const s = accentShades(hexRgb(g.seeds[part]), scheme, { surfaces: g.surfaces });
        out.scheme[scheme].parts[part]["--switch-on"] = s.accent;
        out.scheme[scheme].parts[part]["--switch-knob-on"] = s.on;
      }
    }
  }
  return out;
}

/** Skykeep's own accent seeds, as tokens.css draws them, for a theme that sets none. */
export const OWN_SEEDS: Record<Scheme, { all: string; notes: string; calendar: string }> = {
  light: { all: "#2f9bff", notes: "#f2b33d", calendar: "#e0313f" },
  dark: { all: "#2f9bff", notes: "#f2b33d", calendar: "#ff6b70" },
};
/** Skykeep's own accent text, for a theme that sets no accent. */
export const OWN_ACCENT_TEXT: Record<Scheme, string> = { light: "#0068d6", dark: "#2f9bff" };
