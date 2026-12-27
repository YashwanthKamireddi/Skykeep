/**
 * Settings › Connections (docs/research/2026-12-12/ux-teardown.md, part A): the apps on this
 * computer that use the person's iCloud through Skykeep, what each may use, and everything each
 * one did. A pane of grouped rows, as System Settings lists apps in Privacy: one row per app,
 * a page per app pushed in place with a way back, and Activity — every change in a plain
 * sentence with where it stands and an Undo that says honestly what it can do.
 *
 * Every row says its state in words (colour is never the only sign). What is shown is what the
 * broker enforces: levels, Ask First and Limits are read back from it after every change, and a
 * change it refuses goes back to what it was, with its reason.
 */
import { useCallback, useEffect, useId, useMemo, useRef, useState, type ReactNode } from "react";
import { Check, ChevronLeft, ChevronRight, Copy, Lock, TriangleAlert } from "lucide-react";
import { icon } from "./icon";
import { listen } from "@tauri-apps/api/event";
import { ConfirmSheet } from "./Confirm";
import { Picker } from "./Picker";
import { toast, useErrorToast } from "./Toast";
import { AddSheet } from "./ConnectionAdd";
import { servicesSaid } from "./InUse";
import { useI18n, type Words } from "../lib/i18n";
import { api, SYNCED } from "../lib/ipc";
import { useInUse, useTick } from "../lib/inUse";
import { copyText } from "../lib/clipboard";
import {
  CHANGED,
  DAV_LEVELS,
  LEVELS,
  SERVICES,
  coalesced,
  connectionsApi,
  levelOf,
  showApproval,
  useWaiting,
  type ActivityLine,
  type Connection,
  type ConnectionsPage,
  type DavStatus,
  type Level,
  type Service,
} from "../lib/connections";
import { cardTitle, lineSaid, said } from "../lib/connectionWords";
import { SERVICE_ICONS } from "./serviceIcons";
import "../styles/connections.css";

/** The outbox's word for a change it has sent on (outbox.rs CHANGED): a write's state moved. */
const OUTBOX_CHANGED = "quince://outbox-changed";

/** How long ago, as the row says it at `now` (ms): "Used 4 min ago". */
function usedSaid(at: number | null, t: Words["t"], now: number): string {
  if (at === null) return t("connections.notUsedYet");
  const seconds = Math.max(0, Math.floor(now / 1000) - at);
  if (seconds < 60) return t("connections.usedJustNow");
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return t("connections.usedMinAgo", { count: minutes });
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return t("connections.usedHrAgo", { count: hours });
  const days = Math.floor(hours / 24);
  return days === 1 ? t("connections.usedYesterday") : t("connections.usedDaysAgo", { count: days });
}

/** The local midnight that began the day of `at` (seconds), in ms. */
const dayStart = (at: number) => new Date(at * 1000).setHours(0, 0, 0, 0);

/** "Today", "Yesterday" or the date, as a list of the past groups its days, on the day of
 *  `now` (ms). */
function daySaid({ t, dateText }: Words, at: number, now: number): string {
  const today = new Date(now).setHours(0, 0, 0, 0);
  const day = dayStart(at);
  if (day === today) return t("connections.today");
  if (today - day <= 86_400_000 * 1.5) return t("connections.yesterday");
  return dateText(new Date(at * 1000), { weekday: "short", day: "numeric", month: "short" });
}

const timeSaid = ({ timeText }: Words, at: number) => timeText(new Date(at * 1000), { hour: "numeric", minute: "2-digit" });

/** A connection's mark: its first letter on a plain tile. Skykeep has no picture of another
 *  app and fetches none, so none is pretended. */
function Mark({ name, large }: { name: string; large?: boolean }) {
  const { lang } = useI18n();
  const letter = [...name.trim()][0]?.toLocaleUpperCase(lang) ?? "?";
  return (
    <span className={`connect-mark${large ? " is-large" : ""}`} aria-hidden="true">
      {letter}
    </span>
  );
}

/** Whether a removed connection's app still tries its old setup lately (as of `now`, ms):
 *  worth saying, so the person knows why that app can't reach Skykeep. */
const stillTried = (c: Connection, now: number) =>
  c.removedAt !== null && c.oldKeyAt !== null && c.oldKeyAt > c.removedAt && now / 1000 - c.oldKeyAt < 30 * 86_400;

/** What a paused connection says on its row. */
function pausedSaid(c: Connection, t: Words["t"]): string {
  if (c.pausedWhy === "limit") return t("connections.pausedLimit");
  if (c.pausedWhy === "unused") return t("connections.pausedUnused");
  return t("connections.paused");
}

/** The pane: its pages, one at a time, each pushed in place as System Settings pushes one. */
export function ConnectionsPane({ asked }: { asked: { page: ConnectionsPage; at: number } | null }) {
  const { t } = useI18n();
  const [list, setList] = useState<Connection[] | null>(null);
  const [readFailed, setReadFailed] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  useErrorToast(error, () => setError(null));
  const [pages, setPages] = useState<ConnectionsPage[]>([{ kind: "list" }]);
  const page = pages[pages.length - 1];
  const [adding, setAdding] = useState<{ name?: string; kind?: "mcp" | "dav" } | null>(null);
  const [removing, setRemoving] = useState<Connection | null>(null);
  const root = useRef<HTMLDivElement | null>(null);
  /** The row a page was opened from, to come back to. */
  const cameFrom = useRef<string | null>(null);

  const read = useCallback(
    () =>
      connectionsApi.list().then(
        (l) => {
          setList(l);
          setReadFailed(null);
        },
        (e) => setReadFailed(said(e)),
      ),
    [],
  );
  useEffect(() => {
    void read();
    const off = listen(CHANGED, coalesced(() => void read()));
    return () => {
      void off.then((f) => f()).catch(() => {});
    };
  }, [read]);

  // A page shown at its top, the focus on its title — or, coming back, on the row it was
  // opened from — so a keyboard and a screen reader start where the eye does.
  const [moved, setMoved] = useState(0);
  const go = useCallback((next: ConnectionsPage) => {
    setPages((p) => (next.kind === "list" ? [next] : [...p, next]));
    setMoved((n) => n + 1);
  }, []);
  const back = useCallback(() => {
    setPages((p) => (p.length > 1 ? p.slice(0, -1) : p));
    setMoved((n) => n + 1);
  }, []);
  useEffect(() => {
    if (moved === 0) return;
    root.current?.closest(".prefs-main")?.scrollTo({ top: 0 });
    const from = cameFrom.current;
    const find = (selector: string) => root.current?.querySelector<HTMLElement>(selector) ?? null;
    // Back on the list: the row it came from, or — that connection removed — the first row,
    // else Add Connection.
    const target =
      page.kind === "list"
        ? (from ? find(`[data-connection="${CSS.escape(from)}"]`) : null) ??
          find("[data-connection]") ??
          find(".connect-actions button")
        : find("[data-page-title]");
    target?.focus({ preventScroll: true });
  }, [moved, page.kind]);
  // Asked from elsewhere (the in-use line, another window): that page, from the list.
  useEffect(() => {
    if (!asked) return;
    setPages(asked.page.kind === "list" ? [asked.page] : [{ kind: "list" }, asked.page]);
    setMoved((n) => n + 1);
  }, [asked]);

  const open = (id: string) => {
    cameFrom.current = id;
    go({ kind: "detail", id });
  };

  /** A connection as the broker now holds it, in place. */
  const put = (c: Connection) => setList((l) => (l ? l.map((x) => (x.id === c.id ? c : x)) : l));
  /** Ask the broker; shown at once, and put back with the reason if it refuses. */
  const change = (c: Connection, shown: Connection, ask: () => Promise<Connection>) => {
    put(shown);
    ask().then(put, (e) => {
      put(c);
      setError(said(e));
    });
  };

  const remove = (c: Connection) => {
    setRemoving(null);
    connectionsApi.remove(c.id).then(
      () => {
        cameFrom.current = null;
        go({ kind: "list" });
        void read();
      },
      (e) => setError(said(e)),
    );
  };

  const current = page.kind === "detail" ? list?.find((c) => c.id === page.id && c.removedAt === null) ?? null : null;
  // The connection whose page is open was removed (here, or from another window): back to the list.
  useEffect(() => {
    if (page.kind === "detail" && list && !current) go({ kind: "list" });
  }, [page.kind, list, current, go]);

  const previous = pages.length > 1 ? pages[pages.length - 2] : null;
  const backLabel =
    previous?.kind === "detail" ? list?.find((c) => c.id === previous.id)?.name ?? t("connections.title") : t("connections.title");

  return (
    <div className="connect" ref={root}>
      {page.kind === "list" && (
        <ListPage
          list={list}
          readFailed={readFailed}
          onRetry={() => void read()}
          onOpen={open}
          onAdd={(name, kind) => setAdding({ ...(name ? { name } : {}), kind: kind ?? "mcp" })}
          onResume={(c) => change(c, { ...c, pausedAt: null, pausedWhy: null }, () => connectionsApi.resume(c.id))}
          onShowAll={() => go({ kind: "activity", client: null })}
        />
      )}
      {page.kind === "detail" && current && (
        <DetailPage
          c={current}
          backLabel={backLabel}
          onBack={back}
          change={change}
          onRemove={() => setRemoving(current)}
          onShowAll={() => go({ kind: "activity", client: current.id })}
        />
      )}
      {page.kind === "activity" && (
        <ActivityPage list={list ?? []} client={page.client} backLabel={backLabel} onBack={back} onError={setError} />
      )}
      {adding && (
        <AddSheet
          kind={adding.kind ?? "mcp"}
          initialName={adding.name}
          connections={list ?? []}
          onClose={() => {
            setAdding(null);
            void read();
          }}
        />
      )}
      {removing && (
        <ConfirmSheet<true>
          title={t("connections.removeTitle", { name: removing.name })}
          body={t("connections.removeBody", { name: removing.name })}
          choices={[{ label: t("connections.removeAction"), value: true, primary: true, danger: true }]}
          onAnswer={() => remove(removing)}
          onCancel={() => setRemoving(null)}
        />
      )}
    </div>
  );
}

/* ---- the list --------------------------------------------------------------------------- */

function ListPage({
  list,
  readFailed,
  onRetry,
  onOpen,
  onAdd,
  onResume,
  onShowAll,
}: {
  list: Connection[] | null;
  readFailed: string | null;
  onRetry: () => void;
  onOpen: (id: string) => void;
  onAdd: (name?: string, kind?: "mcp" | "dav") => void;
  onResume: (c: Connection) => void;
  onShowAll: () => void;
}) {
  const words = useI18n();
  const { t } = words;
  const waiting = useWaiting();
  const inUse = useInUse();
  const now = useTick(30_000);
  const live = (list ?? []).filter((c) => c.removedAt === null);
  const tried = (list ?? []).filter((c) => stillTried(c, now));
  const head = (
    <div className="connect-head">
      {/* The pane's own heading names it for screen readers (SettingsView's Pane); this is
          the same word, drawn. */}
      <p className="prefs-title" aria-hidden="true">
        {t("connections.title")}
      </p>
    </div>
  );
  if (readFailed && list === null) {
    return (
      <>
        {head}
        <div className="connect-wide settings-group">
          <div className="settings-row">
            <span className="settings-label settings-hint is-trouble" role="alert">
              {t("connections.readFailed", { reason: readFailed })}
            </span>
            <button className="quiet" onClick={onRetry}>
              {t("connections.tryAgain")}
            </button>
          </div>
        </div>
      </>
    );
  }
  // Until the first answer, the title only: never an empty state that flips to a list.
  if (list === null) return head;
  return (
    <>
      {head}
      {waiting.list.length > 0 && (
        <section className="connect-block connect-wide" aria-labelledby="connect-waiting">
          <h3 className="settings-heading" id="connect-waiting">
            {t("connections.waitingHeading")}
          </h3>
          <div className="settings-group" aria-live="polite">
            {waiting.list.map((a) => (
              <div className="settings-row" key={a.id}>
                <img className="connect-service" src={SERVICE_ICONS[a.service]} alt="" draggable={false} />
                <span className="settings-label">{cardTitle(words, a)}</span>
                <button className="quiet" onClick={() => showApproval(a.id)}>
                  {t("connections.review")}
                </button>
              </div>
            ))}
          </div>
        </section>
      )}
      {live.length === 0 && tried.length === 0 ? (
        // Empty, the pane keeps its shape: the group the apps will be in, with one quiet line,
        // and the way to add one under it, as System Settings shows an empty list.
        <section className="connect-block" aria-labelledby="connect-apps">
          <h3 className="settings-heading" id="connect-apps">
            {t("connections.appsHeading")}
          </h3>
          <div className="settings-group">
            <div className="settings-row">
              <span className="settings-label connect-none">{t("connections.empty")}</span>
            </div>
          </div>
          <div className="connect-actions">
            <button className="quiet" onClick={() => onAdd(undefined, "dav")}>
              {t("connections.addDav")}
            </button>
            <button className="quiet" onClick={() => onAdd(undefined, "mcp")}>
              {t("connections.add")}
            </button>
          </div>
        </section>
      ) : (
        <section className="connect-block" aria-labelledby="connect-apps">
          <h3 className="settings-heading" id="connect-apps">
            {t("connections.appsHeading")}
          </h3>
          <div className="settings-group" role="list">
            {live.map((c) => (
              <ConnectionRow
                key={c.id}
                c={c}
                using={inUse.find((a) => a.clientId === c.id)?.services ?? null}
                asking={waiting.list.some((a) => a.clientId === c.id)}
                now={now}
                onOpen={() => onOpen(c.id)}
                onResume={() => onResume(c)}
              />
            ))}
            {tried.map((c) => (
              <div className="settings-row connect-row is-stale" role="listitem" key={c.id}>
                <Mark name={c.name} />
                <span className="settings-label settings-stack">
                  <span className="connect-name">{t("connections.removedName", { name: c.name })}</span>
                  <span className="settings-hint is-trouble">
                    <TriangleAlert {...icon("sm")} aria-hidden="true" className="connect-hint-glyph" />
                    {t("connections.oldSetup", { when: t("connections.dayTime", { day: daySaid(words, c.oldKeyAt!, now), time: timeSaid(words, c.oldKeyAt!) }) })}
                  </span>
                </span>
                <button className="quiet" onClick={() => onAdd(c.name, c.kind === "dav" ? "dav" : "mcp")}>
                  {t("connections.addAgain")}
                </button>
              </div>
            ))}
          </div>
          <div className="connect-actions">
            <button className="quiet" onClick={() => onAdd(undefined, "dav")}>
              {t("connections.addDav")}
            </button>
            <button className="quiet" onClick={() => onAdd(undefined, "mcp")}>
              {t("connections.add")}
            </button>
          </div>
        </section>
      )}
      {live.length > 0 && (
        <section className="connect-block" aria-labelledby="connect-recent">
          <h3 className="settings-heading" id="connect-recent">
            {t("connections.recentHeading")}
          </h3>
          <ActivityList client={null} service={null} limit={5} onShowAll={onShowAll} />
        </section>
      )}
      {(live.length > 0 || tried.length > 0) && <p className="connect-foot">{t("connections.footer")}</p>}
    </>
  );
}

/** One connection: its mark and name, what it can use and where it stands, and its page. */
function ConnectionRow({
  c,
  using,
  asking,
  now,
  onOpen,
  onResume,
}: {
  c: Connection;
  using: string[] | null;
  asking: boolean;
  /** The time its "Used 4 min ago" is said at (ms). */
  now: number;
  onOpen: () => void;
  onResume: () => void;
}) {
  const words = useI18n();
  const { t, appName, lang } = words;
  const allowed = SERVICES.filter((s) => levelOf(c, s) !== "off").map((s) => appName(s) ?? s);
  const what = allowed.length
    ? new Intl.ListFormat(lang, { type: "conjunction" }).format(allowed)
    : t("connections.chooseAccess");
  const paused = c.pausedAt !== null;
  let state: ReactNode;
  if (paused) {
    state = (
      <span className={`settings-hint${c.pausedWhy === "limit" ? " is-limit" : ""}`}>
        {c.pausedWhy === "limit" && <TriangleAlert {...icon("sm")} aria-hidden="true" className="connect-hint-glyph" />}
        {pausedSaid(c, t)}
      </span>
    );
  } else {
    const lately = asking
      ? t("connections.waitingForYou")
      : using
        ? t("connections.usingNow", { services: servicesSaid(words, using) })
        : usedSaid(c.lastUsedAt, t, now);
    state = (
      <span className="settings-hint">
        {using && !asking && <span className="connect-live" aria-hidden="true" />}
        {asking && <span className="connect-asking" aria-hidden="true" />}
        {t("connections.joined", { first: what, second: lately })}
      </span>
    );
  }
  return (
    <div className={`settings-row connect-row${paused ? " is-paused" : ""}`} role="listitem">
      <button className="connect-open" data-connection={c.id} onClick={onOpen}>
        <Mark name={c.name} />
        <span className="settings-label settings-stack">
          <span className="connect-name">{c.name}</span>
          {state}
        </span>
      </button>
      {paused && (
        <button className="quiet" onClick={onResume}>
          {t("connections.resume")}
        </button>
      )}
      <ChevronRight {...icon("sm")} className="connect-chevron" aria-hidden="true" onClick={onOpen} />
    </div>
  );
}

/* ---- one connection's page -------------------------------------------------------------- */

/** The changes-in-ten-minutes choices a connection can pause at; 0 is no limit. */
const LIMITS = [10, 20, 50, 100, 0];

function DetailPage({
  c,
  backLabel,
  onBack,
  change,
  onRemove,
  onShowAll,
}: {
  c: Connection;
  backLabel: string;
  onBack: () => void;
  change: (c: Connection, shown: Connection, ask: () => Promise<Connection>) => void;
  onRemove: () => void;
  onShowAll: () => void;
}) {
  const { t, appName, dateText, plural } = useI18n();
  const now = useTick(30_000);
  const added = dateText(new Date(c.createdAt * 1000), {
    day: "numeric",
    month: "short",
    ...(new Date(c.createdAt * 1000).getFullYear() !== new Date(now).getFullYear() ? { year: "numeric" } : {}),
  });
  const meta = [t("connections.namedByYou"), t("connections.added", { date: added }), usedSaid(c.lastUsedAt, t, now)];
  const paused = c.pausedAt !== null;
  const setLevel = (s: Service, level: Level) =>
    change(c, { ...c, access: [...c.access.filter(([x]) => x !== s), ...(level === "off" ? [] : [[s, level] as [string, Level]])] }, () =>
      connectionsApi.setLevel(c.id, s, level),
    );
  const setOption = (o: Partial<Pick<Connection, "askChanges" | "askAfterOthers" | "changeLimit" | "pauseUnused">>) =>
    change(c, { ...c, ...o }, () => connectionsApi.setOptions(c.id, o));
  const pausedWhy =
    c.pausedWhy === "limit"
      ? c.changeLimit > 0
        ? t(`connections.pausedBy.limit${plural(c.changeLimit)}`, { count: c.changeLimit })
        : t("connections.pausedBy.turnedDown")
      : c.pausedWhy === "unused"
        ? t("connections.pausedBy.unused")
        : t("connections.pausedBy.you", { name: c.name });
  const isDav = c.kind === "dav";
  const shownServices: readonly Service[] = isDav ? ["reminders"] : SERVICES;
  const limits = LIMITS.includes(c.changeLimit) ? LIMITS : [...LIMITS.slice(0, -1), c.changeLimit, 0].sort((a, b) => (a || 1e9) - (b || 1e9));
  return (
    <>
      <div className="connect-head">
        <button className="connect-back" onClick={onBack}>
          <ChevronLeft {...icon("lg")} aria-hidden="true" />
          <span>{backLabel}</span>
        </button>
        <div className="connect-title">
          <Mark name={c.name} large />
          <div className="connect-title-text">
            <h3 className="prefs-title" tabIndex={-1} data-page-title>
              {c.name}
            </h3>
            <p className="connect-subtitle">{meta.join(" · ")}</p>
          </div>
        </div>
      </div>
      {paused && (
        <div className={`connect-paused connect-wide${c.pausedWhy === "limit" ? " is-limit" : ""}`} role="status">
          {c.pausedWhy === "limit" && <TriangleAlert {...icon("md")} aria-hidden="true" className="connect-paused-glyph" />}
          <p>{pausedWhy}</p>
          <button className="primary" onClick={() => change(c, { ...c, pausedAt: null, pausedWhy: null }, () => connectionsApi.resume(c.id))}>
            {t("connections.resume")}
          </button>
        </div>
      )}
      <section className="connect-block" aria-labelledby="connect-access">
        <h4 className="settings-heading" id="connect-access">
          {t("connections.accessHeading")}
        </h4>
        <div className="settings-group">
          <NameRow c={c} rename={(name) => change(c, { ...c, name }, () => connectionsApi.rename(c.id, name))} />
          {shownServices.map((s) => {
            const rawLevel = levelOf(c, s);
            const level: Level = isDav && rawLevel !== "off" ? "read" : rawLevel;
            const service = appName(s) ?? s;
            const choices = isDav ? DAV_LEVELS : LEVELS;
            return (
              <div className="settings-row" key={s}>
                <img className="prefs-app-icon" src={SERVICE_ICONS[s]} alt="" draggable={false} />
                <span className="settings-label settings-stack">
                  {service}
                  <span className="settings-hint">
                    {t(`connections.meaning.${level}`, { things: t(`connections.things.${s}`) })}
                  </span>
                </span>
                <Picker
                  className="connect-level"
                  label={t("connections.accessFor", { service })}
                  value={level}
                  options={choices.map((l) => ({ value: l, label: t(`connections.level.${l}`) }))}
                  onChange={(v) => v !== level && setLevel(s, v as Level)}
                />
              </div>
            );
          })}
        </div>
        <p className="connect-note">{t(isDav ? "connections.dav.remindersOnly" : "connections.lockedNotes")}</p>
      </section>
      {isDav && <DavServerSection />}
      {!isDav && (
      <section className="connect-block" aria-labelledby="connect-ask">
        <h4 className="settings-heading" id="connect-ask">
          {t("connections.askHeading")}
        </h4>
        <div className="settings-group">
          <SwitchRow label={t("connections.askChanges")} on={c.askChanges} set={(on) => setOption({ askChanges: on })} />
          <SwitchRow label={t("connections.askAfterOthers")} on={c.askAfterOthers} set={(on) => setOption({ askAfterOthers: on })} />
          <div className="settings-row">
            <span className="settings-label">{t("connections.deleting")}</span>
            <span className="settings-value connect-fixed">
              {t("connections.alwaysAsks")}
              <Lock {...icon("sm")} aria-hidden="true" />
            </span>
          </div>
          <div className="settings-row">
            <span className="settings-label">{t("connections.sharing")}</span>
            <span className="settings-value connect-fixed">
              {t("connections.neverAllowed")}
              <Lock {...icon("sm")} aria-hidden="true" />
            </span>
          </div>
        </div>
      </section>
      )}
      <section className="connect-block" aria-labelledby="connect-limits">
        <h4 className="settings-heading" id="connect-limits">
          {t("connections.limitsHeading")}
        </h4>
        <div className="settings-group">
          <div className="settings-row">
            <span className="settings-label">{t("connections.pauseAfter")}</span>
            <Picker
              label={t("connections.pauseAfter")}
              value={String(c.changeLimit)}
              options={limits.map((n) => ({
                value: String(n),
                label: n === 0 ? t("connections.noLimit") : t(`connections.changes${plural(n)}`, { count: n }),
              }))}
              onChange={(v) => Number(v) !== c.changeLimit && setOption({ changeLimit: Number(v) })}
            />
          </div>
          <SwitchRow label={t("connections.pauseUnused")} on={c.pauseUnused} set={(on) => setOption({ pauseUnused: on })} />
        </div>
      </section>
      <section className="connect-block" aria-labelledby="connect-activity">
        <h4 className="settings-heading" id="connect-activity">
          {t("connections.activityHeading")}
        </h4>
        <ActivityList client={c.id} service={null} limit={10} onShowAll={onShowAll} />
      </section>
      <div className="connect-actions connect-wide is-split">
        {paused ? (
          <button className="quiet" onClick={() => change(c, { ...c, pausedAt: null, pausedWhy: null }, () => connectionsApi.resume(c.id))}>
            {t("connections.resume")}
          </button>
        ) : (
          <button
            className="quiet"
            onClick={() => change(c, { ...c, pausedAt: Math.floor(Date.now() / 1000), pausedWhy: "you" }, () => connectionsApi.pause(c.id))}
          >
            {t("connections.pause")}
          </button>
        )}
        <button className="quiet danger" onClick={onRemove}>
          {t("connections.remove")}
        </button>
      </div>
    </>
  );
}

function DavServerSection() {
  const { t } = useI18n();
  const [status, setStatus] = useState<DavStatus | null>(null);
  const [draft, setDraft] = useState("");
  const lastPort = useRef<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);

  const load = useCallback(() => {
    connectionsApi.davStatus().then(
      (s) => {
        setStatus(s);
        // Only sync the input when the backend port actually changed so background activity
        // refreshes don't overwrite a port the user is typing.
        if (lastPort.current !== s.port) {
          lastPort.current = s.port;
          setDraft(String(s.port));
        }
        setError(s.error ? said(s.error) : null);
      },
      (e) => setError(said(e)),
    );
  }, []);
  useEffect(() => {
    load();
    const off = listen(CHANGED, coalesced(load));
    return () => {
      void off.then((f) => f()).catch(() => {});
    };
  }, [load]);
  useEffect(() => {
    if (!copied) return undefined;
    const id = window.setTimeout(() => setCopied(false), 2000);
    return () => window.clearTimeout(id);
  }, [copied]);

  const savePort = () => {
    const port = Number(draft.trim());
    if (!Number.isInteger(port) || port < 1024 || port > 65535) {
      setError(t("connections.dav.invalidPort"));
      return;
    }
    setBusy(true);
    setError(null);
    connectionsApi
      .setDavPort(port)
      .then(
        (s) => {
          setStatus(s);
          lastPort.current = s.port;
          setDraft(String(s.port));
          setError(s.error ? said(s.error) : null);
        },
        (e) => setError(said(e)),
      )
      .finally(() => setBusy(false));
  };

  return (
    <section className="connect-block" aria-labelledby="connect-dav">
      <h4 className="settings-heading" id="connect-dav">
        {t("connections.dav.serverHeading")}
      </h4>
      <div className="settings-group">
        <div className="settings-row">
          <span className="settings-label">{t("connections.dav.status")}</span>
          <span className={`settings-value${status?.error ? " is-trouble" : ""}`}>
            {status?.running ? t("connections.dav.running") : t("connections.dav.stopped")}
          </span>
        </div>
        {status && (
          <div className="settings-row connect-dav-row">
            <span className="settings-label settings-stack">
              {t("connections.dav.url")}
              <span className="connect-dav-value">{status.url}</span>
            </span>
            <button
              type="button"
              className={`connect-copy-button${copied ? " is-done" : ""}`}
              onClick={() => void copyText(status.url).then((done) => done && setCopied(true))}
            >
              {copied ? <Check {...icon("sm")} aria-hidden="true" /> : <Copy {...icon("sm")} aria-hidden="true" />}
              <span>{copied ? t("connections.addSheet.copied") : t("connections.addSheet.copy")}</span>
            </button>
          </div>
        )}
        <div className="settings-row connect-dav-row">
          <label className="settings-label" htmlFor="connect-dav-port">
            {t("connections.dav.port")}
          </label>
          <input
            id="connect-dav-port"
            type="number"
            min={1024}
            max={65535}
            className="field connect-port-field"
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") savePort();
            }}
          />
          <button type="button" className="quiet" disabled={busy || !status} onClick={savePort}>
            {t("connections.dav.savePort")}
          </button>
        </div>
      </div>
      {error && (
        <p className="connect-note connect-dav-error" role="alert">
          {error}
        </p>
      )}
      <p className="connect-note">{t("connections.dav.loopbackNote")}</p>
    </section>
  );
}

function SwitchRow({ label, on, set }: { label: string; on: boolean; set: (on: boolean) => void }) {
  return (
    <div className="settings-row">
      <span className="settings-label">{label}</span>
      <button className="switch" role="switch" aria-checked={on} aria-label={label} onClick={() => set(!on)}>
        <span className="switch-knob" />
      </button>
    </div>
  );
}

/** The name the person gave it: changed where it is shown, kept on Return or leaving the field. */
function NameRow({ c, rename }: { c: Connection; rename: (name: string) => void }) {
  const { t } = useI18n();
  const [draft, setDraft] = useState(c.name);
  useEffect(() => setDraft(c.name), [c.name]);
  const commit = () => {
    const name = draft.trim();
    if (!name || name === c.name) return setDraft(c.name);
    rename(name);
  };
  return (
    <div className="settings-row">
      <label className="settings-label" htmlFor={`connect-name-${c.id}`}>
        {t("connections.name")}
      </label>
      <input
        id={`connect-name-${c.id}`}
        className="field connect-name-field"
        value={draft}
        maxLength={60}
        spellCheck={false}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") e.currentTarget.blur();
          if (e.key === "Escape") {
            e.stopPropagation();
            setDraft(c.name);
            requestAnimationFrame(() => e.currentTarget?.blur());
          }
        }}
      />
    </div>
  );
}

/* ---- Activity --------------------------------------------------------------------------- */

function ActivityPage({
  list,
  client: firstClient,
  backLabel,
  onBack,
  onError,
}: {
  list: Connection[];
  client: string | null;
  backLabel: string;
  onBack: () => void;
  onError: (m: string) => void;
}) {
  const { t, appName } = useI18n();
  const [client, setClient] = useState<string | null>(firstClient);
  const [service, setService] = useState<string | null>(null);
  const [clearing, setClearing] = useState(false);
  useEffect(() => setClient(firstClient), [firstClient]);
  const named = (c: Connection) => (c.removedAt === null ? c.name : t("connections.removedName", { name: c.name }));
  return (
    <>
      <div className="connect-head">
        <button className="connect-back" onClick={onBack}>
          <ChevronLeft {...icon("lg")} aria-hidden="true" />
          <span>{backLabel}</span>
        </button>
        <h3 className="prefs-title" tabIndex={-1} data-page-title>
          {t("connections.activityTitle")}
        </h3>
      </div>
      <div className="connect-filters connect-wide">
        <Picker
          label={t("connections.appFilter")}
          value={client ?? ""}
          options={[{ value: "", label: t("connections.allApps") }, ...list.map((c) => ({ value: c.id, label: named(c) }))]}
          onChange={(v) => setClient(v || null)}
        />
        <Picker
          label={t("connections.serviceFilter")}
          value={service ?? ""}
          options={[{ value: "", label: t("connections.allServices") }, ...SERVICES.map((s) => ({ value: s, label: appName(s) ?? s }))]}
          onChange={(v) => setService(v || null)}
        />
        <button className="quiet connect-clear" onClick={() => setClearing(true)}>
          {t("connections.clear")}
        </button>
      </div>
      <div className="connect-wide connect-activity-page">
        <ActivityList client={client} service={service} limit={100} grouped />
      </div>
      {clearing && (
        <ConfirmSheet<true>
          title={t("connections.clearTitle")}
          body={t("connections.clearBody")}
          choices={[{ label: t("connections.clearAction"), value: true, primary: true, danger: true }]}
          onAnswer={() => {
            setClearing(false);
            connectionsApi.clearActivity().catch((e) => onError(said(e)));
          }}
          onCancel={() => setClearing(false)}
        />
      )}
    </>
  );
}

/** The items a line read or wrote, as recorded: `{ id, title }` each. */
function itemsOf(line: ActivityLine): { id: string; title: string }[] {
  try {
    const items: unknown = JSON.parse(line.items);
    return Array.isArray(items) ? items.filter((i) => i && typeof i.title === "string") : [];
  } catch {
    return [];
  }
}

/**
 * Activity, newest first: one plain sentence per thing an app did, where each change stands,
 * and Undo where the broker can still take it back. Read again whenever the broker or the
 * outbox says something moved, so "Waiting to sync" becomes "Synced" in front of the person.
 * `limit` lines at a time; the full list pages back with Show More.
 */
function ActivityList({
  client,
  service,
  limit,
  grouped,
  onShowAll,
}: {
  client: string | null;
  service: string | null;
  limit: number;
  grouped?: boolean;
  onShowAll?: () => void;
}) {
  const words = useI18n();
  const { t } = words;
  const [lines, setLines] = useState<ActivityLine[] | null>(null);
  const [count, setCount] = useState(limit);
  const [more, setMore] = useState(false);
  const [problems, setProblems] = useState<Record<number, string>>({});
  const [busy, setBusy] = useState<number | null>(null);
  const [refused, setRefused] = useState<Map<number, string>>(new Map());
  const now = useTick(60_000);
  const read = useCallback(() => {
    connectionsApi.activity(client, null, count).then(
      (l) => {
        setLines(l);
        setMore(l.length >= count);
      },
      () => setLines((was) => was ?? []),
    );
  }, [client, count]);
  useEffect(() => setCount(limit), [limit, client]);
  useEffect(() => {
    read();
    const again = coalesced(read);
    const offs = [CHANGED, OUTBOX_CHANGED, SYNCED].map((e) => listen(e, again));
    return () => offs.forEach((off) => void off.then((f) => f()).catch(() => {}));
  }, [read]);
  // Apple's own reason for a change it refused, from the outbox, which keeps it.
  const anyRefused = lines?.some((l) => l.state === "refused") ?? false;
  useEffect(() => {
    if (!anyRefused) return;
    api.outboxStatus().then(
      (s) => setRefused(new Map((s?.refused ?? []).map((r) => [r.id, r.reason]))),
      () => {},
    );
  }, [anyRefused, lines]);

  const undo = (line: ActivityLine) => {
    setBusy(line.id);
    setProblems((was) => {
      const rest = { ...was };
      delete rest[line.id];
      return rest;
    });
    connectionsApi
      .undo(line.id)
      .then(
        (answer) => {
          toast({ message: said(answer), tone: "done" });
          read();
        },
        (e) => setProblems((p) => ({ ...p, [line.id]: said(e) })),
      )
      .finally(() => setBusy(null));
  };

  const shown = useMemo(() => (lines ?? []).filter((l) => !service || l.service === service), [lines, service]);
  // One stop for Tab in the list — the line last moved to — and Up and Down between lines, as
  // in a list; Tab goes on from a line to its own buttons.
  const [at, setAt] = useState<number | null>(null);
  const stop = shown.some((l) => l.id === at) ? at : (shown[0]?.id ?? null);
  const onKey = (e: React.KeyboardEvent<HTMLUListElement>) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    const line = (e.target as HTMLElement).closest<HTMLElement>("[data-line]");
    if (!line || line !== e.target) return;
    const rows = [...(e.currentTarget.closest(".connect-activity")?.querySelectorAll<HTMLElement>("[data-line]") ?? [])];
    const next = rows[Math.max(0, Math.min(rows.length - 1, rows.indexOf(line) + (e.key === "ArrowDown" ? 1 : -1)))];
    e.preventDefault();
    next?.focus();
  };

  // Until the first answer, nothing: an empty box that then fills would be a frame that flips.
  if (lines === null) return null;
  if (shown.length === 0) {
    return (
      <div className="settings-group connect-activity">
        <div className="settings-row">
          <span className="settings-label settings-hint">{t("connections.nothingYet")}</span>
        </div>
      </div>
    );
  }
  const days: [string, ActivityLine[]][] = [];
  for (const l of shown) {
    const label = daySaid(words, l.at, now);
    const last = days[days.length - 1];
    if (grouped && last && last[0] === label) last[1].push(l);
    else if (grouped || days.length === 0) days.push([grouped ? label : "", [l]]);
    else last[1].push(l);
  }
  return (
    <div className="connect-activity">
      {days.map(([day, group]) => (
        <div key={day || "all"} className="connect-day">
          {grouped && <h4 className="settings-heading connect-day-head">{day}</h4>}
          <div className="settings-group">
            <ul className="connect-lines" onKeyDown={onKey} aria-label={grouped ? day : undefined}>
              {group.map((l) => (
                <Line
                  key={l.id}
                  line={l}
                  dated={!grouped}
                  now={now}
                  focusable={l.id === stop}
                  onFocus={() => setAt(l.id)}
                  busy={busy === l.id}
                  problem={problems[l.id] ?? null}
                  refusedBecause={l.changes.map((c) => (c.outboxId !== null ? refused.get(c.outboxId) : undefined)).find(Boolean) ?? null}
                  onUndo={() => undo(l)}
                />
              ))}
            </ul>
            {onShowAll && (
              <div className="settings-row connect-more">
                <button className="link" onClick={onShowAll}>
                  {t("connections.showAll")}
                </button>
              </div>
            )}
          </div>
        </div>
      ))}
      {grouped && more && (
        <div className="connect-actions">
          <button className="quiet" onClick={() => setCount((n) => Math.min(500, n + limit))}>
            {t("connections.showMore")}
          </button>
        </div>
      )}
    </div>
  );
}

/** What a line's state chip says, and its kind for the eye. */
function chipOf(line: ActivityLine, t: Words["t"]): [string, string] | null {
  if (line.what === "denied") return [t("connections.state.denied"), "denied"];
  if (line.what === "failed") return [t("connections.state.failed"), "denied"];
  switch (line.state) {
    case "waiting":
      return [t("common.waitingToSync"), "waiting"];
    case "synced":
      return [t("connections.state.synced"), "synced"];
    case "refused":
      return [t("connections.state.refused"), "refused"];
    case "undone":
      return [t("connections.state.undone"), "undone"];
    default:
      return null;
  }
}

function Line({
  line,
  dated,
  now,
  focusable,
  onFocus,
  busy,
  problem,
  refusedBecause,
  onUndo,
}: {
  line: ActivityLine;
  dated: boolean;
  /** The time its day is said against (ms): "Today" until midnight passes. */
  now: number;
  focusable: boolean;
  onFocus: () => void;
  busy: boolean;
  problem: string | null;
  refusedBecause: string | null;
  onUndo: () => void;
}) {
  const words = useI18n();
  const { t } = words;
  const [open, setOpen] = useState(false);
  const id = useId();
  const items = itemsOf(line);
  const who = line.clientName ? (line.clientRemoved ? t("connections.removedName", { name: line.clientName }) : line.clientName) : t("connections.anApp");
  const chip = chipOf(line, t);
  const when = dated && dayStart(line.at) !== new Date(now).setHours(0, 0, 0, 0) ? t("connections.dayTime", { day: daySaid(words, line.at, now), time: timeSaid(words, line.at) }) : timeSaid(words, line.at);
  return (
    <li
      className="connect-line"
      data-line
      tabIndex={focusable ? 0 : -1}
      onFocus={(e) => e.target === e.currentTarget && onFocus()}
    >
      <img className="connect-service" src={SERVICE_ICONS[line.service] ?? SERVICE_ICONS.notes} alt="" draggable={false} />
      <div className="connect-line-body">
        <p className="connect-line-text">{lineSaid(words, line, who)}</p>
        <p className="connect-line-meta">
          <span>{when}</span>
          {chip && <span className={`connect-chip is-${chip[1]}`}>{chip[0]}</span>}
        </p>
        {line.state === "refused" && refusedBecause && (
          <p className="connect-line-note">{t("connections.refusedBecause", { reason: refusedBecause })}</p>
        )}
        {problem && (
          <p className="connect-line-note is-trouble" role="alert">
            {problem}
          </p>
        )}
        {open && (
          <ul className="connect-line-items" id={id}>
            {items.map((i, n) => (
              <li key={`${i.id}-${n}`}>{i.title}</li>
            ))}
          </ul>
        )}
      </div>
      {items.length > 1 && (
        <button className="link connect-line-show" aria-expanded={open} aria-controls={open ? id : undefined} onClick={() => setOpen(!open)}>
          {open ? t("connections.hideItems") : t("connections.showItems")}
        </button>
      )}
      {line.what === "write" && line.canUndo && (
        <button className="quiet connect-undo" onClick={onUndo} disabled={busy}>
          {t("common.undo")}
        </button>
      )}
    </li>
  );
}
