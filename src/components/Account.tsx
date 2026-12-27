import { useEffect, useRef, useState } from "react";
import { RotateCw, TriangleAlert } from "lucide-react";
import { icon } from "./icon";
import { Face } from "./Face";
import { api, contactPhotoSrc, type AccountInfo, type SyncApp } from "../lib/ipc";

/**
 * Whether the session lasts only as long as Skykeep runs — no keyring would keep it. Asked
 * again after every update, which is when the session is written again.
 */
export function useNotKept(): boolean {
  const { report } = useSync();
  const [notKept, setNotKept] = useState(false);
  useEffect(() => {
    let live = true;
    api.status().then((s) => live && setNotKept(!!s.notKept), () => {});
    return () => {
      live = false;
    };
  }, [report]);
  return notKept;
}
import { useServiceState, useSync } from "../lib/sync";
import { useI18n } from "../lib/i18n";
import { shortFailure } from "../lib/failureWords";

/** "Asha Rao" → "AR"; an address → its first letter. */
function initialsOf(name: string): string {
  const words = name.split(/[\s@._-]+/).filter(Boolean);
  if (words.length === 0) return "";
  if (name.includes("@") || words.length === 1) return words[0][0]!.toUpperCase();
  return (words[0][0]! + words[words.length - 1][0]!).toUpperCase();
}

/**
 * The account's picture: the photo on the person's own card, as Apple shows it; their
 * initials on Apple's grey disc where there is none, or until it has loaded.
 */
export function AccountAvatar({ account, large }: { account: AccountInfo | null; large?: boolean }) {
  const initials = initialsOf(account?.name ?? account?.email ?? "");
  return (
    <span className={`account-avatar${large ? " is-large" : ""}`} aria-hidden="true">
      <Face src={account?.photoContact ? contactPhotoSrc(account.photoContact) : null} initials={initials} />
    </span>
  );
}

/** The app whose window this is: its sync service and its name. */
type FooterApp = { service: string; name: string };

/**
 * What goes wrong with an app's sync, said at the foot of its sidebar only while it is wrong, as
 * a Mac's apps say nothing of their account until something needs attention. The account
 * footer that stood there in every app repeated "Updated just now" six times; this is what is
 * left of it: the app's update that failed, in red, with a button to try again, or a sign-in
 * that no keyring keeps. Its words open Settings in Skykeep's window, where the whole account
 * is. A session Apple signed out is said by a toast over the content (App.tsx).
 */
export function SyncTrouble({ onOpen, app }: { onOpen: () => void; app: FooterApp | null }) {
  const words = useI18n();
  const { t } = words;
  const { refreshService } = useSync();
  const notKept = useNotKept();
  const own = useServiceState(app?.service ?? "");
  const failed = app !== null && own.failure !== null && !own.working;
  const full = failed && app ? t("sync.appFailed", { name: app.name, reason: own.failure ?? "" }) : "";
  // Said aloud, politely, the moment an update newly fails; the routine updates that pass are
  // left unsaid, so a line every few minutes never talks over what is being read.
  const [said, setSaid] = useState("");
  const was = useRef(failed);
  useEffect(() => {
    if (failed && !was.current) setSaid(full);
    was.current = failed;
  }, [failed, full]);
  // Turned off in Settings' Apps Using iCloud: one quiet line, and the way to turn it on here.
  if (own.off && app) {
    return (
      <div className="sync-trouble is-off">
        <span className="sync-trouble-line">{t("sync.off")}</span>
        <button
          className="quiet small"
          onClick={() => void api.syncAppSet(app.service as SyncApp, true).catch(() => {})}
          aria-label={`${t("sync.turnOn")}: ${app.name}`}
        >
          {t("sync.turnOn")}
        </button>
      </div>
    );
  }
  if (!failed && !notKept) return <span className="visually-hidden" role="status">{said}</span>;
  const line = failed ? shortFailure(words, own.failureKind, own.failure) : t("account.notSaved");
  return (
    <div className="sync-trouble">
      <span className="visually-hidden" role="status">{said}</span>
      <button className="sync-trouble-line" onClick={onOpen} title={failed ? full : t("account.notKeptNotice")}>
        <TriangleAlert {...icon("sm")} aria-hidden="true" />
        <span>{line}</span>
      </button>
      {failed && app && (
        <button
          className="icon-button small round"
          onClick={() => void refreshService(app.service, true)}
          title={t("library.tryAgain")}
          aria-label={`${t("library.tryAgain")}. ${full}`}
        >
          <RotateCw {...icon("sm")} aria-hidden="true" />
        </button>
      )}
    </div>
  );
}
