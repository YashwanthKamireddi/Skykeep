/**
 * Add Connection, in three steps, one button forward each: which AI app, what it can use, then
 * its setup. The setup is shown once — its key is kept nowhere but as a hash (connections.rs) —
 * and Skykeep never writes another app's files (platform.md §2.3): the person pastes it where
 * that app reads it, in plain numbered steps for each app, and the sheet waits for the app's
 * first request to say it is connected. It can be closed at any time; the row then reads "Not
 * used yet".
 */
import { useEffect, useRef, useState } from "react";
import { Check, CircleCheck, Copy } from "lucide-react";
import { icon } from "./icon";
import { Portal } from "./Portal";
import { Picker } from "./Picker";
import { Spinner } from "./Spinner";
import { SERVICE_ICONS } from "./serviceIcons";
import { useModalFocus } from "../lib/focus";
import { copyText } from "../lib/clipboard";
import { onWindows } from "../lib/platform";
import { useI18n, type Key } from "../lib/i18n";
import { useInUse } from "../lib/inUse";
import { SERVICES, connectionsApi, levelsFor, type Connection, type Level, type Service, type Setup } from "../lib/connections";
import { said } from "../lib/connectionWords";

type AppId = "claudeCode" | "claudeDesktop" | "codex" | "cursor" | "gemini" | "lmStudio" | "vscode" | "other";

/** The AI apps a setup is written out for, by their own names (never translated), in
 *  alphabetical order with none chosen at first: Skykeep favours no maker. "other" is any app
 *  that takes an MCP server. `short` is the name a connection gets, `called` what the steps call
 *  the app (Claude Desktop's window is "Claude"), and `servers` the company whose servers what it
 *  reads goes to — none where that depends on the model chosen (LM Studio's run here; VS Code's
 *  are whichever the person picks). Each setup was checked against the app's own documentation
 *  or source (16 Dec 2026). */
const APPS: { id: AppId; name: string | null; short: string; called: string | null; servers: string | null }[] = [
  { id: "claudeCode", name: "Claude Code", short: "Claude Code", called: "Claude Code", servers: "Anthropic" },
  { id: "claudeDesktop", name: "Claude Desktop", short: "Claude", called: "Claude", servers: "Anthropic" },
  { id: "codex", name: "Codex", short: "Codex", called: "Codex", servers: "OpenAI" },
  { id: "cursor", name: "Cursor", short: "Cursor", called: "Cursor", servers: "Cursor" },
  { id: "gemini", name: "Gemini CLI", short: "Gemini CLI", called: "Gemini CLI", servers: "Google" },
  { id: "lmStudio", name: "LM Studio", short: "LM Studio", called: "LM Studio", servers: null },
  { id: "vscode", name: "VS Code", short: "VS Code", called: "VS Code", servers: null },
  { id: "other", name: null, short: "", called: null, servers: null },
];

/** The apps set up by one command in a terminal, rather than a setup pasted into a file. */
const COMMAND_APPS: ReadonlySet<AppId> = new Set(["claudeCode", "codex", "gemini"]);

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
  codex: ["connections.addSheet.claudeCode1", "connections.addSheet.claudeCode2", "connections.addSheet.codex3"],
  gemini: ["connections.addSheet.claudeCode1", "connections.addSheet.claudeCode2", "connections.addSheet.gemini3"],
  vscode: ["connections.addSheet.vscode1", "connections.addSheet.vscodePaste", "connections.addSheet.vscode3"],
  cursor: ["connections.addSheet.cursor1", "connections.addSheet.paste", "connections.addSheet.cursor3"],
  lmStudio: ["connections.addSheet.lmStudio1", "connections.addSheet.paste", "connections.addSheet.lmStudio3"],
  other: ["connections.addSheet.other1", "connections.addSheet.other2", "connections.addSheet.other3"],
};

type Step = "app" | "access" | "setup";

/** JSON as a person writes it: a list of plain values on one line (`"args": ["mcp"]`), not one
 *  value a line, so every line fits the card. Only whitespace changes: it is the same JSON. */
function tidy(json: string): string {
  return json.replace(/\[\s*\n([^[\]{}]*?)\n\s*\]/g, (_, inner: string) => `[${inner.split("\n").map((l) => l.trim()).join(" ")}]`);
}

/** A key as the screen shows it: its first characters and its last four, the rest hidden. Only
 *  the copy holds it whole: a screenshot or a screen share of the sheet gives nothing away. */
function maskKey(key: string): string {
  return key.length <= 14 ? "•".repeat(key.length) : `${key.slice(0, 9)}${"•".repeat(8)}${key.slice(-4)}`;
}

/** A setup to copy, as a code card: the words wrapped (never a sideways scroll), the key masked,
 *  and Copy on the card's own top bar, ticked once it is done, so it never covers a line.
 *  `line`: one command line. */
function CodeBlock({
  text,
  shown,
  line,
  label,
  copied,
  copyLabel,
  copiedLabel,
  onCopied,
}: {
  text: string;
  shown: string;
  line: boolean;
  label: string;
  copied: boolean;
  copyLabel: string;
  copiedLabel: string;
  onCopied: (done: boolean) => void;
}) {
  return (
    <div className={`connect-codecard${line ? " is-line" : ""}`}>
      <div className="connect-codebar">
        <button
          type="button"
          className={`connect-copy-button${copied ? " is-done" : ""}`}
          onClick={() => void copyText(text).then(onCopied)}
        >
          {copied ? <Check {...icon("sm")} aria-hidden="true" /> : <Copy {...icon("sm")} aria-hidden="true" />}
          <span>{copied ? copiedLabel : copyLabel}</span>
        </button>
      </div>
      <pre className="connect-code" tabIndex={0} aria-label={label}>
        {line && (
          <span className="connect-prompt" aria-hidden="true">
            ${" "}
          </span>
        )}
        {shown}
      </pre>
      <span className="visually-hidden" role="status">
        {copied ? copiedLabel : ""}
      </span>
    </div>
  );
}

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
  const [app, setApp] = useState<AppId | null>(null);
  const [name, setName] = useState(initialName ?? "");
  // A name the person typed is theirs: choosing another app no longer replaces it.
  const named = useRef(Boolean(initialName));
  const [levels, setLevels] = useState<Record<Service, Level>>({ notes: "off", reminders: "off", calendar: "off", contacts: "off", drive: "off", photos: "off" });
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
  const chosen = APPS.find((a) => a.id === app) ?? null;
  // The app's own name where the steps speak of it; another app by the name it was given.
  const appCalled = chosen?.called ?? trimmed;
  // A known app is named for itself; only another app is named by the person.
  const ready = chosen !== null && Boolean(trimmed);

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
  const snippet = !made
    ? ""
    : app === "claudeCode"
      ? made.setup.claudeCode
      : app === "codex"
        ? made.setup.codex
        : app === "gemini"
          ? made.setup.gemini
          : app === "vscode"
            ? tidy(made.setup.vscode)
            : tidy(made.setup.json);
  const secret = made ? (Object.values(made.setup.env)[0] ?? "") : "";
  const file = app === "claudeDesktop" || app === "lmStudio" ? FILES[app] : undefined;
  const command = app !== null && COMMAND_APPS.has(app);

  // Arrows move the choice through the apps, as in any group of radio buttons.
  const onAppKey = (e: React.KeyboardEvent) => {
    const by = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key];
    if (!by) return;
    e.preventDefault();
    const at = APPS.findIndex((a) => a.id === app);
    // Nothing chosen yet: the first arrow chooses the first (or, going up, the last).
    const next = at < 0 ? APPS[by > 0 ? 0 : APPS.length - 1] : APPS[(at + by + APPS.length) % APPS.length];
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
                      tabIndex={app === a.id || (app === null && a.id === APPS[0].id) ? 0 : -1}
                      autoFocus={app === null ? a.id === APPS[0].id : app === a.id}
                      className="settings-row connect-app"
                      onClick={() => choose(a.id)}
                    >
                      <span className="settings-label settings-stack">
                        {a.name ?? t("connections.addSheet.other")}
                        {a.id === "other" && <span className="settings-hint">{t("connections.addSheet.otherHint")}</span>}
                      </span>
                      <Check {...icon("md")} className="connect-check" aria-hidden="true" />
                    </button>
                  ))}
                </div>
                {/* Another app is named by the person; so is one added again under its old name. */}
                {(app === "other" || initialName) && (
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
                    autoFocus
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && ready) setStep("access");
                    }}
                  />
                  <span id="connect-add-name-hint" className="connect-field-hint">
                    {t("connections.addSheet.nameHint")}
                  </span>
                </div>
                )}
              </div>
              <div className="sheet-actions">
                <button className="quiet" onClick={onClose}>
                  {t("common.cancel")}
                </button>
                <button className="primary" disabled={!ready} onClick={() => setStep("access")}>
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
                          options={levelsFor(s).map((l) => ({ value: l, label: t(`connections.level.${l}`) }))}
                          onChange={(v) => setLevels((was) => ({ ...was, [s]: v as Level }))}
                        />
                      </div>
                    );
                  })}
                </div>
                <p className="connect-note">{t("connections.lockedNotes")}</p>
                <p className="connect-note">
                  {chosen?.servers
                    ? t("connections.addSheet.privacyCloud", { app: appCalled, company: chosen.servers })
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
          {step === "setup" && made && app && (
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
                          <CodeBlock
                            text={snippet}
                            shown={secret ? snippet.split(secret).join(maskKey(secret)) : snippet}
                            line={command}
                            label={t("connections.addSheet.setupLabel")}
                            onCopied={(done) => (done ? setCopied(true) : setProblem(t("connections.addSheet.copyFailed")))}
                            copied={copied}
                            copyLabel={t("connections.addSheet.copy")}
                            copiedLabel={t("connections.addSheet.copied")}
                          />
                          <span className="connect-field-hint">{t("connections.addSheet.oneTime")}</span>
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
                    <CircleCheck {...icon("md")} aria-hidden="true" className="connect-done-glyph" />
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
