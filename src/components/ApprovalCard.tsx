/**
 * A change waiting for the person, as Skykeep's own alert (ux-teardown.md A4.2 #4): the exact
 * change, every item it touches — the whole text a note would get, opened up — what it can't
 * take back, and two answers. Delete and Deny never share a default: for anything that can't be
 * undone Deny is the button Return presses and Escape is Deny always, so the safe answer is the
 * easy one; a red Delete needs a click or Tab and Space. "For the next 30 minutes" is a box left
 * unticked, never a button and never what Return does (the open Claude Desktop regression,
 * #102136, made "Always allow" the default).
 *
 * The broker waits three minutes and then counts no answer as Deny; the card says by when, as a
 * time of day rather than a ticking clock that hurries the reader, and at that time says it was
 * denied. The notification answers the same change (connections.rs), so a change answered there,
 * or withdrawn by the app, takes the card down at once.
 */
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Portal } from "./Portal";
import { SERVICE_ICONS } from "./serviceIcons";
import { useModalFocus } from "../lib/focus";
import { plural, useI18n } from "../lib/i18n";
import { timeText } from "../lib/when";
import { connectionsApi, hideApproval, showApproval, useWaiting, type Approval } from "../lib/connections";
import { said } from "../lib/connectionWords";
import "../styles/connections.css";

/** Items listed before "and 9 more". */
const FIRST = 5;

/** A press this soon after the card appeared is not taken: a key or click meant for what was
 *  under it (a field being typed in) never answers a change. */
const SETTLE_MS = 500;

/**
 * The broker's fixed sentences, in the reader's language where their parts can be taken out
 * whole: the place a change goes, and how long adds may go on without asking. What it read and
 * the change itself are said as the broker says them (the title names the exact change).
 */
function words(a: Approval, t: ReturnType<typeof useI18n>["t"]) {
  const shared = a.shared && /^(.+) may be shared with others: whatever is written there can be seen by everyone it is shared with\.$/s.exec(a.shared);
  const forAWhile = a.allowForAWhile && /^Allow adding to (.+) for the next (\d+) minutes$/s.exec(a.allowForAWhile);
  const noBin = a.consequence === "Reminders has no Recently Deleted. Once this syncs, it can't be brought back.";
  return {
    shared: shared ? t("connections.card.shared", { place: shared[1] }) : a.shared,
    forAWhile: forAWhile
      ? t(`connections.card.forAWhile${plural(Number(forAWhile[2]))}`, { place: forAWhile[1], count: Number(forAWhile[2]) })
      : a.allowForAWhile,
    consequence: noBin ? t("connections.card.noRecentlyDeleted") : a.consequence,
    // What it read is named inside this one, in the broker's words: kept whole.
    why: a.why,
  };
}

/**
 * Skykeep's window holds the card: shown when a change asks while the person is here, when a
 * notification's Review (or Review in Connections) asks for it, and when the window opens with
 * changes already waiting. Answered, the next waiting one follows; none left, it goes.
 */
export function ApprovalHost() {
  const { list, shown, read } = useWaiting();
  const [card, setCard] = useState<{ approval: Approval; ended: boolean } | null>(null);
  const answered = useRef(new Set<number>());
  const opened = useRef(false);
  // Opened with changes already waiting (a notification's Review that started this window, or
  // the window shown from the tray): the oldest, at once.
  useEffect(() => {
    if (!read || opened.current) return;
    opened.current = true;
    if (list.length > 0) showApproval(null);
  }, [read, list.length]);
  // Asked for: that one.
  useEffect(() => {
    if (shown === null) return;
    const a = list.find((x) => x.id === shown);
    if (!a) return;
    setCard((c) => (c && c.approval.id === a.id ? c : { approval: a, ended: false }));
  }, [shown, list]);
  // Gone while up, not answered here: past its time, it says it was denied; answered in its
  // notification or withdrawn by the app, it simply goes.
  useEffect(() => {
    if (!card || card.ended || list.some((a) => a.id === card.approval.id)) return;
    if (answered.current.has(card.approval.id)) return;
    if (Date.now() / 1000 >= card.approval.expiresAt - 1) setCard({ ...card, ended: true });
    else next(card.approval.id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [list]);

  const next = (done: number) => {
    const rest = list.filter((a) => a.id !== done && !answered.current.has(a.id));
    if (rest.length > 0) {
      setCard({ approval: rest[0], ended: false });
      showApproval(rest[0].id);
    } else {
      setCard(null);
      hideApproval();
    }
  };

  if (!card) return null;
  return (
    <ApprovalCard
      key={card.approval.id}
      approval={card.approval}
      ended={card.ended}
      onEnded={() => setCard((c) => (c && c.approval.id === card.approval.id ? { ...c, ended: true } : c))}
      onAnswered={() => {
        answered.current.add(card.approval.id);
        next(card.approval.id);
      }}
      onClose={() => next(card.approval.id)}
    />
  );
}

function ApprovalCard({
  approval: a,
  ended,
  onEnded,
  onAnswered,
  onClose,
}: {
  approval: Approval;
  ended: boolean;
  /** Its time ran out here. */
  onEnded: () => void;
  onAnswered: () => void;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const sheetRef = useRef<HTMLDivElement | null>(null);
  useModalFocus(sheetRef);
  const [forAWhile, setForAWhile] = useState(false);
  const [all, setAll] = useState(false);
  const [opened, setOpened] = useState<Set<number>>(new Set());
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const since = useRef(performance.now());
  useLayoutEffect(() => {
    since.current = performance.now();
  }, []);
  // The broker's three minutes, kept here too, so the card says so the moment they are up.
  const end = useRef(onEnded);
  end.current = onEnded;
  useEffect(() => {
    if (ended) return undefined;
    const id = window.setTimeout(() => end.current(), Math.max(0, a.expiresAt * 1000 - Date.now()));
    return () => window.clearTimeout(id);
  }, [a.expiresAt, ended]);
  // The answer that ended it goes to the button that stays: OK.
  useEffect(() => {
    if (ended) sheetRef.current?.querySelector<HTMLElement>(".connect-card-ok")?.focus();
  }, [ended]);

  const w = words(a, t);
  const answer = (allow: boolean) => {
    if (busy || ended || performance.now() - since.current < SETTLE_MS) return;
    setBusy(true);
    setProblem(null);
    connectionsApi.decide(a.id, allow, allow && forAWhile && Boolean(a.allowForAWhile)).then(
      () => onAnswered(),
      (e) => {
        setBusy(false);
        // Its time ran out a moment before the answer reached the broker.
        if (Date.now() / 1000 >= a.expiresAt - 1) onEnded();
        else setProblem(said(e));
      },
    );
  };
  const items = all ? a.items : a.items.slice(0, FIRST);
  const more = a.items.length - FIRST;
  const deadline = timeText(new Date(a.expiresAt * 1000), { hour: "numeric", minute: "2-digit" });
  const destructive = a.destructive;
  const denyFirst = destructive || a.defaultButton === "deny";
  return (
    <Portal>
      {/* An alert: nothing outside it answers it. */}
      <div className="modal-veil">
        <div
          ref={sheetRef}
          className="modal-sheet confirm connect-card"
          role="alertdialog"
          aria-modal="true"
          aria-labelledby="connect-card-title"
          aria-describedby="connect-card-body"
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              e.stopPropagation();
              e.preventDefault();
              if (ended) onClose();
              else answer(false);
              return;
            }
            // Left and Right between the two answers, as in every question (components/Confirm).
            if (!(e.target instanceof HTMLButtonElement) || !e.target.closest(".confirm-actions")) return;
            const buttons = [...e.currentTarget.querySelectorAll<HTMLButtonElement>(".confirm-actions button")];
            const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
            if (!step) return;
            e.preventDefault();
            buttons[(buttons.indexOf(e.target) + step + buttons.length) % buttons.length]?.focus();
          }}
        >
          {SERVICE_ICONS[a.service] && <img className="connect-card-icon" src={SERVICE_ICONS[a.service]} alt="" draggable={false} />}
          <h2 id="connect-card-title">{a.title}</h2>
          <div id="connect-card-body" className="connect-card-body">
            {a.items.length > 0 && (
              <ul className={`connect-card-items${all ? " is-all" : ""}`}>
                {items.map((item, i) => (
                  <li key={i}>
                    <span className="connect-card-item">{item.title}</span>
                    {item.detail && <span className="connect-card-detail">{item.detail}</span>}
                    {item.full && (
                      <>
                        <button
                          className="link connect-card-text"
                          aria-expanded={opened.has(i)}
                          onClick={() =>
                            setOpened((o) => {
                              const n = new Set(o);
                              if (n.has(i)) n.delete(i);
                              else n.add(i);
                              return n;
                            })
                          }
                        >
                          {opened.has(i) ? t("connections.card.hideText") : t("connections.card.showText")}
                        </button>
                        {opened.has(i) && (
                          <pre className="connect-card-full" tabIndex={0}>
                            {item.full}
                          </pre>
                        )}
                      </>
                    )}
                  </li>
                ))}
              </ul>
            )}
            {more > 0 && !all && (
              <button className="link connect-card-more" aria-expanded={false} onClick={() => setAll(true)}>
                {t(`connections.card.more${plural(more)}`, { count: more })}
              </button>
            )}
            {w.consequence && <p>{w.consequence}</p>}
            {w.why && <p>{w.why}</p>}
            {w.shared && <p>{w.shared}</p>}
          </div>
          {w.forAWhile && !ended && (
            <label className="connect-card-while">
              <input type="checkbox" className="connect-check-box" checked={forAWhile} onChange={(e) => setForAWhile(e.target.checked)} />
              <span>{w.forAWhile}</span>
            </label>
          )}
          {problem && (
            <p className="connect-problem" role="alert">
              {problem}
            </p>
          )}
          {ended ? (
            <>
              <p className="connect-card-ended" role="status">
                {t("connections.card.expired")}
              </p>
              <div className="confirm-actions is-stacked">
                <button className="primary connect-card-ok" onClick={onClose}>
                  {t("common.ok")}
                </button>
              </div>
            </>
          ) : (
            <>
              <div className="confirm-actions">
                <button className={`${denyFirst ? "primary" : "quiet"} confirm-answer`} autoFocus={denyFirst} disabled={busy} onClick={() => answer(false)}>
                  {t("connections.card.deny")}
                </button>
                <button
                  className={`${destructive ? "quiet danger" : denyFirst ? "quiet" : "primary"} confirm-answer`}
                  autoFocus={!denyFirst}
                  disabled={busy}
                  onClick={() => answer(true)}
                >
                  {destructive ? t("connections.card.delete") : t("connections.card.allow")}
                </button>
              </div>
              <p className="connect-card-deadline">{t("connections.card.deadline", { time: deadline })}</p>
            </>
          )}
        </div>
      </div>
    </Portal>
  );
}
