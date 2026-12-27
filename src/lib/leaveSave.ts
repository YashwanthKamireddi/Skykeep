import { useEffect, useLayoutEffect, useRef, type FocusEvent } from "react";

type Field = HTMLInputElement | HTMLTextAreaElement;

/**
 * A field saved as it is left. Its blur saves it, as before; and a field removed while it is
 * still being typed in (the popover holding it closed by Escape, a click elsewhere or another
 * row chosen) saves what it holds as it goes. Removed that way it gets no blur, and the words
 * typed into it were lost: a reminder's notes "not saved" (#779).
 */
export function useLeaveSave<T extends Field>(save: (value: string) => void) {
  const field = useRef<T | null>(null);
  const typing = useRef(false);
  const latest = useRef(save);
  useLayoutEffect(() => {
    latest.current = save;
  });
  useEffect(
    () => () => {
      if (typing.current && field.current) latest.current(field.current.value);
    },
    [],
  );
  return {
    /** For the field's ref: the field this saves, once it is drawn. */
    attach: (el: T | null) => {
      field.current = el;
    },
    onFocus: () => {
      typing.current = true;
    },
    onBlur: (e: FocusEvent<T>) => {
      typing.current = false;
      latest.current(e.currentTarget.value);
    },
  };
}
