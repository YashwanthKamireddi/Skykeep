/** How a clock writes its two halves of the day: "AM" and "PM", "上午" and "下午", "a. m.". */
export type DayPeriods = { am: string; pm: string };

const plain = (s: string) => s.trim().toLowerCase().replace(/\s+/g, " ");

/**
 * A time written as a person says it — "9", "930", "9.30pm", "noon", or as the field itself
 * writes it ("下午3:30", "3:30 p. m.", "15:30:45") — as `[hours, minutes, seconds]`, its seconds
 * null when it names none. Null when the text is not a time.
 */
export function readTime(raw: string, twelve: boolean, own: DayPeriods): [number, number, number | null] | null {
  let t = plain(raw).replace(/：/g, ":");
  if (!t) return null;
  if (t === "noon") return [12, 0, null];
  if (t === "midnight") return [0, 0, null];
  // The clock's own word for the half of the day, on whichever side of the time it writes it.
  let pm: boolean | null = null;
  for (const [word, half] of [[plain(own.am), false], [plain(own.pm), true]] as const) {
    if (!word || pm !== null) continue;
    if (t.startsWith(word)) t = t.slice(word.length).trim();
    else if (t.endsWith(word)) t = t.slice(0, -word.length).trim();
    else continue;
    pm = half;
  }
  if (pm === null) {
    const said = /\s*([ap])(?:\.? ?m\.?)?$/.exec(t);
    if (said) {
      pm = said[1] === "p";
      t = t.slice(0, said.index);
    }
  }
  const m = /^(\d{1,2})(?:[:.h ]?(\d{2})(?:[:.](\d{2}))?)?$/.exec(t);
  if (!m) return null;
  let h = Number(m[1]);
  const min = Number(m[2] ?? 0);
  const sec = m[3] === undefined ? null : Number(m[3]);
  if (min > 59 || (sec ?? 0) > 59) return null;
  if (pm !== null) {
    if (h < 1 || h > 12) return null;
    h = (h % 12) + (pm ? 12 : 0);
  } else if (h > 23) {
    return null;
  } else if (twelve && h >= 1 && h <= 7) {
    // "3" in a 12-hour clock means the afternoon, as macOS reads it for an event.
    h += 12;
  }
  return [h, min, sec];
}
