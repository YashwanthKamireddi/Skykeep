/**
 * Add Connection, in three steps, one button forward each: which AI app, what it can use, then
 * its setup. The setup is shown once — its key is kept nowhere but as a hash (connections.rs) —
 * and Skykeep never writes another app's files (platform.md §2.3): the person pastes it where
 * that app reads it, in plain numbered steps for each app, and the sheet waits for the app's
 * first request to say it is connected. It can be closed at any time; the row then reads "Not
 * used yet".
 */
import { useEffect, useRef, useState } from "react";
import { Check, CircleCheck } from "lucide-react";
import { Portal } from "./Portal";
import { Picker } from "./Picker";
import { Spinner } from "./Spinner";
import { SERVICE_ICONS } from "./serviceIcons";
import { useModalFocus } from "../lib/focus";
import { copyText } from "../lib/clipboard";
import { onWindows } from "../lib/platform";
import { useI18n, type Key } from "../lib/i18n";
import { useInUse } from "../lib/inUse";
import { LEVELS, SERVICES, connectionsApi, type Connection, type Level, type Service, type Setup } from "../lib/connections";
import { said } from "../lib/connectionWords";

type AppId = "claudeDesktop" | "claudeCode" | "cursor" | "lmStudio" | "other";

/** The AI apps a setup is written out for, by their own names (never translated); "other" is
 *  any app that takes an MCP server. `short` is the name a new connection starts with, `called`
 *  what the steps call the app (Claude Desktop's window is "Claude"), and `servers` whose
 *  servers what it reads goes to — none for LM Studio, whose models run here. */
const APPS: { id: AppId; name: string | null; short: string; called: string | null; servers: string | null }[] = [
  { id: "claudeDesktop", name: "Claude Desktop", short: "Claude", called: "Claude", servers: "Claude" },
  { id: "claudeCode", name: "Claude Code", short: "Claude Code", called: "Claude Code", servers: "Claude" },
  { id: "cursor", name: "Cursor", short: "Cursor", called: "Cursor", servers: "Cursor" },
  { id: "lmStudio", name: "LM Studio", short: "LM Studio", called: "LM Studio", servers: null },
  { id: "other", name: null, short: "", called: null, servers: null },
];

/** Where each app keeps its servers, on this system (each app's own documentation). */
const FILES: Partial<Record<AppId, string>> = onWindows
  ? {
      claudeDesktop: "%APPDATA%\\Claude\\claude_desktop_config.json",
      cursor: "%USERPROFILE%\\.cursor\\mcp.json",
      lmStudio: "%USERPROFILE%\\.lmstudio\\mcp.json",
    }
  : { claudeDesktop: "~/.config/Claude/claude_desktop_config.json", cursor: "~/.cursor/mcp.json", lmStudio: "~/.lmstudio/mcp.json" };

/** Each app's steps, in order; the setup is shown under the second. */
const STEPS: Record<AppId, [Key, Key, Key]> = {
  claudeDesktop: ["connections.addSheet.claudeDesktop1", "connections.addSheet.paste", "connections.addSheet.claudeDesktop3"],
  claudeCode: ["connections.addSheet.claudeCode1", "connections.addSheet.claudeCode2", "connections.addSheet.claudeCode3"],
  cursor: ["connections.addSheet.cursor1", "connections.addSheet.paste", "connections.addSheet.cursor3"],
  lmStudio: ["connections.addSheet.lmStudio1", "connections.addSheet.paste", "connections.addSheet.lmStudio3"],
  other: ["connections.addSheet.other1", "connections.addSheet.other2", "connections.addSheet.other3"],
};

type Step = "app" | "access" | "setup";

export function AddSheet({
  initialName,
  connections,
  onClose,
}: {
  /** A name to start from (Add Again, for a removed app still trying its old setup). */
  initialName?: string;
  /** The connections as the pane last read them: the new one's first use shows there. */
  connections: Connection[];
  onClose: () => void;
}) {
  const { t, appName } = useI18n();
  const sheetRef = useRef<HTMLDivElement | null>(null);
  const titleRef = useRef<HTMLHeadingElement | null>(null);
  useModalFocus(sheetRef);
  const [step, setStep] = useState<Step>("app");
  const [app, setApp] = useState<AppId>("claudeDesktop");
  const [name, setName] = useState(initialName ?? "Claude");
  // A name the person typed is theirs: choosing another app no longer replaces it.
  const named = useRef(Boolean(initialName));
  const [levels, setLevels] = useState<Record<Service, Level>>({ notes: "off", reminders: "off", calendar: "off", contacts: "off" });
  const [made, setMade] = useState<{ connection: Connection; setup: Setup; failed: string | null } | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const inUse = useInUse();

  // Each step opens on its title, so a screen reader says where it is and Tab starts there.
  const first = useRef(true);
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    titleRef.current?.focus({ preventScroll: true });
  }, [step]);
  useEffect(() => {
    if (!copied) return undefined;
    const id = window.setTimeout(() => setCopied(false), 2000);
    return () => window.clearTimeout(id);
  }, [copied]);

  const choose = (id: AppId) => {
    setApp(id);
    if (!named.current) setName(APPS.find((a) => a.id === id)!.short);
  };
  const trimmed = name.trim();
  const chosen = APPS.find((a) => a.id === app)!;
  // The app's own name where the steps speak of it; another app by the name it was given.
  const appCalled = chosen.called ?? trimmed;

  const connect = async () => {
    setBusy(true);
    setProblem(null);
    let added: { connection: Connection; setup: Setup };
    try {
      added = await connectionsApi.add(trimmed);
    } catch (e) {
      setProblem(said(e));
      setBusy(false);
      return;
    }
    // The connection and its key exist now: whatever else happens, its setup is shown.
    let failed: string | null = null;
    for (const s of SERVICES) {
      if (levels[s] === "off") continue;
      try {
        await connectionsApi.setLevel(added.connection.id, s, levels[s]);
      } catch (e) {
        if (failed === null) failed = said(e);
      }
    }
    setMade({ ...added, failed });
    setBusy(false);
    setStep("setup");
  };

  const id = made?.connection.id;
  const connected = Boolean(
    id && (inUse.some((a) => a.clientId === id) || connections.some((c) => c.id === id && c.lastUsedAt !== null)),
  );
  const snippet = made ? (app === "claudeCode" ? made.setup.claudeCode : made.setup.json) : "";
  const file = app === "claudeDesktop" || app === "lmStudio" ? FILES[app] : undefined;

  // Arrows move the choice through the apps, as in any group of radio buttons.
  const onAppKey = (e: React.KeyboardEvent) => {
    const by = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key];
    if (!by) return;
    e.preventDefault();
    const at = APPS.findIndex((a) => a.id === app);
    const next = APPS[(at + by + APPS.length) % APPS.length];
    choose(next.id);
    sheetRef.current?.querySelector<HTMLElement>(`[data-app="${next.id}"]`)?.focus();
  };

  return (
    <Portal>
      {/* A click outside puts the first two steps away; once the setup is shown — shown only
          once — only Done or Escape does. */}
      <div className="modal-veil" onClick={step === "setup" ? undefined : onClose}>
        <div
          ref={sheetRef}
          className="modal-sheet connect-add"
          role="dialog"
          aria-modal="true"
          aria-labelledby="connect-add-title"
          onClick={(e) => e.stopPropagation()}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              e.stopPropagation();
              onClose();
            }
          }}
        >
          {step === "app" && (
            <>
              <h2 id="connect-add-title" ref={titleRef} tabIndex={-1}>
                {t("connections.addSheet.appTitle")}
              </h2>
              <div className="connect-add-body">
                <div className="settings-group connect-apps" role="radiogroup" aria-labelledby="connect-add-title" onKeyDown={onAppKey}>
                  {APPS.map((a) => (
                    <button
                      key={a.id}
                      type="button"
                      role="radio"
                      data-app={a.id}
                      aria-checked={app === a.id}
                      tabIndex={app === a.id ? 0 : -1}
                      autoFocus={app === a.id}
                      className="settings-row connect-app"
                      onClick={() => choose(a.id)}
                    >
                      <span className="settings-label settings-stack">
                        {a.name ?? t("connections.addSheet.other")}
                        {a.id === "other" && <span className="settings-hint">{t("connections.addSheet.otherHint")}</span>}
                      </span>
                      <Check className="connect-check" size={16} strokeWidth={2.4} aria-hidden="true" />
                    </button>
                  ))}
                </div>
                <div className="connect-field">
                  <label className="connect-field-label" htmlFor="connect-add-name">
                    {t("connections.addSheet.name")}
                  </label>
                  <input
                    id="connect-add-name"
                    aria-describedby="connect-add-name-hint"
                    className="field"
                    value={name}
                    maxLength={60}
                    spellCheck={false}
                    placeholder={t("connections.addSheet.namePlaceholder")}
                    onChange={(e) => {
                      named.current = true;
                      setName(e.target.value);
                    }}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && trimmed) setStep("access");
                    }}
                  />
                  <span id="connect-add-name-hint" className="connect-field-hint">
                    {t("connections.addSheet.nameHint")}
                  </span>
                </div>
              </div>
              <div className="sheet-actions">
                <button className="quiet" onClick={onClose}>
                  {t("common.cancel")}
                </button>
                <button className="primary" disabled={!trimmed} onClick={() => setStep("access")}>
                  {t("connections.addSheet.continue")}
                </button>
              </div>
            </>
          )}
          {step === "access" && (
            <>
              <h2 id="connect-add-title" ref={titleRef} tabIndex={-1}>
                {t("connections.addSheet.accessTitle", { name: trimmed })}
              </h2>
              <div className="connect-add-body">
                <div className="settings-group">
                  {SERVICES.map((s) => {
                    const service = appName(s) ?? s;
                    return (
                      <div className="settings-row" key={s}>
                        <img className="prefs-app-icon" src={SERVICE_ICONS[s]} alt="" draggable={false} />
                        <span className="settings-label settings-stack">
                          {service}
                          <span className="settings-hint">{t(`connections.meaning.${levels[s]}`, { things: t(`connections.things.${s}`) })}</span>
                        </span>
                        <Picker
                          className="connect-level"
                          label={t("connections.accessFor", { service })}
                          value={levels[s]}
                          options={LEVELS.map((l) => ({ value: l, label: t(`connections.level.${l}`) }))}
                          onChange={(v) => setLevels((was) => ({ ...was, [s]: v as Level }))}
                        />
                      </div>
                    );
                  })}
                </div>
                <p className="connect-note">{t("connections.lockedNotes")}</p>
                <p className="connect-note">
                  {chosen.servers
                    ? t("connections.addSheet.privacyCloud", { app: chosen.servers })
                    : app === "lmStudio"
                      ? t("connections.addSheet.privacyLocal")
                      : t("connections.addSheet.privacyOther")}
                </p>
                {problem && (
                  <p className="connect-problem" role="alert">
                    {problem}
                  </p>
                )}
              </div>
              <div className="sheet-actions">
                <button className="quiet" onClick={() => setStep("app")} disabled={busy}>
                  {t("connections.addSheet.back")}
                </button>
                <button className="primary" disabled={busy} onClick={() => void connect()}>
                  {t("connections.addSheet.connect")}
                </button>
              </div>
            </>
          )}
          {step === "setup" && made && (
            <>
              <h2 id="connect-add-title" ref={titleRef} tabIndex={-1}>
                {t("connections.addSheet.setupTitle", { name: made.connection.name })}
              </h2>
              <div className="connect-add-body">
                <ol className="connect-steps">
                  {STEPS[app].map((key, i) => (
                    <li key={key}>
                      <span>{t(key, { path: FILES[app] ?? "" })}</span>
                      {i === 1 && (
                        <div className="connect-setup">
                          <pre className={`connect-code${app === "claudeCode" ? " is-line" : ""}`} tabIndex={0} aria-label={t("connections.addSheet.setupLabel")}>
                            {snippet}
                          </pre>
                          <div className="connect-copy">
                            <button
                              className="quiet"
                              onClick={() =>
                                void copyText(snippet).then((done) => {
                                  if (done) setCopied(true);
                                  else setProblem(t("connections.addSheet.copyFailed"));
                                })
                              }
                            >
                              {copied ? t("connections.addSheet.copied") : t("connections.addSheet.copy")}
                            </button>
                            <span className="connect-field-hint">{t("connections.addSheet.oneTime")}</span>
                            <span className="visually-hidden" role="status">
                              {copied ? t("connections.addSheet.copied") : ""}
                            </span>
                          </div>
                        </div>
                      )}
                    </li>
                  ))}
                </ol>
                {file && <p className="connect-note">{t("connections.addSheet.file", { path: file })}</p>}
                {(made.failed || problem) && (
                  <p className="connect-problem" role="alert">
                    {made.failed ? t("connections.addSheet.levelsFailed", { reason: made.failed, name: made.connection.name }) : problem}
                  </p>
                )}
                <div className={`connect-wait${connected ? " is-done" : ""}`} role="status">
                  {connected ? (
                    <CircleCheck size={16} strokeWidth={2} aria-hidden="true" className="connect-done-glyph" />
                  ) : (
                    <Spinner small />
                  )}
                  <span className="connect-wait-text">
                    <span>
                      {connected
                        ? t("connections.addSheet.connected", { name: made.connection.name })
                        : t("connections.addSheet.waiting", { name: made.connection.name })}
                    </span>
                    {!connected && <span className="connect-field-hint">{t("connections.addSheet.waitingHint", { app: appCalled })}</span>}
                  </span>
                </div>
              </div>
              <div className="sheet-actions">
                <button className="primary" onClick={onClose}>
                  {t("common.done")}
                </button>
              </div>
            </>
          )}
        </div>
      </div>
    </Portal>
  );
}
