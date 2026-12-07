import { useId, useState, type FormEvent } from "react";
import { LockKeyhole } from "lucide-react";
import { Portal } from "../../components/Portal";
import { useI18n } from "../../lib/i18n";
import {
  addSharedProtection, makeFolderVerifier, matchingLegacyProtections, matchesFolderPassword,
  protectionScope, removeProtection, SHARED_LOCK_ID, type FolderLocks,
} from "../../lib/noteFolderLocks";

export type FolderPasswordRequest = { guid: string; title: string; kind?: "note"; mode: "set" | "unlock" | "remove" };

export function FolderPassword({ request, locks, sharedOpen, onClose, onUnlock, onCommonRequired }: {
  request: FolderPasswordRequest;
  locks: FolderLocks;
  sharedOpen: boolean;
  onClose: () => void;
  onUnlock: (scope: string, verifier: string) => void;
  onCommonRequired: () => void;
}) {
  const { t } = useI18n();
  const label = useId();
  const [password, setPassword] = useState("");
  const [repeat, setRepeat] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const { guid, title, mode, kind } = request;
  const setting = mode === "set";
  const scope = protectionScope(locks, guid);
  const verifier = locks.get(scope);
  const commonVerifier = locks.get(SHARED_LOCK_ID) ?? null;
  const action = setting ? "notes.protectAction" : mode === "remove" ? "notes.removeProtectionAction" : "notes.unlock";
  const actions = kind === "note"
    ? { set: "notes.protectNote", unlock: "notes.unlockLocalNote", remove: "notes.removeLocalNoteProtection" } as const
    : { set: "notes.protectFolder", unlock: "notes.unlockFolder", remove: "notes.removeFolderPassword" } as const;

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (busy || !password) return;
    if (setting && password.length < 8 && !/^[0-9]{4}$/.test(password)) {
      setError(t("notes.protectionCodeFormat"));
      return;
    }
    if (setting && password !== repeat) {
      setError(t("notes.folderPasswordMismatch"));
      return;
    }
    setBusy(true);
    setError("");
    try {
      if (setting) {
        const next = await makeFolderVerifier(password);
        const matching = await matchingLegacyProtections(locks, password);
        if (!(await addSharedProtection([guid, ...matching.keys()], null, next, matching))) throw new Error();
      } else {
        if (!verifier || !(await matchesFolderPassword(password, verifier))) {
          setError(t("notes.wrongPassword"));
          return;
        }
        if (mode === "remove") {
          if (!(await removeProtection(guid, scope, verifier))) throw new Error();
        } else {
          const matching = await matchingLegacyProtections(locks, password, scope === guid ? guid : undefined);
          const next = commonVerifier ?? verifier;
          if (matching.size && !(await addSharedProtection([...matching.keys()], commonVerifier, next, matching))) throw new Error();
          const isCommon = scope === SHARED_LOCK_ID || !commonVerifier || sharedOpen
            || await matchesFolderPassword(password, commonVerifier);
          if (!isCommon) {
            onCommonRequired();
            return;
          }
          onUnlock(SHARED_LOCK_ID, next);
        }
      }
      onClose();
    } catch {
      setError(t("notes.folderPasswordError"));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Portal>
      <div className="modal-veil">
        <form className="modal-sheet confirm folder-password" role="dialog" aria-modal="true" aria-labelledby={label}
          onSubmit={(event) => void submit(event)}
          onKeyDown={(event) => {
            if (event.key === "Escape" && !busy) {
              event.stopPropagation();
              onClose();
            } else if (event.key === "Tab") {
              const fields = [...event.currentTarget.querySelectorAll<HTMLElement>("input:enabled, button:enabled")];
              const edge = event.shiftKey ? fields[0] : fields[fields.length - 1];
              if (document.activeElement === edge) {
                event.preventDefault();
                (event.shiftKey ? fields[fields.length - 1] : fields[0])?.focus();
              }
            }
          }}>
          <span className="confirm-symbol"><LockKeyhole size={26} aria-hidden="true" /></span>
          <h2 id={label}>{t(actions[mode])}</h2>
          <p>{title}</p>
          {setting && <p>{t("notes.protectionCodeFormat")} {t("notes.sharedProtectionSetup")} {t("notes.localProtectionScope")}</p>}
          {mode === "unlock" && scope === guid && <p>{t("notes.previousProtectionSecret")}</p>}
          <label>
            {t("notes.protectionSecret")}
            <input autoFocus className="field" type="password" autoComplete={setting ? "new-password" : "current-password"}
              required value={password}
              onChange={(event) => setPassword(event.currentTarget.value)} />
          </label>
          {setting && (
            <label>
              {t("notes.repeatProtectionSecret")}
              <input className="field" type="password" autoComplete="new-password" required value={repeat}
                onChange={(event) => setRepeat(event.currentTarget.value)} />
            </label>
          )}
          {error && <p role="alert">{error}</p>}
          <div className="confirm-actions">
            <button type="button" className="quiet" disabled={busy} onClick={onClose}>{t("common.cancel")}</button>
            <button className="primary" type="submit" disabled={busy}>{t(action)}</button>
          </div>
        </form>
      </div>
    </Portal>
  );
}
