import { useCallback, useEffect, useEffectEvent, useLayoutEffect, useRef, useState } from "react";
import { dismissToast, toast } from "../components/Toast";
import { useI18n } from "./i18n";
import { overlayOpen } from "./screen";

/** One delete that can still be taken back, and what the toast said about it. */
type Undoable<T> = { step: T; message: string; id: number };

/**
 * Undo for the last delete made in a screen, as Edit ▸ Undo has it in Finder, Photos and
 * Contacts on the Mac: a toast says what went, with Undo on it, and ⌘Z (Ctrl+Z here) takes it
 * back too, after the toast has gone, until the next delete in the same screen, which is then
 * the one Undo takes back. A field being typed in, or the screen's own editor while it is
 * open (`editing`), keeps ⌘Z for its own undo; a menu or a sheet over the screen keeps the
 * keys to itself, except what `inside` names as the screen's own (Photos' grid and viewer).
 *
 * `offer` is called when the delete is shown as done, with what `undo` needs to put it back;
 * `forget` drops it again when the delete did not happen after all (Apple refused it), so Undo
 * never offers to bring back something that never went.
 */
export function useUndoDelete<T>(
  undo: (step: T) => unknown,
  { inside, editing }: { inside?: string; editing?: () => boolean } = {},
) {
  const { t } = useI18n();
  const [last, setLast] = useState<Undoable<T> | null>(null);
  // Set with `last`, at each place it changes, so a key pressed before the redraw sees it.
  const lastRef = useRef(last);
  const undoRef = useRef(undo);
  const editingRef = useRef(editing);
  useLayoutEffect(() => {
    undoRef.current = undo;
    editingRef.current = editing;
  });
  const counter = useRef(0);

  // Taken back once: the toast's button and the key both end here, and the toast goes with it.
  const take = useCallback((u: Undoable<T>) => {
    if (lastRef.current?.id !== u.id) return;
    lastRef.current = null;
    setLast(null);
    void undoRef.current(u.step);
  }, []);

  // The toast says Undo in the language of the moment it is shown.
  const show = useEffectEvent((u: Undoable<T>) => toast({ message: u.message, action: { label: t("common.undo"), run: () => take(u) } }));
  useEffect(() => {
    if (!last) return undefined;
    const id = show(last);
    return () => dismissToast(id);
  }, [last]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const u = lastRef.current;
      if (!u || e.defaultPrevented) return;
      if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey || e.key.toLowerCase() !== "z") return;
      const target = e.target as HTMLElement | null;
      if (target?.closest?.("input, textarea, select, [contenteditable]")) return;
      if (editingRef.current?.() || overlayOpen(inside)) return;
      e.preventDefault();
      // Held down, the key takes back the one delete, not each one before it as it repeats.
      if (e.repeat) return;
      take(u);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [inside, take]);

  const offer = useCallback((step: T, message: string) => {
    counter.current += 1;
    const u = { step, message, id: counter.current };
    lastRef.current = u;
    setLast(u);
  }, []);
  const forget = useCallback((step: T) => {
    if (lastRef.current?.step !== step) return;
    lastRef.current = null;
    setLast(null);
  }, []);
  return { offer, forget };
}
