/**
 * A long list drawn as the window sees it: the lines in view and a screenful either side, with
 * the rest held as empty space of the same height. A folder or an address book of 50,000 rows
 * draws about a hundred of them, so opening it, sorting it or selecting all of it costs what a
 * short list costs.
 *
 * Every row drawn used to be a row in the document, kept cheap off screen with the CSS's
 * content-visibility. React still made each one, and the engine still styled each and tracked
 * whether it was in view: 10,000 Drive rows held the window for 1.6 s on opening, and 50,000
 * past 30 s.
 *
 * The scroller is the list itself (its own overflow), and each line's first element is a direct
 * descendant of it carrying `data-line` = its index. A line is a row, a line of a grid's tiles, or a
 * row with the letter heading above it. Lines are one height for each `kind` (0, or 1 for a
 * line with a heading), as the CSS draws them; those heights are read from the lines drawn, so
 * a narrow window's two-line rows or a larger text size are followed without being told.
 *
 * Or, given `keys` (each line's own name), every line is measured on its own, its margins with
 * it, and its height kept under its name: lines of any height, as a reminder's row is one, two
 * or three lines tall and the open one holds its details. A line not drawn yet is held at its
 * kind's height, the middle of those of that kind measured. A line's element is watched while
 * it is drawn (ResizeObserver), so a row growing in place (its details opening, a title
 * wrapping) moves the lines after it at once.
 *
 * `keep` are lines drawn wherever the list is scrolled: the selected row and the one with the
 * focus, so the arrows can always bring them into view (scrollIntoView finds them in place)
 * and the focus or a drag never loses its element to a scroll.
 */
import { useCallback, useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react";
import { flushSync } from "react-dom";

/**
 * Lines drawn (`from` to before `to`), or `skip` pixels of the lines between not drawn. The
 * space above all and the one below all keep their keys, so a redraw changes their height
 * rather than making them anew.
 */
export type Part = { from: number; to: number } | { skip: number; key: string };

const NONE: readonly number[] = [];

export interface Windowed {
  parts: Part[];
  /** How tall the lines from `from` to before `to` are held: the space a list draws for them. */
  span(from: number, to: number): number;
  /** Scroll so line `i` is at the top (or the middle), and draw it now. */
  scrollToLine(i: number, block?: "start" | "center"): void;
}

export function useWindowed(
  scroller: RefObject<HTMLElement | null>,
  { count, kinds, keys, scope = "", estimate, keep = NONE, heads = NONE }: {
    count: number;
    /** Each line's kind, an index into the heights; every line is kind 0 without it. */
    kinds?: ArrayLike<number>;
    /** Each line's own name: given, each line is measured and held at its own height. */
    keys?: readonly string[];
    /** What the keys name lines of (a view of the list): the heights held go when it changes. */
    scope?: string;
    /** The height of a line of each kind, until one is drawn and measured. */
    estimate: readonly number[];
    keep?: readonly number[];
    /**
     * Lines that begin a section, in order, whose heading sticks at the top (position: sticky)
     * while its section scrolls under it: the one over the first line drawn is drawn too.
     */
    heads?: readonly number[];
  },
): Windowed {
  const [pitch, setPitch] = useState<readonly number[]>(estimate);
  /** Where the scroller is, as of the last time it moved far enough to matter. */
  const [view, setView] = useState({ top: 0, height: 0, width: 0 });
  /** Where line 0 begins inside the scroller, and the grid's gap between lines. */
  const geo = useRef({ origin: 0, gap: 0 });
  /** With `keys`: each line measured, by its key, for the scope and the width it was measured at. */
  const own = useRef({ heights: new Map<string, number>(), scope, width: -1 });
  if (own.current.scope !== scope) own.current = { heights: new Map(), scope, width: -1 };
  /** Moves on when a line's own height changes, for the positions to be worked out again. */
  const [remeasured, setRemeasured] = useState(0);

  /** Where each line begins, from line 0: at[i], with at[count] the end of the last. */
  const at = useMemo(() => {
    const out = new Float64Array(count + 1);
    // Typed and hoisted: run again for every change of a height, over every line.
    const each = Float64Array.from(pitch);
    if (keys) {
      const heights = own.current.heights;
      for (let i = 0; i < count; i++) out[i + 1] = out[i] + (heights.get(keys[i]) ?? each[kinds ? kinds[i] : 0]);
    } else if (!kinds) for (let i = 0; i < count; i++) out[i + 1] = out[i] + each[0];
    else for (let i = 0; i < count; i++) out[i + 1] = out[i] + each[kinds[i]];
    return out;
  }, [count, kinds, keys, pitch, remeasured, scope]); // eslint-disable-line react-hooks/exhaustive-deps

  /** The line at `y` from line 0's top. */
  const lineAt = useCallback((y: number) => {
    let lo = 0, hi = count;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (at[mid] <= y) lo = mid;
      else hi = mid - 1;
    }
    return Math.min(lo, Math.max(0, count - 1));
  }, [at, count]);

  // A screenful above and below what is seen, so a wheel's turn never shows space undrawn.
  const spare = Math.max(view.height, 400);
  const top = view.top - geo.current.origin;
  const start = count ? lineAt(top - spare) : 0;
  const end = count ? lineAt(top + view.height + spare) + 1 : 0;
  const keepKey = keep.join(",");

  const parts = useMemo<Part[]>(() => {
    const gap = geo.current.gap;
    // The heading of the section the drawn lines begin in.
    let lo = 0, hi = heads.length - 1, head = -1;
    while (lo <= hi) {
      const mid = (lo + hi) >> 1;
      if (heads[mid] <= start) (head = heads[mid]), (lo = mid + 1);
      else hi = mid - 1;
    }
    const lines = [...new Set([...keep, head])].filter((i) => i >= 0 && i < count && (i < start || i >= end));
    const runs: [number, number][] = [...lines.map((i): [number, number] => [i, i + 1]), [start, end]];
    runs.sort((a, b) => a[0] - b[0]);
    const out: Part[] = [];
    let next = 0;
    for (const [from, to] of runs) {
      if (to <= from) continue;
      // A grid puts its gap after the space too, so the space is a gap shorter.
      if (from > next) out.push({ skip: Math.max(0, at[from] - at[next] - gap), key: next === 0 ? "head" : `before${from}` });
      out.push({ from, to });
      next = to;
    }
    if (next < count) out.push({ skip: Math.max(0, at[count] - at[next] - gap), key: "foot" });
    return out;
  }, [start, end, keepKey, heads, count, at]); // eslint-disable-line react-hooks/exhaustive-deps

  /** Where the list was last scrolled to, by the person or by scrollToLine. */
  const scrolled = useRef(0);
  /** What this draw holds, for the scroll listener (set up once) to compare against. */
  const shown = useRef({ start, end, view, lineAt });
  shown.current = { start, end, view, lineAt };
  /** The scroller as it is now, drawn again when it has moved past half the spare. */
  const follow = useCallback((urgent: boolean) => {
    const el = scroller.current;
    if (!el) return;
    const next = { top: el.scrollTop, height: el.clientHeight, width: el.clientWidth };
    scrolled.current = next.top;
    const { view: was, start: from, end: to, lineAt: line } = shown.current;
    if (next.height !== was.height || next.width !== was.width) return setView(next);
    const moved = Math.abs(next.top - was.top);
    if (moved === 0) return;
    // Past what is drawn: drawn before this frame is painted, or the list shows empty space.
    const origin = geo.current.origin;
    const outside = line(next.top - origin) < from || line(next.top - origin + next.height) >= to;
    if (outside && urgent) flushSync(() => setView(next));
    else if (outside || moved > Math.max(next.height, 400) / 2) setView(next);
  }, [scroller]);

  // The list's element, followed when it is made anew: Drive's is gone while Recently Deleted
  // shows, and a new one comes back.
  const [el, setEl] = useState<HTMLElement | null>(null);
  useLayoutEffect(() => {
    if (scroller.current !== el) setEl(scroller.current);
  });
  useLayoutEffect(() => {
    if (!el) return undefined;
    scrolled.current = el.scrollTop;
    follow(false);
    const onScroll = () => follow(true);
    el.addEventListener("scroll", onScroll, { passive: true });
    const watch = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(() => follow(false));
    watch?.observe(el);
    return () => {
      el.removeEventListener("scroll", onScroll);
      watch?.disconnect();
    };
  }, [follow, el]);

  /**
   * With `keys`: each line drawn measured on its own and kept by its key, after a draw and
   * whenever one changes size; each kind's height for the lines not drawn is the middle of its
   * kind's. The lines watched are those drawn.
   */
  const measureOwn = useRef(() => {});
  const watched = useRef<{ watch: ResizeObserver | null; lines: Set<Element> }>({ watch: null, lines: new Set() });
  measureOwn.current = () => {
    const el = scroller.current;
    if (!el || !keys) return;
    const mine = own.current;
    // Rows another width wraps differently: what was measured at the old one is let go.
    let moved = false;
    if (mine.width !== el.clientWidth) {
      moved = mine.heights.size > 0;
      mine.heights.clear();
      mine.width = el.clientWidth;
    }
    const base = el.getBoundingClientRect().top + el.clientTop - el.scrollTop;
    const lines = el.querySelectorAll<HTMLElement>("[data-line]");
    const talls: number[][] = pitch.map(() => []);
    let first = true;
    for (const line of lines) {
      const i = Number(line.dataset.line);
      if (!(i < count)) continue;
      const box = line.getBoundingClientRect();
      const style = getComputedStyle(line);
      const above = parseFloat(style.marginTop) || 0;
      const tall = above + box.height + (parseFloat(style.marginBottom) || 0);
      if (first) geo.current.origin = box.top - above - base - at[i];
      first = false;
      const kind = kinds ? kinds[i] : 0;
      talls[kind]?.push(tall);
      const was = mine.heights.get(keys[i]) ?? pitch[kind] ?? pitch[0];
      mine.heights.set(keys[i], tall);
      if (Math.abs(tall - was) > 0.5) moved = true;
    }
    const measured = pitch.map((was, kind) => {
      const seen = talls[kind].sort((a, b) => a - b);
      const middle = seen.length ? seen[seen.length >> 1] : was;
      return Math.abs(middle - was) > 0.5 ? middle : was;
    });
    if (measured.some((p, kind) => p !== pitch[kind])) setPitch(measured);
    if (moved) setRemeasured((n) => n + 1);
    // Watched while drawn: a line that grows without a draw of the list (its details opening).
    const w = watched.current;
    if (typeof ResizeObserver === "undefined") return;
    w.watch ??= new ResizeObserver(() => measureOwn.current());
    const now = new Set<Element>(lines);
    for (const line of w.lines) if (!now.has(line)) w.watch.unobserve(line);
    for (const line of now) if (!w.lines.has(line)) w.watch.observe(line);
    w.lines = now;
  };
  useLayoutEffect(() => () => watched.current.watch?.disconnect(), []);

  // After each draw: where line 0 begins, and how tall the lines drawn really are.
  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el) return;
    // WebKit pulls the scroll position in as the lines leaving are taken out, before the space
    // above grows and the lines coming in are put in: a jump to the foot of 10,000 rows landed
    // back at the top. Nothing scrolled meanwhile, so the list goes back to where it was.
    const want = scrolled.current;
    if (el.scrollTop < want - 1 && el.scrollHeight - el.clientHeight >= want - 1) el.scrollTop = want;
    if (keys) return measureOwn.current();
    const style = getComputedStyle(el);
    geo.current.gap = /grid|flex/.test(style.display) ? parseFloat(style.rowGap) || 0 : 0;
    const box = el.getBoundingClientRect();
    const base = box.top + el.clientTop - el.scrollTop;
    // Notes' listbox sits inside the scroller, alongside the Pinned disclosure.
    const lines = el.querySelectorAll<HTMLElement>("[data-line]");
    // Each kind's height is the middle of those measured: a line unlike the rest (a row being
    // renamed is a field, a little taller) neither moves the others nor makes the heights
    // swing between two draws for ever.
    const talls: number[][] = pitch.map(() => []);
    let prev: { i: number; y: number } | null = null;
    for (const line of lines) {
      const i = Number(line.dataset.line);
      const y = naturalTop(line) - base;
      if (!prev) geo.current.origin = y - at[i];
      else if (i === prev.i + 1) {
        const tall = y - prev.y;
        if (tall > 0) talls[kinds ? kinds[prev.i] : 0]?.push(tall);
      }
      prev = { i, y };
    }
    const measured = pitch.map((was, kind) => {
      const seen = talls[kind].sort((a, b) => a - b);
      const middle = seen.length ? seen[seen.length >> 1] : was;
      return Math.abs(middle - was) > 0.5 ? middle : was;
    });
    if (measured.some((p, kind) => p !== pitch[kind])) setPitch(measured);
  });

  const scrollToLine = useCallback((i: number, block: "start" | "center" = "start") => {
    const el = scroller.current;
    if (!el || i < 0 || i >= count) return;
    const y = geo.current.origin + at[i];
    el.scrollTop = block === "center" ? y - (el.clientHeight - (at[i + 1] - at[i])) / 2 : y;
    scrolled.current = el.scrollTop;
    flushSync(() => setView({ top: el.scrollTop, height: el.clientHeight, width: el.clientWidth }));
  }, [scroller, count, at]);

  const span = useCallback((from: number, to: number) => at[Math.min(to, count)] - at[Math.max(0, from)], [at, count]);
  return { parts, span, scrollToLine };
}

/**
 * Where a line's first element sits in the list's flow. A heading held at the top (position:
 * sticky) is drawn where it is held, not where it lies: it lies just above the element after it.
 */
function naturalTop(el: HTMLElement): number {
  const next = el.nextElementSibling;
  if (next && getComputedStyle(el).position === "sticky") return next.getBoundingClientRect().top - el.offsetHeight;
  return el.getBoundingClientRect().top;
}
