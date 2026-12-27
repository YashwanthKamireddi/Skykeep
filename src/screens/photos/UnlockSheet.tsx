import { useEffect, useRef, useState } from "react";
import { useI18n } from "../../lib/i18n";
import { api, messageOf } from "../../lib/ipc";
import { PasswordField } from "../../components/PasswordField";
import { Portal } from "../../components/Portal";
import { useModalFocus } from "../../lib/focus";
import { composing } from "../../lib/keys";

/**
 * The Apple Account password asked for before Hidden shows, as icloud.com asks for it. Checked
 * by the app (against the password it keeps, else with Apple); a wrong one says so here and
 * the field is cleared for another try.
 */
export function UnlockSheet({ onCancel, onUnlocked }: { onCancel: () => void; onUnlocked: () => void }) {
  const { t } = useI18n();
  const sheetRef = useRef<HTMLFormElement | null>(null);
  useModalFocus(sheetRef);
  const field = useRef<HTMLInputElement | null>(null);
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  /** Windows Hello set up on this computer: offered first, as Face ID is on a phone. */
  const [hello, setHello] = useState(false);
  useEffect(() => field.current?.focus(), []);
  useEffect(() => {
    api.photosHelloAvailable().then(setHello, () => setHello(false));
  }, []);
  const withHello = async () => {
    setBusy(true);
    setProblem(null);
    try {
      const outcome = await api.photosUnlockHiddenHello();
      if (outcome === "verified") return onUnlocked();
      if (outcome === "unavailable") setHello(false);
    } catch (e) {
      setProblem(messageOf(e));
    }
    setBusy(false);
    field.current?.focus();
  };
  const go = async () => {
    if (!password || busy) return;
    setBusy(true);
    setProblem(null);
    try {
      await api.photosUnlockHidden(password);
      onUnlocked();
    } catch (e) {
      setProblem(messageOf(e));
      setPassword("");
      setBusy(false);
      field.current?.focus();
    }
  };
  return (
    <Portal>
      <div className="modal-veil" onClick={onCancel}>
        <form
          ref={sheetRef}
          className="modal-sheet confirm px-unlock"
          role="dialog"
          aria-modal="true"
          aria-label={t("photos.viewHidden")}
          onClick={(e) => e.stopPropagation()}
          onSubmit={(e) => {
            e.preventDefault();
            void go();
          }}
          onKeyDown={(e) => {
            if (composing(e)) return;
            if (e.key === "Escape") {
              e.stopPropagation();
              onCancel();
            }
          }}
        >
          <h2>{t("photos.viewHidden")}</h2>
          <p>{t("photos.enterPassword")}</p>
          <PasswordField
            ref={field}
            className="field"
            autoComplete="current-password"
            placeholder={t("photos.password")}
            aria-label={t("photos.password")}
            aria-invalid={problem ? true : undefined}
            aria-describedby={problem ? "px-unlock-problem" : undefined}
            value={password}
            disabled={busy}
            onChange={(e) => setPassword(e.target.value)}
          />
          {problem && (
            <p id="px-unlock-problem" className="px-unlock-problem" role="alert">
              {problem}
            </p>
          )}
          {hello && (
            <button type="button" className="quiet px-unlock-hello" disabled={busy} onClick={() => void withHello()}>
              {t("photos.windowsHello")}
            </button>
          )}
          <div className="confirm-actions">
            <button type="button" className="quiet" onClick={onCancel}>
              {t("photos.cancel")}
            </button>
            <button type="submit" className="primary confirm-answer" disabled={!password || busy}>
              {busy ? t("photos.checking") : t("photos.viewAlbum")}
            </button>
          </div>
        </form>
      </div>
    </Portal>
  );
}
