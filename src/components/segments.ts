import { useLayoutEffect, useRef, useState } from "react";
import { composing } from "../lib/keys";

/**
 * A date or time field as a Mac draws one: plain text whose parts — the day, the month, the
 * hour — are each a segment. A click lands on a segment and lights it; the arrows step it, Left
 * and Right move between segments, digits typed fill it and move on once it is full. Anything
 * else typed (a "9.30pm", a "24/12") replaces the whole field and is read when the field is
 * left or Return is pressed, so a time can still be written as a person says it.
 *
 * The field's model says what each segment is and what a key does to it; this keeps the
 * selection, the digits typed so far and the free text.
 */
export type SegmentModel = {
  /** The text as it reads now, in pieces; `editable` names the pieces that are segments. */
  parts: { type: string; value: string }[];
  editable: readonly string[];
  /** One step up (1) or down (-1) of a segment, kept at once. */
  step: (type: string, by: number) => void;
  /** Digits typed into a segment so far: held until settled while it can take more, kept at
   *  once ("done") when it cannot. */
  digit: (type: string, digits: string) => "more" | "done";
  /** Letters typed into a segment (AM/PM, a month's name): whether they meant anything. */
  letter?: (type: string, typed: string) => boolean;
  /** What was typed digit by digit, kept. */
  settle: () => void;
  /** What was typed digit by digit, let go. */
  drop: () => void;
  /** Text typed freely, read and kept; false when it cannot be read, and the field goes back. */
  read: (text: string) => boolean;
};

type Seg = { type: string; start: number; end: number };

export function useSegments(
  model: SegmentModel,
  { disabled, onEscape, onEnter, onPointerUp }: {
    disabled: boolean;
    /** Escape, before the field's own use of it: true when it was used (a calendar closed). */
    onEscape?: () => boolean;
    onEnter?: () => void;
    /** A click in the field, once its segment is lit. */
    onPointerUp?: () => void;
  },
) {
  const input = useRef<HTMLInputElement | null>(null);
  /** Text typed freely, standing in for the value until it is read; null while segmented. */
  const [free, setFree] = useState<string | null>(null);
  const [active, setActive] = useState<number | null>(null);
  /** The digits or letters typed into the lit segment so far. */
  const typed = useRef("");
  const pressing = useRef(false);

  let text = "";
  const segs: Seg[] = [];
  for (const p of model.parts) {
    if (model.editable.includes(p.type)) segs.push({ type: p.type, start: text.length, end: text.length + p.value.length });
    text += p.value;
  }

  // The lit segment stays lit as its text changes under it ("9" to "10", "Dec" to "Jan").
  useLayoutEffect(() => {
    const el = input.current;
    if (!el || free !== null || active === null || document.activeElement !== el) return;
    const s = segs[active];
    if (s && (el.selectionStart !== s.start || el.selectionEnd !== s.end)) el.setSelectionRange(s.start, s.end);
  });

  const light = (el: HTMLInputElement, i: number) => {
    const s = segs[i];
    if (!s) return;
    setActive(i);
    el.setSelectionRange(s.start, s.end);
  };
  /** Leaving a segment keeps what was typed into it. */
  const leave = () => {
    if (!typed.current) return;
    typed.current = "";
    model.settle();
  };
  const finish = () => {
    if (free !== null) {
      model.read(free);
      setFree(null);
    } else leave();
  };
  const near = (pos: number) => {
    let best = 0;
    let gap = Infinity;
    segs.forEach((s, i) => {
      const d = pos < s.start ? s.start - pos : pos > s.end ? pos - s.end : 0;
      if (d < gap) {
        gap = d;
        best = i;
      }
    });
    return best;
  };

  const onKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (composing(e) || disabled) return;
    const el = e.currentTarget;
    const k = e.key;
    if (k === "Escape") {
      if (onEscape?.()) {
        e.preventDefault();
        e.stopPropagation();
        return;
      }
      // What was being typed is let go; a second Escape is the popover's or sheet's around it.
      if (free !== null || typed.current) {
        e.preventDefault();
        e.stopPropagation();
        typed.current = "";
        model.drop();
        setFree(null);
      }
      return;
    }
    if (k === "Enter") {
      e.preventDefault();
      finish();
      onEnter?.();
      return;
    }
    if (k === "Tab") {
      finish();
      return;
    }
    const at = active ?? 0;
    const seg = segs[at];
    if (free !== null || !seg) {
      // Typed freely: the arrows read it first, then step from there.
      if ((k === "ArrowUp" || k === "ArrowDown") && free !== null) {
        e.preventDefault();
        model.read(free);
        setFree(null);
      }
      return;
    }
    if (k === "ArrowUp" || k === "ArrowDown") {
      e.preventDefault();
      leave();
      model.step(seg.type, k === "ArrowUp" ? 1 : -1);
      light(el, at);
      return;
    }
    if (k === "ArrowLeft" || k === "ArrowRight") {
      e.preventDefault();
      const to = at + (k === "ArrowLeft" ? -1 : 1);
      if (to < 0 || to >= segs.length) return;
      leave();
      light(el, to);
      return;
    }
    if (k === "Backspace" || k === "Delete") {
      // Cleared, the field is written afresh.
      e.preventDefault();
      typed.current = "";
      setActive(null);
      setFree("");
      return;
    }
    if (k.length !== 1 || e.metaKey || e.ctrlKey || e.altKey) return;
    if (/\d/.test(k)) {
      e.preventDefault();
      const digits = typed.current + k;
      if (model.digit(seg.type, digits) === "done") {
        typed.current = "";
        light(el, Math.min(at + 1, segs.length - 1));
      } else {
        typed.current = digits;
        light(el, at);
      }
      return;
    }
    // A separator moves on, as on the Mac: "9:30", "24/12" typed straight through.
    if (/[\s:./,-]/.test(k)) {
      e.preventDefault();
      leave();
      if (at + 1 < segs.length) light(el, at + 1);
      return;
    }
    if (model.letter) {
      const letters = /\d/.test(typed.current) ? k : typed.current + k;
      if (model.letter(seg.type, letters)) {
        e.preventDefault();
        typed.current = letters;
        light(el, at);
        return;
      }
    }
    // Anything else is written freely over the whole field, and read when it is left.
    typed.current = "";
    model.drop();
    setActive(null);
    setFree(text);
    el.select();
  };

  return {
    ref: input,
    value: free ?? text,
    /** Whether a segment is lit or text is being typed. */
    editing: free !== null || active !== null,
    finish,
    props: {
      ref: input,
      value: free ?? text,
      readOnly: disabled,
      disabled,
      spellCheck: false,
      autoComplete: "off",
      onKeyDown,
      onChange: (e: React.ChangeEvent<HTMLInputElement>) => setFree(e.target.value),
      onMouseDown: () => {
        pressing.current = true;
      },
      onMouseUp: (e: React.MouseEvent<HTMLInputElement>) => {
        pressing.current = false;
        if (disabled) return;
        const el = e.currentTarget;
        if (free === null && segs.length) {
          leave();
          light(el, near(el.selectionStart ?? 0));
        }
        onPointerUp?.();
      },
      onFocus: (e: React.FocusEvent<HTMLInputElement>) => {
        // From the keyboard the first segment is lit; a click lights the one it lands on.
        if (!pressing.current && !disabled && segs.length) light(e.currentTarget, 0);
      },
      onBlur: () => {
        finish();
        setActive(null);
      },
    },
  };
}
