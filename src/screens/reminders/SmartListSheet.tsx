import { useEffect, useRef, useState } from "react";
import { ListFilter } from "lucide-react";
import { Portal } from "../../components/Portal";
import { Picker } from "../../components/Picker";
import { ListEmblem } from "../../components/Glyph";
import { useModalFocus } from "../../lib/focus";
import { composing } from "../../lib/keys";
import { useI18n, type Key } from "../../lib/i18n";
import { remindersApi, type ReminderList, type ReminderSmartList, type SmartDate, type SmartRules, type SmartUnit, type TagCount } from "../../lib/ipc";

/** Apple's twelve list colours, keyed by the name iCloud resolves a colour by. */
export const LIST_COLOURS = [
  { key: "red", hex: "#FF3B30" }, { key: "orange", hex: "#FF9500" }, { key: "yellow", hex: "#FFCC00" },
  { key: "green", hex: "#34C759" }, { key: "lightBlue", hex: "#51AAF2" }, { key: "blue", hex: "#007AFF" },
  { key: "indigo", hex: "#5856D6" }, { key: "pink", hex: "#EA426A" }, { key: "purple", hex: "#C077DB" },
  { key: "brown", hex: "#A2845E" }, { key: "gray", hex: "#5B6770" }, { key: "rose", hex: "#D9A69F" },
] as const;

const NO_RULES: SmartRules = {
  matchAll: true, tags: null, date: null, time: null, flagged: false, priorities: [], lists: null, kept: [],
};

const PRIORITY_ORDER = ["high", "medium", "low", "none"] as const;
const TIMES = ["any", "morning", "afternoon", "evening", "night", "noTime"] as const;
const UNITS: SmartUnit[] = ["hour", "day", "week", "month", "year"];
const UNIT_WORD: Record<SmartUnit, string> = { hour: "Hour", day: "Day", week: "Week", month: "Month", year: "Year" };
const DATE_KINDS = ["any", "noDate", "today", "on", "before", "after", "between", "next", "past"] as const;

/** Today as `YYYY-MM-DD`, on this computer's clock. */
function todayDay(): string {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** A date rule of `kind`, keeping what the one before had that still fits. */
function dateOf(kind: (typeof DATE_KINDS)[number], was: SmartDate | null): SmartDate {
  const day = was && "day" in was ? was.day : was && "from" in was ? was.from : todayDay();
  const count = was && "count" in was ? was.count : 1;
  const unit = was && "unit" in was ? was.unit : "day";
  switch (kind) {
    case "today": return { kind, pastDue: false };
    case "on": case "before": case "after": return { kind, day };
    case "between": return { kind, from: day, to: was && "to" in was ? was.to : day };
    case "next": return { kind, count, unit, pastDue: false };
    case "past": return { kind, count, unit };
    default: return { kind };
  }
}

/** Include, then leave out, then neither: a chip clicked round, as the iPhone's tag picker does. */
function cycle(rule: { include: string[]; exclude: string[] }, name: string, same: (a: string, b: string) => boolean) {
  const inc = rule.include.some((x) => same(x, name));
  const exc = rule.exclude.some((x) => same(x, name));
  return {
    include: inc ? rule.include.filter((x) => !same(x, name)) : exc ? rule.include : [...rule.include, name],
    exclude: inc ? [...rule.exclude, name] : rule.exclude.filter((x) => !same(x, name)),
  };
}

/**
 * A smart list made or changed, as Reminders' New List ▸ Make into Smart List and its Show
 * List Info have it (support.apple.com/guide/reminders/remnd2af5dd5): a name and a colour,
 * whether reminders must match all the filters or any, and the filters themselves — Tags,
 * Date, Time, Flag, Priority and Lists. A filter set on another device that isn't offered
 * here (a place) is kept exactly as it was.
 */
export function SmartListSheet({ list, lists, tags, onClose, onSave }: {
  /** The list being changed, or null for a new one. */
  list: ReminderSmartList | null;
  lists: ReminderList[];
  tags: TagCount[];
  onClose: () => void;
  onSave: (title: string, rules: SmartRules, colour: string | null) => Promise<boolean>;
}) {
  const { t } = useI18n();
  const [title, setTitle] = useState(list?.title ?? "");
  const current = LIST_COLOURS.find((c) => c.hex.toLowerCase() === (list?.colour ?? "").toLowerCase())?.key ?? null;
  const [colour, setColour] = useState<string | null>(current ?? (list ? null : "blue"));
  const shown = LIST_COLOURS.find((c) => c.key === colour)?.hex ?? list?.colour ?? "var(--sk-gray)";
  const [rules, setRules] = useState<SmartRules | null>(list ? null : NO_RULES);
  const [saving, setSaving] = useState(false);
  // An existing list's filters not read: nothing to edit, and Done held back, so an empty set
  // never replaces them at Apple.
  const [unread, setUnread] = useState(false);
  const sheet = useRef<HTMLDivElement | null>(null);
  useModalFocus(sheet);
  useEffect(() => {
    if (!list) return undefined;
    let live = true;
    remindersApi.smartRules(list.guid).then(
      (r) => live && setRules(r),
      () => live && setUnread(true),
    );
    return () => {
      live = false;
    };
  }, [list]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const set = (change: Partial<SmartRules>) => setRules((r) => (r ? { ...r, ...change } : r));
  const anyOn = Boolean(rules && (rules.tags || rules.date || rules.time || rules.flagged || rules.priorities.length || rules.lists || rules.kept.length));
  // A Tags or Lists filter turned on holds nothing back until something is chosen in it.
  const tagsChosen = !rules?.tags || rules.tags.any || rules.tags.untagged || rules.tags.include.length + rules.tags.exclude.length > 0;
  const listsChosen = !rules?.lists || rules.lists.include.length + rules.lists.exclude.length > 0;
  const canSave = Boolean(rules && title.trim() && anyOn && tagsChosen && listsChosen && !saving);
  const save = async () => {
    if (!rules || !canSave) return;
    setSaving(true);
    const done = await onSave(title.trim(), rules, colour);
    setSaving(false);
    if (done) onClose();
  };
  const heading = list ? t("reminders.listInfoTitle", { title: list.title ?? t("reminders.smartList") }) : t("reminders.smartRules.newSmartList");
  const sameTag = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
  const sameList = (a: string, b: string) => a.toUpperCase() === b.toUpperCase();
  const chipState = (rule: { include: string[]; exclude: string[] }, name: string, same: (a: string, b: string) => boolean) =>
    rule.include.some((x) => same(x, name)) ? "in" : rule.exclude.some((x) => same(x, name)) ? "out" : "off";
  const chipLabel = (state: string, name: string) =>
    state === "in" ? t("reminders.smartRules.included", { name }) : state === "out" ? t("reminders.smartRules.leftOut", { name }) : name;

  /** One filter: its switch, and once on, what it asks. */
  const filter = (key: string, label: string, on: boolean, toggle: (on: boolean) => void, body?: React.ReactNode) => (
    <div className={`rx-rule${on ? " is-on" : ""}`} key={key}>
      <label className="rx-switch rx-rule-head">
        <input type="checkbox" role="switch" checked={on} onChange={(e) => toggle(e.target.checked)} />
        <span className="switch" aria-hidden="true" />
        <span className="rx-rule-name">{label}</span>
      </label>
      {on && body && <div className="rx-rule-body">{body}</div>}
    </div>
  );

  const date = rules?.date ?? null;
  const dateBody = date && (
    <>
      <Picker
        label={t("reminders.date")}
        value={date.kind}
        onChange={(k) => set({ date: dateOf(k as (typeof DATE_KINDS)[number], date) })}
        options={DATE_KINDS.map((k) => ({ value: k, label: t(`reminders.smartRules.date.${k}` as Key) }))}
      />
      {"day" in date && (
        <input type="date" className="field rx-rule-day" aria-label={t("reminders.smartRules.day")} value={date.day}
          onChange={(e) => e.target.value && set({ date: { ...date, day: e.target.value } })} />
      )}
      {date.kind === "between" && (
        <>
          <input type="date" className="field rx-rule-day" aria-label={t("reminders.smartRules.from")} value={date.from}
            onChange={(e) => e.target.value && set({ date: { ...date, from: e.target.value } })} />
          <input type="date" className="field rx-rule-day" aria-label={t("reminders.smartRules.to")} value={date.to} min={date.from}
            onChange={(e) => e.target.value && set({ date: { ...date, to: e.target.value } })} />
        </>
      )}
      {"count" in date && (
        <>
          <input type="number" className="field rx-rule-count" min={1} max={9999} aria-label={t("reminders.smartRules.count")} value={date.count}
            onChange={(e) => set({ date: { ...date, count: Math.max(1, Math.min(9999, Math.round(Number(e.target.value)) || 1)) } })} />
          <Picker
            label={t("reminders.smartRules.unit")}
            value={date.unit}
            onChange={(u) => set({ date: { ...date, unit: u as SmartUnit } })}
            options={UNITS.map((u) => ({ value: u, label: t(`reminders.unit.${UNIT_WORD[u]}${date.count === 1 ? "One" : "Many"}` as Key) }))}
          />
        </>
      )}
      {"pastDue" in date && (
        <label className="rx-check">
          <input type="checkbox" checked={date.pastDue} onChange={(e) => set({ date: { ...date, pastDue: e.target.checked } })} />
          {t("reminders.smartRules.includePastDue")}
        </label>
      )}
    </>
  );

  const tagRule = rules?.tags ?? null;
  const tagMode = !tagRule ? "chosen" : tagRule.any ? "any" : tagRule.untagged ? "untagged" : "chosen";
  const tagBody = tagRule && (
    <>
      <Picker
        label={t("reminders.tags")}
        value={tagMode === "chosen" ? (tagRule.matchAll ? "all" : "some") : tagMode}
        onChange={(m) => set({ tags: { ...tagRule, any: m === "any", untagged: m === "untagged", matchAll: m === "all" ? true : m === "some" ? false : tagRule.matchAll } })}
        options={[
          { value: "some", label: t("reminders.smartRules.anySelectedTag") },
          { value: "all", label: t("reminders.smartRules.allSelectedTags") },
          { value: "any", label: t("reminders.smartRules.anyTag"), divider: true },
          { value: "untagged", label: t("reminders.smartRules.untagged") },
        ]}
      />
      {tagMode === "chosen" && (
        tags.length === 0 && tagRule.include.length + tagRule.exclude.length === 0 ? (
          <p className="rx-rule-note">{t("reminders.smartRules.noTags")}</p>
        ) : (
          <div className="rx-rule-chips" role="group" aria-label={t("reminders.tags")}>
            {[...new Map([...tags.map((x) => x.name), ...tagRule.include, ...tagRule.exclude].map((n) => [n.toLowerCase(), n])).values()].map((name) => {
              const state = chipState(tagRule, name, sameTag);
              return (
                <button key={name} type="button" className="rx-rule-chip" data-state={state} aria-label={chipLabel(state, `#${name}`)}
                  onClick={() => set({ tags: { ...tagRule, ...cycle(tagRule, name, sameTag) } })}>
                  #{name}
                </button>
              );
            })}
          </div>
        )
      )}
      {tagMode === "chosen" && <p className="rx-rule-note">{t("reminders.smartRules.chipHint")}</p>}
    </>
  );

  const listRule = rules?.lists ?? null;
  const listBody = listRule && (
    <>
      <div className="rx-rule-chips" role="group" aria-label={t("reminders.lists")}>
        {lists.map((l) => {
          const state = chipState(listRule, l.guid, sameList);
          return (
            <button key={l.guid} type="button" className="rx-rule-chip" data-state={state} aria-label={chipLabel(state, l.title)}
              onClick={() => set({ lists: cycle(listRule, l.guid, sameList) })}>
              <span className="rx-rule-dot" style={{ background: l.colour ?? "var(--sk-blue)" }} aria-hidden="true" />
              {l.title}
            </button>
          );
        })}
      </div>
      <p className="rx-rule-note">{t("reminders.smartRules.chipHint")}</p>
    </>
  );

  return (
    <Portal>
      <div className="modal-veil" onClick={onClose}>
        <div ref={sheet} className="modal-sheet rx-info rx-smart-sheet" role="dialog" aria-modal="true" aria-label={heading} onClick={(e) => e.stopPropagation()}>
          <h2>{heading}</h2>
          <span className="rx-info-mark" style={{ background: shown }} aria-hidden="true">
            {list?.emblem ? <ListEmblem emblem={list.emblem} /> : <ListFilter strokeWidth={2.25} />}
          </span>
          <input
            className="field rx-info-name"
            value={title}
            placeholder={t("reminders.listName")}
            aria-label={t("reminders.listName")}
            style={{ color: `color-mix(in srgb, ${shown} 55%, var(--text))` }}
            autoFocus
            onChange={(e) => setTitle(e.target.value)}
            onKeyDown={(e) => !composing(e) && e.key === "Enter" && void save()}
          />
          <div className="rx-info-colours" role="radiogroup" aria-label={t("ui.colour")}>
            {LIST_COLOURS.map((c) => (
              <button key={c.key} role="radio" aria-checked={colour === c.key} aria-label={c.key}
                className={`rx-info-swatch${colour === c.key ? " is-on" : ""}`} style={{ background: c.hex }} onClick={() => setColour(c.key)} />
            ))}
          </div>
          {unread && <p className="rx-rule-note" role="alert">{t("reminders.smartRules.unreadable")}</p>}
          {rules && (
            <div className="rx-rules">
              <div className="rx-rules-match">
                <span>{t("reminders.smartRules.matching")}</span>
                <Picker
                  label={t("reminders.smartRules.matching")}
                  value={rules.matchAll ? "all" : "any"}
                  onChange={(v) => set({ matchAll: v === "all" })}
                  options={[{ value: "all", label: t("reminders.smartRules.allFilters") }, { value: "any", label: t("reminders.smartRules.anyFilter") }]}
                />
              </div>
              {filter("tags", t("reminders.tags"), Boolean(rules.tags),
                (on) => set({ tags: on ? { any: false, untagged: false, include: [], exclude: [], matchAll: false } : null }), tagBody)}
              {filter("date", t("reminders.date"), Boolean(rules.date), (on) => set({ date: on ? { kind: "today", pastDue: false } : null }), dateBody)}
              {filter("time", t("reminders.time"), Boolean(rules.time), (on) => set({ time: on ? "morning" : null }),
                rules.time && (
                  <Picker label={t("reminders.time")} value={rules.time} onChange={(v) => set({ time: v as SmartRules["time"] })}
                    options={TIMES.map((x) => ({ value: x, label: t(`reminders.smartRules.time.${x}` as Key) }))} />
                ))}
              {filter("flag", t("reminders.smart.flagged"), rules.flagged, (on) => set({ flagged: on }))}
              {filter("priority", t("reminders.priorityLabel"), rules.priorities.length > 0,
                (on) => set({ priorities: on ? ["high"] : [] }),
                <div className="rx-rule-chips" role="group" aria-label={t("reminders.priorityLabel")}>
                  {PRIORITY_ORDER.map((p) => {
                    const on = rules.priorities.includes(p);
                    return (
                      <button key={p} type="button" className="rx-rule-chip" data-state={on ? "in" : "off"} aria-pressed={on}
                        // The last one can't be turned off here: the switch above does that.
                        onClick={() => set({ priorities: on ? (rules.priorities.length > 1 ? rules.priorities.filter((x) => x !== p) : rules.priorities) : [...rules.priorities, p] })}>
                        {t(`reminders.priority.${p}` as Key)}
                      </button>
                    );
                  })}
                </div>)}
              {filter("lists", t("reminders.lists"), Boolean(rules.lists), (on) => set({ lists: on ? { include: [], exclude: [] } : null }), listBody)}
              {rules.kept.length > 0 && <p className="rx-rule-note">{t("reminders.smartRules.kept")}</p>}
            </div>
          )}
          <div className="sheet-actions rx-info-actions">
            <button className="quiet" onClick={onClose}>{t("ui.cancel")}</button>
            <button className="primary" onClick={() => void save()} disabled={!canSave}>{t("ui.done")}</button>
          </div>
        </div>
      </div>
    </Portal>
  );
}
