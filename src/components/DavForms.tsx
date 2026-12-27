import { useEffect, useRef, useState } from "react";
import { useI18n } from "../lib/i18n";
import { composing } from "../lib/keys";
import { PasswordField } from "./PasswordField";
import { davApi, messageOf, type DavAccount } from "../lib/ipc";

/**
 * Adding an account other than iCloud, in the sidebar where its calendars or contacts will be:
 * Calendar adds CalDAV accounts, Contacts CardDAV ones (`contacts`). One account signed in to
 * from both is one account, showing both.
 */

/**
 * Set Up Nextcloud Server, the preset under Add CalDAV (or CardDAV) Account: only the server's
 * address. Nextcloud's own page opens in the browser, where the person approves Skykeep behind
 * whatever sign-in they have set up; the rest is found by asking the server. Skykeep never sees
 * their password, only an app password for itself.
 */
export function NextcloudForm({ initial, leaving, contacts = false, onDone, onCancel }: {
  initial?: string;
  /** What the button that leaves this panel says. */
  leaving: string;
  /** Signing in from Contacts: the account shows its contacts. */
  contacts?: boolean;
  onDone: (account: DavAccount) => void;
  onCancel: () => void;
}) {
  const { t } = useI18n();
  const [server, setServer] = useState(initial ?? "");
  const [busy, setBusy] = useState(false);
  const [waiting, setWaiting] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const here = useRef(true);
  useEffect(() => {
    here.current = true;
    return () => { here.current = false; };
  }, []);
  const begin = () => {
    if (!server.trim() || busy || waiting) return;
    setBusy(true);
    setProblem(null);
    davApi.nextcloudBegin(server.trim()).then(
      () => {
        if (!here.current) return;
        setBusy(false);
        setWaiting(true);
        davApi.nextcloudFinish(contacts).then(
          (account) => { if (here.current) onDone(account); },
          (err) => {
            if (!here.current || messageOf(err) === "cancelled") return;
            setWaiting(false);
            setProblem(messageOf(err));
          },
        );
      },
      (err) => {
        if (!here.current) return;
        setBusy(false);
        setProblem(messageOf(err));
      },
    );
  };
  const cancel = () => {
    void davApi.nextcloudCancel();
    onCancel();
  };
  return (
    <form
      className="cx-subscribe"
      aria-label={t("calendar.setUpNextcloud")}
      onSubmit={(e) => { e.preventDefault(); begin(); }}
      onKeyDown={(e) => {
        if (composing(e)) return;
        if (e.key === "Escape") {
          e.stopPropagation();
          cancel();
        }
      }}
    >
      <label className="cx-subscribe-label" htmlFor="cx-nextcloud-server">{t("ui.setUpANextcloudServer")}</label>
      {waiting ? (
        <p className="cx-subscribe-note" role="status">
          {t("calendar.approveInBrowser")}
        </p>
      ) : (
        <>
          <input
            id="cx-nextcloud-server"
            className="field"
            type="text"
            inputMode="url"
            placeholder="cloud.example.org"
            autoFocus
            spellCheck={false}
            autoCapitalize="off"
            value={server}
            disabled={busy}
            onChange={(e) => { setServer(e.target.value); setProblem(null); }}
          />
          {problem ? (
            <p className="cx-subscribe-note is-problem" role="alert">{problem}</p>
          ) : (
            <p className="cx-subscribe-note">{contacts ? t("contacts.nextcloudFindsContacts") : t("ui.youLlSignInOnYourNextcloudSOwnPageSkykeepFindsYo")}</p>
          )}
        </>
      )}
      <div className={waiting ? "cx-subscribe-actions is-full" : "cx-subscribe-actions"}>
        <button type="button" className="quiet" onClick={cancel}>{waiting ? t("common.cancel") : leaving}</button>
        {waiting ? (
          <button type="button" className="quiet" onClick={() => { void davApi.nextcloudReopen().catch((err) => setProblem(messageOf(err))); }}>{t("ui.openPageAgain")}</button>
        ) : (
          <button type="submit" className="primary" disabled={!server.trim() || busy} aria-busy={busy}>{t("ui.continue")}</button>
        )}
      </div>
    </form>
  );
}

/**
 * Add CalDAV Account, or in Contacts Add CardDAV Account: a server by its address, username and
 * password. Under it, the servers Skykeep can set up by itself from less than that, and in
 * Contacts the accounts already added in Calendar, which show their contacts with one click.
 */
export function DavServerForm({ contacts = false, known = [], onNextcloud, onDone, onCancel }: {
  contacts?: boolean;
  /** Accounts already added that do not show contacts yet (Contacts only). */
  known?: DavAccount[];
  onNextcloud: () => void;
  onDone: (account: DavAccount) => void;
  onCancel: () => void;
}) {
  const { t } = useI18n();
  const [server, setServer] = useState("");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const ready = Boolean(server.trim() && username.trim() && password) && !busy;
  const settle = (asked: Promise<DavAccount>) => {
    setBusy(true);
    setProblem(null);
    asked.then(
      (account) => onDone(account),
      (err) => {
        setBusy(false);
        setProblem(messageOf(err));
      },
    );
  };
  const kind = contacts ? t("contacts.addCardDav") : t("calendar.addCalDav");
  return (
    <form
      className="cx-subscribe"
      aria-label={kind}
      onSubmit={(e) => {
        e.preventDefault();
        if (!ready) return;
        settle((contacts ? davApi.carddavAdd : davApi.caldavAdd)(server.trim(), username.trim(), password));
      }}
      onKeyDown={(e) => {
        if (composing(e)) return;
        if (e.key === "Escape") {
          e.stopPropagation();
          onCancel();
        }
      }}
    >
      <label className="cx-subscribe-label" htmlFor="cx-caldav-server">{contacts ? t("contacts.addACardDavAccount") : t("ui.addACalDAVAccount")}</label>
      <input id="cx-caldav-server" className="field" type="text" inputMode="url" placeholder={contacts ? "contacts.example.org" : "calendar.example.org"} aria-label={t("ui.server")} autoFocus spellCheck={false} autoCapitalize="off" value={server} disabled={busy} onChange={(e) => { setServer(e.target.value); setProblem(null); }} />
      <input className="field" type="text" placeholder={t("ui.username")} aria-label={t("ui.username")} spellCheck={false} autoCapitalize="off" autoComplete="off" value={username} disabled={busy} onChange={(e) => { setUsername(e.target.value); setProblem(null); }} />
      <PasswordField className="field" placeholder={t("ui.password")} aria-label={t("ui.password")} autoComplete="off" value={password} disabled={busy} onChange={(e) => { setPassword(e.target.value); setProblem(null); }} />
      {problem ? (
        <p className="cx-subscribe-note is-problem" role="alert">{problem}</p>
      ) : (
        <p className="cx-subscribe-note">{t("ui.thePasswordIsKeptInYourSystemSKeyringAndOnlyEver")}</p>
      )}
      <div className="cx-subscribe-actions">
        <button type="button" className="quiet" onClick={onCancel}>{t("ui.cancel")}</button>
        <button type="submit" className="primary" disabled={!ready} aria-busy={busy}>{t("ui.add")}</button>
      </div>
      <div className="cx-subscribe-presets" role="group" aria-label={t("ui.preconfiguredServers")}>
        <span className="cx-subscribe-note">{t("ui.preconfigured")}</span>
        <button type="button" className="quiet" disabled={busy} onClick={onNextcloud}>{t("ui.nextcloudServer")}</button>
      </div>
      {known.length > 0 && (
        <div className="cx-subscribe-presets" role="group" aria-label={t("contacts.addedInCalendar")}>
          <span className="cx-subscribe-note">{t("contacts.addedInCalendar")}</span>
          {known.map((a) => (
            <button key={a.id} type="button" className="quiet" disabled={busy} onClick={() => settle(davApi.showContacts(a.id))}>
              {a.title}
            </button>
          ))}
        </div>
      )}
    </form>
  );
}
