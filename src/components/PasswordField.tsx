import { forwardRef, useId, useSyncExternalStore } from "react";
import { ArrowBigUpDash } from "lucide-react";
import { icon } from "./icon";
import { useI18n } from "../lib/i18n";

/**
 * Caps Lock, as the last key or click in the window left it: a page can only read it from an
 * event. Listened for from the start, so a field that opens under a click knows at once.
 */
let capsLock = false;
const heard = new Set<() => void>();
const read = (e: KeyboardEvent | PointerEvent) => {
  // An autofill's key event is a plain Event without the method.
  const now = e.getModifierState?.("CapsLock") ?? capsLock;
  if (now === capsLock) return;
  capsLock = now;
  heard.forEach((tell) => tell());
};
for (const type of ["keydown", "keyup", "pointerdown"] as const) window.addEventListener(type, read, true);

const useCapsLock = () =>
  useSyncExternalStore(
    (tell) => {
      heard.add(tell);
      return () => void heard.delete(tell);
    },
    () => capsLock,
  );

/**
 * A password's field: the Caps Lock mark at its trailing edge while it is typed in with Caps
 * Lock on, as a Mac's shows. WebKit draws a mark of its own, black in either appearance and
 * in no other engine; it is put away (kit.css) and this one drawn in all of them.
 */
export const PasswordField = forwardRef<HTMLInputElement, Omit<React.InputHTMLAttributes<HTMLInputElement>, "type">>(
  function PasswordField({ "aria-describedby": describedBy, ...input }, ref) {
    const { t } = useI18n();
    const caps = useCapsLock();
    const id = useId();
    return (
      <span className="password-field">
        <input ref={ref} type="password" aria-describedby={[describedBy, caps && id].filter(Boolean).join(" ") || undefined} {...input} />
        {caps && (
          <span id={id} className="caps-lock" role="img" aria-label={t("common.capsLockOn")}>
            <ArrowBigUpDash {...icon("md")} aria-hidden="true" />
          </span>
        )}
      </span>
    );
  },
);
