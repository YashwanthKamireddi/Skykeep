/**
 * The sizes a glyph comes in, as SF Symbols come in small, medium and large (and a large
 * decorative one for an empty view or a sheet): each a size with its stroke worked out from it,
 * a touch heavier as a glyph gets smaller so it never goes thin beside the text it sits with.
 * Spread onto a Lucide icon: `<Plus {...icon("md")} aria-hidden="true" />`; a solid glyph
 * (a play triangle) takes no stroke. Fifteen stroke widths and fifteen sizes had grown up one
 * screen at a time.
 */
export type IconSize = "sm" | "md" | "lg" | "xl";

const SIZE: Record<IconSize, number> = { sm: 13, md: 16, lg: 20, xl: 28 };

/** Lucide draws on a 24-unit grid; this is the width in it, from the size drawn at. */
const stroke = (px: number) => Math.round((18 / px + 0.9) * 100) / 100;

export function icon(size: IconSize, solid = false): { size: number; strokeWidth: number } {
  const px = SIZE[size];
  return { size: px, strokeWidth: solid ? 0 : stroke(px) };
}
