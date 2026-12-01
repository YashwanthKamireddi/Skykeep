/**
 * An accent's shades, worked out from one colour so that every use of it stays readable: the
 * desktop's accent (Kestrel's wallpaper colour, GNOME's, KDE's, Windows'), and later a theme's.
 *
 * The rules are the ones tokens.css already keeps by hand for Skykeep's own blue (its comments
 * give the ratios), here computed for any colour:
 *   - `accent`  the colour itself: fills, tints, rings.
 *   - `strong`  text and glyphs in the accent on the window and on a sheet: 4.5:1 or better
 *               against both (7:1 under Increase Contrast).
 *   - `deep`    a filled control or a selection under white text: white on it at 4.5:1 or better.
 *   - `on`      text on the bright accent itself: white, or the ink, whichever reads at 4.5:1.
 * Only lightness moves, in OKLab, so the hue is kept; chroma gives way only where the shade
 * would leave sRGB.
 */

export type Rgb = readonly [number, number, number];
export type Scheme = "light" | "dark";

export interface AccentShades {
  accent: string;
  strong: string;
  deep: string;
  on: string;
  on2: string;
}

/** The surfaces accent text sits on, as tokens.css draws them: the window and a sheet. */
const SURFACES: Record<Scheme | "black", Rgb[]> = {
  light: [hexRgb("#eef2f7"), hexRgb("#ffffff")],
  dark: [hexRgb("#151a22"), hexRgb("#1e242e")],
  black: [hexRgb("#000000"), hexRgb("#0e0e10")],
};
const WHITE: Rgb = [255, 255, 255];
const INK: Rgb = hexRgb("#151a22");

export function hexRgb(hex: string): Rgb {
  const h = hex.replace(/^#/, "");
  const full = h.length === 3 ? [...h].map((c) => c + c).join("") : h;
  const n = parseInt(full.slice(0, 6), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

export function rgbHex([r, g, b]: Rgb): string {
  return `#${[r, g, b].map((v) => Math.round(Math.min(255, Math.max(0, v))).toString(16).padStart(2, "0")).join("")}`;
}

const toLinear = (c: number) => {
  const s = c / 255;
  return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
};
const fromLinear = (l: number) => 255 * (l <= 0.0031308 ? 12.92 * l : 1.055 * l ** (1 / 2.4) - 0.055);

/** WCAG 2 relative luminance. */
export function luminance([r, g, b]: Rgb): number {
  return 0.2126 * toLinear(r) + 0.7152 * toLinear(g) + 0.0722 * toLinear(b);
}

/** WCAG 2 contrast ratio, 1 to 21. */
export function contrast(a: Rgb, b: Rgb): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

type Lab = [number, number, number];

function toOklab([r, g, b]: Rgb): Lab {
  const [lr, lg, lb] = [toLinear(r), toLinear(g), toLinear(b)];
  const l = Math.cbrt(0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb);
  const m = Math.cbrt(0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb);
  const s = Math.cbrt(0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb);
  return [
    0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  ];
}

/** OKLab to sRGB in 0-255, unclamped: a value outside says the colour is out of gamut. */
function fromOklab([L, a, b]: Lab): [number, number, number] {
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [
    fromLinear(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s),
    fromLinear(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s),
    fromLinear(-0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s),
  ];
}

const inGamut = (c: number[]) => c.every((v) => v >= -0.5 && v <= 255.5);

/** The colour at lightness `L`, its hue kept, its chroma reduced only as far as sRGB needs. */
function atLightness([, a, b]: Lab, L: number): Rgb {
  let lo = 0;
  let hi = 1;
  if (inGamut(fromOklab([L, a, b]))) return fromOklab([L, a, b]).map((v) => Math.round(Math.min(255, Math.max(0, v)))) as unknown as Rgb;
  for (let i = 0; i < 24; i++) {
    const k = (lo + hi) / 2;
    if (inGamut(fromOklab([L, a * k, b * k]))) lo = k;
    else hi = k;
  }
  return fromOklab([L, a * lo, b * lo]).map((v) => Math.round(Math.min(255, Math.max(0, v)))) as unknown as Rgb;
}

/**
 * The shade of `colour` nearest to it in lightness that reads at `target` or better against
 * every one of `against`, moving darker or lighter. The colour itself when it already reads.
 */
export function readableAgainst(colour: Rgb, against: Rgb[], target: number, towards: "darker" | "lighter"): Rgb {
  const passes = (c: Rgb) => against.every((bg) => contrast(c, bg) >= target);
  if (passes(colour)) return colour;
  const lab = toOklab(colour);
  // The far end (black or white at that hue) is the most that moving can give.
  let near = lab[0];
  let far = towards === "darker" ? 0 : 1;
  if (!passes(atLightness(lab, far))) return atLightness(lab, far);
  for (let i = 0; i < 28; i++) {
    const mid = (near + far) / 2;
    if (passes(atLightness(lab, mid))) far = mid;
    else near = mid;
  }
  return atLightness(lab, far);
}

/** Every shade of an accent, for one appearance. */
export function accentShades(
  seed: Rgb,
  scheme: Scheme,
  opts: { black?: boolean; more?: boolean; surfaces?: Rgb[] } = {},
): AccentShades {
  // A theme's own window and sheet, or Skykeep's.
  const surfaces = opts.surfaces ?? SURFACES[scheme === "dark" && opts.black ? "black" : scheme];
  const target = opts.more ? 7 : 4.5;
  // Text moves away from what it sits on: darker on a light window, lighter on a dark one. Read
  // from the surfaces themselves, not the scheme's name: a theme's "dark" can be light (pywal's
  // light mode writes there). Where that way can't reach the ratio, the other way is tried, and
  // failing both the shade that reads best is kept.
  const lightWindow = luminance(surfaces[0]) > 0.18;
  const least = (c: Rgb) => Math.min(...surfaces.map((bg) => contrast(c, bg)));
  const first = readableAgainst(seed, surfaces, target, lightWindow ? "darker" : "lighter");
  const other = readableAgainst(seed, surfaces, target, lightWindow ? "lighter" : "darker");
  const strong = least(first) >= target || least(first) >= least(other) ? first : other;
  const deep = readableAgainst(seed, [WHITE], 4.5, "darker");
  const white = contrast(WHITE, seed);
  const ink = contrast(INK, seed);
  const onWhite = white >= 4.5 || white >= ink;
  return {
    accent: rgbHex(seed),
    strong: rgbHex(strong),
    deep: rgbHex(deep),
    on: onWhite ? "#ffffff" : rgbHex(INK),
    on2: onWhite ? "rgba(255, 255, 255, 0.92)" : "rgba(21, 26, 34, 0.72)",
  };
}
