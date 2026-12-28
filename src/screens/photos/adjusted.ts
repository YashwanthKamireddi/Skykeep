import { pad2 } from "../../lib/when.ts";

/** A date and time as Adjust Date and Time's fields hold it: its day and its clock. */
export type Clock = { day: string; h: number; m: number; s: number };

/** A moment (seconds) as the fields take it, in this computer's own time. */
export function clockOf(seconds: number): Clock {
  const d = new Date(seconds * 1000);
  return { day: `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())}`, h: d.getHours(), m: d.getMinutes(), s: d.getSeconds() };
}

/**
 * The moment the fields name, for a photo taken at `takenAt` (both seconds), or null for no date.
 *
 * The photo's own offset from UTC is tried first. On the night the clocks go back an hour comes
 * twice, and the fields alone can't say which one: a photo from the second 1:30 was read as the
 * first, an hour off with nothing changed. Any other time is read as this computer's clock has it.
 */
export function momentOf(value: Clock, takenAt: number): number | null {
  const [y, mo, d] = value.day.split("-").map(Number);
  const was = new Date(takenAt * 1000);
  const offset = Date.UTC(was.getFullYear(), was.getMonth(), was.getDate(), was.getHours(), was.getMinutes(), was.getSeconds()) / 1000 - takenAt;
  const same = Date.UTC(y, mo - 1, d, value.h, value.m, value.s) / 1000 - offset;
  const back = clockOf(same);
  if (back.day === value.day && back.h === value.h && back.m === value.m && back.s === value.s) return same;
  // The year set with its month and day, never after them: by way of another year, an hour that
  // year's clocks skipped moved the photo. (`new Date(y, …)` reads 0–99 as 1900–1999.)
  const at = new Date(2000, 0, 1);
  at.setFullYear(y, mo - 1, d);
  at.setHours(value.h, value.m, value.s, 0);
  const ms = at.getTime();
  return Number.isNaN(ms) ? null : Math.floor(ms / 1000);
}
