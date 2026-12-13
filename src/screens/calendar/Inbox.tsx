/*
 * Calendar's inbox, as the Mac's Calendar has it beside its toolbar and icloud.com in its
 * sidebar: new invitations to answer (Accept, Decline, Maybe), changes and cancellations by
 * their organizers, guests' answers to invitations sent from this account, and events added,
 * changed or deleted in a shared calendar, each seen with OK. Newest first. Read from the
 * library (the last pass's `ca/notifications`); an answer or an OK takes the item away at once
 * and reaches Apple behind (outbox).
 */
import { useEffect, useRef } from "react";
import { useI18n, type Key } from "../../lib/i18n";
import type { Answer, InboxItem } from "../../lib/ipc";
import { dateOf } from "./model";

/** Calendar's answers, in its order. */
export const ANSWERS: { answer: Answer; label: Key }[] = [
  { answer: "accepted", label: "calendar.invite.accept" },
  { answer: "tentative", label: "calendar.invite.maybe" },
  { answer: "declined", label: "calendar.invite.decline" },
];

export function Inbox({
  items,
  colourOf,
  calendarTitleOf,
  onAnswer,
  onDismiss,
  onOpen,
  onClose,
}: {
  items: InboxItem[];
  colourOf: (calendarGuid: string | null) => string;
  calendarTitleOf: (calendarGuid: string | null) => string;
  onAnswer: (item: InboxItem, answer: Answer) => void;
  onDismiss: (item: InboxItem) => void;
  onOpen: (item: InboxItem) => void;
  onClose: () => void;
}) {
  const words = useI18n();
  const { t, dateText, timeText } = words;
  const unknown = t("calendar.inbox.unknown");
  const box = useRef<HTMLDivElement | null>(null);
  // Focus inside it as it opens, and back on it when an item answered leaves with its button,
  // so Escape and a click elsewhere put it away.
  useEffect(() => box.current?.focus(), []);
  const when = (i: InboxItem) => {
    if (i.startsAt === null) return null;
    const d = dateOf(i.startsAt);
    const day = dateText(d, { weekday: "long", day: "numeric", month: "long" });
    return i.allDay ? day : `${day}, ${timeText(d, { hour: "numeric", minute: "2-digit" })}`;
  };
  // What the item says, beside its title: who it is from and what they did.
  const said = (i: InboxItem) => {
    const name = i.from ?? unknown;
    const calendar = calendarTitleOf(i.calendarGuid);
    switch (i.kind) {
      case "invitation": return t("calendar.inbox.from", { name });
      case "update": return t("calendar.inbox.updatedBy", { name });
      case "cancelled": return t("calendar.inbox.cancelled", { name });
      case "reply": return t(i.answer === "accepted" ? "calendar.inbox.repliedAccepted" : i.answer === "declined" ? "calendar.inbox.repliedDeclined" : "calendar.inbox.repliedMaybe", { name });
      case "added": return t("calendar.inbox.added", { name, calendar });
      case "changed": return t("calendar.inbox.changed", { name, calendar });
      case "deleted": return t("calendar.inbox.deleted", { name, calendar });
    }
  };
  return (
    <div
      className="popover cx-inbox"
      role="dialog"
      aria-label={t("calendar.inbox.title")}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.stopPropagation();
          onClose();
        }
      }}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) onClose();
      }}
      tabIndex={-1}
      ref={box}
    >
      {items.length === 0 ? (
        <p className="cx-inbox-none">{t("calendar.inbox.empty")}</p>
      ) : (
        <ul className="cx-inbox-list">
          {items.map((i) => {
            const day = when(i);
            const gone = i.kind === "cancelled" || i.kind === "deleted";
            const title = i.title || t("calendar.newEvent");
            return (
              <li key={i.guid} className="cx-inbox-item" style={{ "--cal": colourOf(i.calendarGuid) } as React.CSSProperties}>
                {/* The event itself, opened where it falls; not one that is gone. */}
                {gone ? (
                  <p className="cx-inbox-title">{title}</p>
                ) : (
                  <button type="button" className="cx-inbox-title is-link" onClick={() => onOpen(i)}>
                    {title}
                  </button>
                )}
                {day && <p className="cx-inbox-when">{day}</p>}
                <p className="cx-inbox-said" title={i.fromEmail ?? undefined}>{said(i)}</p>
                <div className="cx-inbox-actions">
                  {i.kind === "invitation" || i.kind === "update" ? (
                    ANSWERS.map((a) => (
                      <button key={a.answer} type="button" className="quiet" aria-label={`${t(a.label)}, ${title}`} onClick={() => { box.current?.focus(); onAnswer(i, a.answer); }}>
                        {t(a.label)}
                      </button>
                    ))
                  ) : (
                    <button type="button" className="quiet" aria-label={`${t("calendar.inbox.ok")}, ${title}`} onClick={() => { box.current?.focus(); onDismiss(i); }}>
                      {t("calendar.inbox.ok")}
                    </button>
                  )}
                </div>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
