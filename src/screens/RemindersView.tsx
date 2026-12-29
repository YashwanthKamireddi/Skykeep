import { dayOf, pad2, useClock } from "../lib/when";
import { monthsBefore } from "../lib/monthsBefore";
import { Fragment, memo, useCallback, useEffect, useEffectEvent, useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useI18n, wordsNow, type Key, type Words } from "../lib/i18n";
import { AppFoot } from "../components/AppFoot";
import { refusedLink, outsideHref } from "../lib/links";
import { composing } from "../lib/keys";
import { useLeaveSave } from "../lib/leaveSave";
import { fadeIn, fadeOut } from "../lib/fade";
import { overlayOpen } from "../lib/screen";
import { useModalFocus } from "../lib/focus";
import { listen } from "@tauri-apps/api/event";
import { usePending } from "../lib/pending";
import { Unsent, Waiting } from "../components/Unsent";
import { useOutbox } from "../lib/outbox";
import { dismissToast, toast, useErrorToast } from "../components/Toast";
import { useConfirm } from "../components/Confirm";
import { EmptyState } from "../components/EmptyState";
import { SearchField } from "../components/SearchField";
import { PaneTitle } from "../components/PaneTitle";
import { Portal } from "../components/Portal";
import { DateField } from "../components/DateField";
import { TimeField } from "../components/TimeField";
import { AlarmClock, ChevronDown, ChevronLeft, ChevronRight, Link2, ListFilter, MapPin, MessageCircle, X } from "lucide-react";
import { icon } from "../components/icon";
import {
  api,
  MOST_AT_ONCE,
  messageOf,
  type Reminder,
  type ReminderGroup,
  type ReminderList,
  type ReminderSection,
  type ReminderCounts,
  type SmartList,
  remindersApi,
  reminderImageSrc,
  type ReminderDetail,
  type ReminderMore,
  type ReminderMarks,
  type RepeatRule,
  type ReminderSmartList,
  type SmartRules,
  type TagCount,
  REMINDER_URGENT,
  type UrgentRead,
  davAccountOf,
  davApi,
  type DavAccount,
} from "../lib/ipc";
import { Arriving } from "../components/EmptyState";
import { useArriving, useRevision } from "../lib/sync";
import { onFlush } from "../lib/flush";
import { Picker } from "../components/Picker";
import { RowMenu, type MenuEntry } from "../components/RowMenu";
import { Glyph, ListEmblem, type GlyphName, EMBLEM_PICKER } from "../components/Glyph";
import { parseReminder, understood, type QuickReminder } from "./reminderQuick.ts";
import { useReveal } from "../lib/reveal";
import { instantIn, wallIn, zoneName, type Wall } from "./calendar/model";
import { keepSame, same } from "../lib/same";
import { useArrivals } from "../lib/arrival";
import { carryLabel } from "../lib/dragPicture";
import { keepPlace, keptPlace } from "../lib/place";
import { useWindowed } from "../lib/windowed";
import { LIST_COLOURS, SmartListSheet } from "./reminders/SmartListSheet";
import { accentShades, hexRgb } from "../lib/palette";

/** The built-in views, in iCloud's order, each with its glyph and Skykeep's colour for it (the
 *  same as the Android app's). Each carries white glyphs at 3.5:1 or better. */
const SMART: { kind: SmartList; title: Key; glyph: GlyphName; colour: string }[] = [
  { kind: "today", title: "reminders.smart.today", glyph: "today", colour: "#2A82E0" },
  { kind: "scheduled", title: "reminders.smart.scheduled", glyph: "scheduled", colour: "#D84A3F" },
  { kind: "all", title: "reminders.smart.all", glyph: "all", colour: "#7A8796" },
  { kind: "flagged", title: "reminders.smart.flagged", glyph: "flagged", colour: "#B86E00" },
  { kind: "completed", title: "reminders.smart.completed", glyph: "completed", colour: "#778392" },
];

/** Pinned lists in the order they were pinned; one with no date last, in the lists' order. */
const pinOrder = (a: { l: ReminderList; i: number }, b: { l: ReminderList; i: number }) =>
  (a.l.pinnedAt ?? Infinity) - (b.l.pinnedAt ?? Infinity) || a.i - b.i;

/** Lists in the sidebar's order, then by name. */
const listOrder = (a: ReminderList | undefined, b: ReminderList | undefined) =>
  (a?.sortOrder ?? 0) - (b?.sortOrder ?? 0) || (a?.title ?? "").localeCompare(b?.title ?? "");

/** A list's own colour, or Skykeep's blue for one that has none. */
const colourOf = (list: ReminderList | undefined | null) =>
  list?.colour && /^#[0-9a-f]{6}$/i.test(list.colour) ? list.colour : "var(--sk-blue)";

/** Groups the viewer has folded shut, remembered on this computer. */
const FOLDED_KEY = "quince.reminders.folded";
function readFolded(): Set<string> {
  try {
    const raw = window.localStorage.getItem(FOLDED_KEY);
    return new Set(raw ? (JSON.parse(raw) as string[]) : []);
  } catch {
    return new Set();
  }
}

/** List sections folded away, kept on this computer: a convenience, so lost storage only
 *  unfolds them. */
function readFoldedSections(): Set<string> {
  try {
    return new Set(JSON.parse(localStorage.getItem("skykeep.reminders.folded") ?? "[]") as string[]);
  } catch {
    return new Set();
  }
}

/** Reminders whose subtasks are hidden, remembered on this computer, as the Mac keeps them. */
const HIDDEN_SUBTASKS_KEY = "quince.reminders.hiddenSubtasks";
function readHiddenSubtasks(): Set<string> {
  try {
    const raw = window.localStorage.getItem(HIDDEN_SUBTASKS_KEY);
    return new Set(raw ? (JSON.parse(raw) as string[]) : []);
  } catch {
    return new Set();
  }
}
function keepHiddenSubtasks(hidden: Set<string>) {
  try {
    window.localStorage.setItem(HIDDEN_SUBTASKS_KEY, JSON.stringify([...hidden]));
  } catch {
    // Without storage they still fold; it is forgotten on restart.
  }
}

/** End of today in the viewer's own timezone — the interface knows it, the backend doesn't. */
function endOfToday(): number {
  const d = new Date();
  return Math.floor(
    new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1).getTime() / 1000,
  );
}

/**
 * How many days apart two moments are, counted on a calendar rather than in milliseconds.
 *
 * Dividing by 86,400,000 is wrong on the two days a year a clock moves: a day is then
 * twenty-three hours or twenty-five, and something due tomorrow evening comes out as today.
 * Counting dates is right wherever the viewer is, including the places that never change.
 */
function daysApart(from: Date, to: Date): number {
  const noon = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate(), 12).getTime();
  return Math.round((noon(to) - noon(from)) / 86_400_000);
}

/**
 * When a reminder is due, said the way Apple says it.
 *
 * `dated` means the heading above already names the day — under "Tomorrow", Apple writes
 * "9:30 PM" and not "Tomorrow 9:30 PM". Saying it twice is the sort of thing that makes a
 * screen read as almost-right.
 */
/** A repeat in words, as the phone's Repeat row says it: "Daily", "Every 2 Weeks". */
function repeatWords({ t }: Words, r: { frequency: number; interval: number }): string {
  const unit = UNIT_KEYS[r.frequency] ?? "Day";
  if (r.interval === 1) return t(ADVERB_KEYS[r.frequency] ?? "reminders.repeat.daily");
  return t(`reminders.every.${unit}Many`, { count: r.interval });
}

function dueLabel(
  { t, dateText, timeText }: Words,
  seconds: number,
  dated: boolean,
  allDay: boolean | undefined,
  /** The local midnight that began today (ms), and whether the moment it is due has passed. */
  today: number,
  past: boolean,
): { text: string; overdue: boolean } {
  const due = new Date(seconds * 1000);
  const days = daysApart(new Date(today), due);
  // A day has no time to show, and is overdue only once the day itself has passed.
  if (allDay) {
    if (dated || days === 0) return { text: dated ? "" : t("reminders.today"), overdue: false };
    if (days === 1) return { text: t("reminders.tomorrow"), overdue: false };
    return { text: dateText(due, { day: "numeric", month: "short" }), overdue: days < 0 };
  }
  const time = timeText(due, {
    hour: "numeric",
    minute: "2-digit",
  });
  if (dated) {
    return { text: time, overdue: days < 0 || (days === 0 && past) };
  }
  if (days < 0)
    return {
      text: dateText(due, {
        day: "numeric",
        month: "short",
      }),
      overdue: true,
    };
  if (days === 0)
    return { text: t("reminders.todayAt", { time }), overdue: past };
  if (days === 1) return { text: t("reminders.tomorrowAt", { time }), overdue: false };
  return {
    text: dateText(due, { day: "numeric", month: "short" }),
    overdue: false,
  };
}

/** Apple's scale, and the marks its own app puts before a title. */
const PRIORITIES = [
  { value: 0, label: "reminders.priority.none" as Key, mark: "" },
  { value: 1, label: "reminders.priority.high" as Key, mark: "!!!" },
  { value: 5, label: "reminders.priority.medium" as Key, mark: "!!" },
  { value: 9, label: "reminders.priority.low" as Key, mark: "!" },
] as const;

const priorityMark = (priority: number) =>
  PRIORITIES.find((p) => p.value === priority)?.mark ?? "";

/** Each frequency's word in the locale files, by Apple's frequency number. */
const UNIT_KEYS = ["Day", "Week", "Month", "Year", "Hour"] as const;
const ADVERB_KEYS: Key[] = ["reminders.repeat.daily", "reminders.repeat.weekly", "reminders.repeat.monthly", "reminders.repeat.yearly", "reminders.repeat.hourly"];
/** Weekday and month names in the reader's language, from the system's own calendar data. */
const weekdayShort = ({ dateText }: Words, i: number) => dateText(new Date(2023, 0, 1 + i), { weekday: "short" });
const weekdayName = ({ dateText }: Words, i: number) => dateText(new Date(2023, 0, 1 + i), { weekday: "long" });
const monthShort = ({ dateText }: Words, i: number) => dateText(new Date(2023, i, 1), { month: "short" });
/** "Monday and Tuesday", "星期一和星期二": a list as the language joins one. */
const list = ({ lang }: Words, items: string[], style: "long" | "narrow" = "long") =>
  new Intl.ListFormat(lang, { style, type: "conjunction" }).format(items);

/**
 * The iPhone's Repeat menu, in its order. Each preset is a frequency and an interval, which
 * is how the phone writes them; Weekdays and Weekends are weekly with chosen days (1 Sunday …
 * 7 Saturday), as the phone writes those.
 */
const WEEKDAYS = [2, 3, 4, 5, 6];
const WEEKENDS = [1, 7];
const REPEATS: { key: string; label: Key; repeat: { frequency: number; interval: number } | null; days?: number[]; divider?: boolean; disabled?: boolean }[] = [
  { key: "never", label: "reminders.repeat.never" as Key, repeat: null },
  { key: "4:1", label: "reminders.repeat.hourly" as Key, repeat: { frequency: 4, interval: 1 }, divider: true },
  { key: "0:1", label: "reminders.repeat.daily" as Key, repeat: { frequency: 0, interval: 1 } },
  { key: "weekdays", label: "reminders.repeat.weekdays" as Key, repeat: { frequency: 1, interval: 1 }, days: WEEKDAYS },
  { key: "weekends", label: "reminders.repeat.weekends" as Key, repeat: { frequency: 1, interval: 1 }, days: WEEKENDS },
  { key: "1:1", label: "reminders.repeat.weekly" as Key, repeat: { frequency: 1, interval: 1 } },
  { key: "1:2", label: "reminders.repeat.biweekly" as Key, repeat: { frequency: 1, interval: 2 } },
  { key: "2:1", label: "reminders.repeat.monthly" as Key, repeat: { frequency: 2, interval: 1 } },
  { key: "2:3", label: "reminders.repeat.every3Months" as Key, repeat: { frequency: 2, interval: 3 } },
  { key: "2:6", label: "reminders.repeat.every6Months" as Key, repeat: { frequency: 2, interval: 6 } },
  { key: "3:1", label: "reminders.repeat.yearly" as Key, repeat: { frequency: 3, interval: 1 } },
  { key: "custom", label: "reminders.repeat.custom" as Key, repeat: null, divider: true },
];
/** The Custom screen's Frequency menu, in the phone's order. */
const FREQUENCIES = [
  { value: "4", label: "reminders.repeat.hourly" as Key },
  { value: "0", label: "reminders.repeat.daily" as Key },
  { value: "1", label: "reminders.repeat.weekly" as Key },
  { value: "2", label: "reminders.repeat.monthly" as Key },
  { value: "3", label: "reminders.repeat.yearly" as Key },
];

const sameDays = (a: number[], b: number[]) => a.length === b.length && a.every((d, i) => d === b[i]);

/** Which choice a reminder's rule is: a preset — Weekdays and Weekends by their days — or
 *  Custom for any other schedule. */
function repeatKey(r: Reminder, rule?: RepeatRule | null, days: number[] = rule?.daysOfWeek ?? []): string {
  if (r.recurFrequency === null || r.recurFrequency === undefined) return "never";
  if (rule && rule.other.length > 0) return "custom";
  const every = r.recurInterval ?? 1;
  if (days.length > 0) {
    if (r.recurFrequency !== 1 || every !== 1) return "custom";
    return sameDays(days, WEEKDAYS) ? "weekdays" : sameDays(days, WEEKENDS) ? "weekends" : "custom";
  }
  const key = `${r.recurFrequency}:${every}`;
  return REPEATS.some((option) => option.key === key && option.repeat && !option.days) ? key : "custom";
}

/** "Every day", "Every 2 weeks" — or null when this happens only once. */
function repeatLabel({ t }: Words, r: Reminder): string | null {
  if (r.recurFrequency === null || r.recurFrequency === undefined) return null;
  const unit = UNIT_KEYS[r.recurFrequency];
  if (!unit) return t("reminders.repeat.repeats");
  const every = r.recurInterval ?? 1;
  return every > 1 ? t(`reminders.every.${unit}Many`, { count: every }) : t(`reminders.every.${unit}`);
}

/**
 * The word Apple puts beside the repeat arrow: Daily, Weekly, Monthly, Yearly.
 *
 * The arrow alone says something repeats without saying how often, which is the one thing
 * worth knowing about it at a glance.
 */
function repeatWord(words: Words, r: Reminder, days: number[] = []): string | null {
  const { t } = words;
  if (r.recurFrequency === null || r.recurFrequency === undefined) return null;
  if (r.recurFrequency === 1 && (r.recurInterval ?? 1) === 1 && days.length > 0) {
    if (sameDays(days, WEEKDAYS)) return t("reminders.repeat.weekdays");
    if (sameDays(days, WEEKENDS)) return t("reminders.repeat.weekends");
    return list(words, days.map((d) => weekdayShort(words, d - 1)), "narrow");
  }
  if ((r.recurInterval ?? 1) > 1) return repeatLabel(words, r);
  return t(ADVERB_KEYS[r.recurFrequency] ?? "reminders.repeat.repeats");
}

/**
 * An all-day date as Apple keeps it is that day's midnight in UTC. Shown and grouped here at
 * the same day's local midnight — read as a moment, the 17th's UTC midnight is the evening of
 * the 16th west of Greenwich, and a day reminder would drift into the day before.
 */
const dayToLocal = (utc: number) => {
  const d = new Date(utc * 1000);
  return Math.floor(new Date(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate()).getTime() / 1000);
};
const dayToUtc = (value: string) => {
  const [y, m, d] = value.split("-").map(Number);
  return Math.floor(Date.UTC(y, m - 1, d) / 1000);
};
/**
 * The backend's answer when a reminder acted on is not in the library at all (REMINDER_GONE in
 * lib.rs) — gone from iCloud and synced away. Answered with a quiet re-read, never a notice.
 */
const REMINDER_GONE = "reminder-gone";
/** A row shown for a reminder still being added, before Apple has given it an id. */
const STAND_IN = "pending:";

const asShown = (r: Reminder): Reminder =>
  r.allDay && r.dueAt !== null ? { ...r, dueAt: dayToLocal(r.dueAt) } : r;


/**
 * Tags, links, early alerts and sections can be changed from here: on since each was seen on
 * his iPhone as written (2026-10-22). Mirrors `REMINDER_DETAIL_WRITES` in
 * crates/quince-icloud/src/reminders_details.rs: turn both on together.
 */
const REMINDER_DETAIL_WRITES = true;

/**
 * Whether a list or reminder is iCloud's. Another account's (a CalDAV server's) holds tasks,
 * and its server keeps no tags, links, early alerts, sections, hand order, repeat rule or
 * icon: those are offered on iCloud's alone.
 */
const isICloud = (guid: string) => davAccountOf(guid) === null;

/** A reminder moves only between lists of the same account, as each is another server. */
const sameAccount = (a: string, b: string) => davAccountOf(a) === davAccountOf(b);

/** Apple's early-alert units, by its numbering. */
const ALERT_UNITS = ["minute", "hour", "day", "week", "month"] as const;
/** "30 minutes before", "1 day before" — the phone's Early Reminder words. */
function earlyText(count: number, unit: number): string {
  const word = ALERT_UNITS[unit] ?? "minute";
  return `${count} ${word}${count === 1 ? "" : "s"} before`;
}
/** What the phone's Early Reminder menu offers, as [count, unit]. */
const EARLY_CHOICES: [number, number][] = [
  [5, 0], [15, 0], [30, 0], [1, 1], [2, 1], [1, 2], [2, 2], [1, 3], [1, 4],
];

/** This computer's own zone. */
const LOCAL_ZONE = Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
/** "11:00 AM GMT-4": a time on another zone's clock, as the phone writes it in a row. */
function zonedClock({ dateLocale, withHourCycle }: Words, zone: string, s: number): string {
  try {
    const time = new Intl.DateTimeFormat(dateLocale(), withHourCycle({ hour: "numeric", minute: "2-digit", timeZone: zone })).format(new Date(s * 1000));
    return `${time} ${zoneName(zone, s).offset.replace("−", "-")}`;
  } catch {
    return "";
  }
}
/** A link as the phone's chip shows it: its site, without "www.". */
const hostOf = (url: string) => {
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return url.replace(/^https?:\/\//, "").replace(/\/.*$/, "");
  }
};

/** The zone a reminder's time is read in: its own, or this computer's. */
const zoneOf = (r: Reminder) => r.timezone || LOCAL_ZONE;
/** This computer's clock reading at `s`. */
const localWall = (s: number): Wall => {
  const d = new Date(s * 1000);
  return { y: d.getFullYear(), m: d.getMonth() + 1, d: d.getDate(), h: d.getHours(), min: d.getMinutes() };
};
/** "2026-10-22" and "11:00" on the clock of `zone`, as an instant. */
function timedInstant(day: string, time: string, zone: string): number {
  const [y, m, d] = day.split("-").map(Number);
  const [h, min] = time.split(":").map(Number);
  return instantIn(zone, { y, m, d, h, min });
}

/** A smart list's own colour, or Skykeep's grey for one that has none. */
const smartColour = (s: ReminderSmartList) =>
  s.colour && /^#[0-9a-f]{6}$/i.test(s.colour) ? s.colour : "var(--sk-gray)";

type Selection =
  | { type: "smart"; kind: SmartList }
  | { type: "list"; guid: string }
  | { type: "tag"; name: string }
  | { type: "custom"; guid: string };

const TODAY: Selection = { type: "smart", kind: "today" };

/** A selection as stored (lib/place): shaped like one, whether or not it still exists. */
const isSelection = (c: unknown): c is Selection => {
  if (!c || typeof c !== "object") return false;
  const s = c as Record<string, unknown>;
  if (s.type === "smart") return SMART.some((x) => x.kind === s.kind);
  if (s.type === "list" || s.type === "custom") return typeof s.guid === "string";
  return s.type === "tag" && typeof s.name === "string";
};

const sameSelection = (a: Selection, b: Selection) =>
  a.type === b.type &&
  (a.type === "smart" ? a.kind === (b as typeof a).kind
    : a.type === "tag" ? a.name === (b as typeof a).name
      : a.guid === (b as typeof a).guid);

export function RemindersView() {
  // Through the hook, so the screen draws again in a language chosen while it is open.
  const words = useI18n();
  const { dateText, plural, t } = words;
  const [lists, setLists] = useState<ReminderList[]>([]);
  /** Calendar accounts other than iCloud, whose lists of tasks follow iCloud's in the sidebar. */
  const [accounts, setAccounts] = useState<DavAccount[]>([]);
  /** Each list by its id: every row looks its own up, and a search through the array per row
   *  was a thousand walks of it per draw. */
  const listById = useMemo(() => new Map(lists.map((l) => [l.guid, l])), [lists]);
  const focusedBeforePress = useRef<Element | null>(null);
  // A field being typed in is saved as it is left (its blur). Quit, sign-out and a real close
  // leave no field (lib/flush.ts): before the window goes, the field is left, so what was typed
  // is written down as a click away would have, and given a moment to reach the library.
  useEffect(
    () =>
      onFlush(async () => {
        const typing = document.activeElement as HTMLElement | null;
        if (typing && (typing.matches("input, textarea") || typing.isContentEditable)) {
          typing.blur();
          await new Promise((done) => setTimeout(done, 300));
        }
      }),
    [],
  );
  /** A reminder's menu, from a right-click on its row. */
  const [rowMenu, setRowMenu] = useState<{ reminder: Reminder; at: { x: number; y: number; alignRight: boolean } } | null>(null);
  /** A list's menu, from its ⋯ or a right-click. */
  const [listMenu, setListMenu] = useState<{ list: ReminderList; at: { x: number; y: number; alignRight: boolean } } | null>(null);
  /** A custom smart list's menu, from its row's ⋯ or a right-click. */
  const [smartMenu, setSmartMenu] = useState<{ list: ReminderSmartList; at: { x: number; y: number; alignRight: boolean } } | null>(null);
  const [sectionMenu, setSectionMenu] = useState<{ guid: string; at: { x: number; y: number; alignRight: boolean } } | null>(null);
  /** The smart list editor: a new one (`list` null), or the list being changed. */
  const [smartEdit, setSmartEdit] = useState<{ list: ReminderSmartList | null } | null>(null);
  /** The list whose List Details sheet is open. */
  const [infoFor, setInfoFor] = useState<ReminderList | null>(null);
  const [groups, setGroups] = useState<ReminderGroup[]>([]);
  const [folded, setFolded] = useState<Set<string>>(readFolded);
  /** Reminders whose subtasks are folded away under them (the arrow beside one, Ctrl+E). */
  const [hiddenSubtasks, setHiddenSubtasks] = useState<Set<string>>(readHiddenSubtasks);
  const foldSubtasks = useCallback((guid: string) => {
    setHiddenSubtasks((was) => {
      const next = new Set(was);
      if (next.has(guid)) next.delete(guid);
      else next.add(guid);
      keepHiddenSubtasks(next);
      return next;
    });
  }, []);
  const toggleFolded = useCallback((guid: string) => {
    setFolded((was) => {
      const next = new Set(was);
      if (next.has(guid)) next.delete(guid);
      else next.add(guid);
      try {
        window.localStorage.setItem(FOLDED_KEY, JSON.stringify([...next]));
      } catch {
        // Without storage the fold still works; it is forgotten on restart.
      }
      return next;
    });
  }, []);
  /**
   * What was picked, and what the pane shows. The sidebar answers a click at once from
   * `picked`; the pane moves to it only when the picked view's reminders and headings have
   * arrived, and takes all of them in one draw. Moving the heading first left the new
   * list's title over the old list's reminders for a moment — the flicker on every switch.
   */
  /** Where Reminders was left (lib/place): that view, and that reminder's details open in it,
   *  once both are known to still be there. Read once; null once settled, either way. */
  const [left] = useState(() => keptPlace("reminders", isSelection));
  /** Whether where it was left is settled: until then nothing is kept over it. */
  const [placed, setPlaced] = useState(left === null);
  const [picked, setSelection] = useState<Selection>(() => left?.container ?? TODAY);
  const [selection, setShown] = useState<Selection>(picked);
  // A reminder found by the search across everything: its list opened, its details shown,
  // and its row brought into view once the list has come.
  const revealing = useRef<string | null>(null);
  const [openGuid, setOpenGuid] = useState<string | null>(null);
  useReveal("reminders", (r) => {
    if (r.within) setSelection({ type: "list", guid: r.within });
    revealing.current = r.id;
    setOpenGuid(r.id);
  });
  const [items, setItems] = useState<Reminder[]>([]);
  /** How many reads of the view's reminders have landed. */
  const [itemsIn, setItemsIn] = useState(0);
  // Info belongs to the view it was opened in; another view starts with it closed — unless
  // the search across everything is opening this very reminder.
  useEffect(() => {
    if (!revealing.current) setOpenGuid(null);
  }, [picked]);
  useEffect(() => {
    const id = revealing.current;
    if (!id || !items.some((r) => r.guid === id)) return;
    revealing.current = null;
    requestAnimationFrame(() =>
      document.querySelector(`.rx-row [aria-label="${CSS.escape(t("reminders.renameItem", { title: items.find((r) => r.guid === id)?.title ?? "" }))}"]`)
        ?.closest(".rx-row")
        ?.scrollIntoView({ block: "center" }),
    );
  }, [items, t]);
  const [showDone, setShowDone] = useState(false);
  const [syncing, setSyncing] = useState(false);
  /** Every reminder with a write still on its way — a set, since several can be at once. */
  /** The reminder open now — read after an await, when the one open before it may have changed. */
  const openRef = useRef<string | null>(null);
  useLayoutEffect(() => {
    openRef.current = openGuid;
  });
  const [newList, setNewList] = useState("");
  const [addingList, setAddingList] = useState(false);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useErrorToast(error, () => setError(null));
  const [confirm, confirmSheet] = useConfirm();
  const revision = useRevision("reminders");
  const arriving = useArriving("reminders");
  /** What each sidebar entry is holding. Apple puts a number on every one. */
  const [counts, setCounts] = useState<ReminderCounts | null>(null);
  /** The headings inside the list that is open, when a real list is open. */
  const [listSections, setListSections] = useState<ReminderSection[]>([]);
  /** Every tag on the account, with how many reminders still to do carry each. */
  const [tags, setTags] = useState<TagCount[]>([]);
  /** The account's tags by name, most used first: one array while they stay the same. */
  const tagNames = useMemo(
    () => [...tags].sort((a, b) => b.open - a.open || a.name.localeCompare(b.name)).map((x) => x.name),
    [tags],
  );
  /** Each reminder's tags, by its id — for the chips on its row. */
  const [tagsOf, setTagsOf] = useState<Map<string, string[]>>(() => new Map());
  /** Smart lists made by hand on the phone or Mac, and how many each holds now. */
  const [customLists, setCustomLists] = useState<ReminderSmartList[]>([]);
  const [customCounts, setCustomCounts] = useState<Map<string, number>>(() => new Map());
  /** Rules of the open smart list this app does not read yet. */
  const [unknownRules, setUnknownRules] = useState<string[]>([]);
  /** The open reminder's tags, link and early alerts. */
  const [detailOf, setDetailOf] = useState<ReminderDetail | null>(null);
  /** The rest of the open reminder's Details: its repeat whole, zone, Urgent, place, person. */
  const [moreOf, setMoreOf] = useState<ReminderMore | null>(null);
  /** Each row's marks beside its date, by reminder: Weekdays, Urgent, a place, a person, a link. */
  const [marks, setMarks] = useState<Map<string, ReminderMarks>>(() => new Map());
  /** Repeating reminders whose next tick is their last: past End Repeat, ticked means done. */
  const [ending, setEnding] = useState<Set<string>>(() => new Set());
  /** A repeating reminder that was just ticked forward, and where it landed. */
  const [moved, setMoved] = useState<{ guid: string; text: string } | null>(
    null,
  );

  const inList = selection.type === "list";
  /** Half-typed reminders, each with the view it was typed in (useDraft). */
  const [drafts] = useState(() => new Map<string, string>());
  const draftPlace = JSON.stringify(selection);
  const listGuid = inList ? selection.guid : null;
  /** The last reminder deleted here, with the rows that went with it, for Undo (Ctrl+Z). */
  const [undoable, setUndoable] = useState<{ reminder: Reminder; rows: Reminder[]; at: number } | null>(null);
  /** Sort By's menu, open under its button. */
  const [sortMenu, setSortMenu] = useState<{ x: number; y: number; alignRight: boolean } | null>(null);
  /** Clear's menu, open under its button. */
  const [clearMenu, setClearMenu] = useState<{ x: number; y: number; alignRight: boolean } | null>(null);
  /** The built-in view open, if one is. */
  const smartKind = selection.type === "smart" ? selection.kind : null;
  /** A tag or a hand-made smart list: views gathered from every list, with nowhere to add. */
  const gathered = selection.type === "tag" || selection.type === "custom";
  const openCustom = selection.type === "custom" ? (customLists.find((x) => x.guid === selection.guid) ?? null) : null;

  /** Whether the tags and hand-made smart lists have been read once. */
  const [extrasIn, setExtrasIn] = useState(false);
  /**
   * Tags with each one's reminders, and custom smart lists with what each holds. Three reads,
   * whatever the account holds: this asked for every tag's reminders and every smart list's
   * whole, one call each, only to know which tags each row carries and how many each list has.
   */
  const readExtras = useCallback(async () => {
    const [allTags, smart, extras] = await Promise.all([
      remindersApi.tags().catch(() => [] as TagCount[]),
      remindersApi.smartLists().catch(() => [] as ReminderSmartList[]),
      remindersApi.extras().catch(() => null),
    ]);
    const named = (Array.isArray(allTags) ? allTags : []).filter((t) => t.name);
    const custom = (Array.isArray(smart) ? smart : []).filter((x) => x.kind === "custom");
    setTags(named);
    // Each row's tags kept as the array it had when they are the same: a new one each read drew
    // every row with a tag again for any change at all (lib/same).
    setTagsOf((was) => {
      const next = new Map(Object.entries(extras?.tagsByReminder ?? {}).map(([k, v]) => {
        const had = was.get(k);
        return [k, had && same(had, v) ? had : v] as const;
      }));
      return next.size === was.size && [...next].every(([k, v]) => was.get(k) === v) ? was : next;
    });
    setCustomLists(custom);
    setCustomCounts(new Map(custom.map((x) => [x.guid, extras?.customCounts?.[x.guid] ?? 0])));
    setExtrasIn(true);
  }, []);
  const readLists = useCallback(async () => {
    const [found, tally, folders, davAccounts] = await Promise.all([
      api.reminderLists(),
      api.reminderCounts(endOfToday()),
      // An older library without groups is still a working one.
      api.reminderGroups().catch(() => [] as ReminderGroup[]),
      davApi.list().catch(() => [] as DavAccount[]),
    ]);
    setLists(Array.isArray(found) ? found : []);
    const nowAccounts = Array.isArray(davAccounts) ? davAccounts : [];
    setAccounts((was) => (same(was, nowAccounts) ? was : nowAccounts));
    setGroups(Array.isArray(folders) ? folders : []);
    setCounts(tally);
    setLoaded(true);
    // Tags and smart lists after: an older library without them is still a working one.
    void readExtras().catch(() => {});
  }, [readExtras]);
  const readListsRef = useRef(readLists);
  useLayoutEffect(() => {
    readListsRef.current = readLists;
  });


  // A list's headings are read with its reminders (readItems), so they arrive together.

  /** What is typed in the search field. While it holds anything, the pane is the results. */
  const [query, setQuery] = useState("");
  const searching = query.trim().length > 0;
  /**
   * What is searched for: the field once typing pauses for 120 ms, as Calendar's search waits.
   * Each key ran a search and the rows' marks again; a field emptied is taken at once.
   */
  const [settled, setSettled] = useState("");
  useEffect(() => {
    if (!query.trim()) {
      setSettled("");
      return undefined;
    }
    const timer = window.setTimeout(() => setSettled(query), 120);
    return () => window.clearTimeout(timer);
  }, [query]);
  const sought = searching ? settled : "";
  const seeking = sought.trim().length > 0;
  /**
   * In a narrow window one column shows at a time, as on iPhone: the lists, or the list that
   * was picked, with a way back. Searching shows the results under the search field.
   */
  const [detail, setDetail] = useState(false);

  const { hold, over } = usePending<Reminder>();
  /** Changes kept here and not yet at Apple, and any Apple turned down. */
  const outbox = useOutbox("reminders");
  // A reminder added on the phone, landing in the list on screen, fades in (lib/arrival).
  const mainRef = useRef<HTMLElement | null>(null);
  const itemIds = useMemo(() => items.map((r) => r.guid), [items]);
  useArrivals(mainRef, itemIds, `${JSON.stringify(selection)}\u0000${showDone}\u0000${sought.trim()}`, outbox.waiting.size > 0 || itemIds.some((g) => g.startsWith(STAND_IN)));
  // When each timed reminder here falls due, and the time moved on to each of them and to each
  // midnight (lib/when): a row is told only when its label or its red can change.
  const dueMoments = useMemo(() => items.flatMap((r) => (r.dueAt !== null && !r.allDay ? [r.dueAt * 1000] : [])), [items]);
  const clock = useClock(dueMoments);
  const today = dayOf(clock);
  /** Each read is numbered: one overtaken by a later pick is dropped, never drawn late. */
  const reads = useRef(0);
  const readItems = useCallback(async (): Promise<Reminder[]> => {
    const sel = picked;
    const seq = ++reads.current;
    // Search reaches every list, as Apple's does, whatever is open in the sidebar.
    let unknown: string[] = [];
    const [found, sections] = await Promise.all([
      seeking
        ? api.remindersSearch(sought)
        : sel.type === "smart"
          ? api.remindersSmart(sel.kind, endOfToday())
          : sel.type === "tag"
            ? remindersApi.tagged(sel.name)
            : sel.type === "custom"
              ? remindersApi.inSmartList(sel.guid).then((c) => {
                  unknown = Array.isArray(c.unknown) ? c.unknown : [];
                  return c.reminders;
                })
              : api.remindersIn(sel.guid, showDone),
      sel.type === "list"
        ? api.reminderSections(sel.guid).catch(() => [] as ReminderSection[])
        : Promise.resolve([] as ReminderSection[]),
    ]);
    const fresh = over((Array.isArray(found) ? found : []).map(asShown));
    if (seq !== reads.current) return fresh;
    // The view, its reminders and its headings, together.
    setShown(sel);
    // Each reminder unchanged keeps its row as it was (lib/same).
    setItems((was) => keepSame(was, fresh, (r) => r.guid));
    setListSections(Array.isArray(sections) ? sections : []);
    setUnknownRules(unknown);
    setItemsIn((n) => n + 1);
    return fresh;
  }, [picked, showDone, sought, seeking, over]);

  // Changes go to Apple behind the window (the outbox): once a batch has landed the library
  // holds Apple's own version, and a change Apple refused has been put back. Both are read
  // again by the outbox's own word after the pass (`outbox.tick`, below), once: listening for
  // the pass's words along the way too read the list three times for one pass. Why a change
  // was refused is said by its own notice (Unsent), which keeps what it held.
  /** Moved on to read the view again, once the library has taken a change made here. */
  const [reread, setReread] = useState(0);
  const readItemsRef = useRef(readItems);
  useLayoutEffect(() => {
    readItemsRef.current = readItems;
  });
  useEffect(() => {
    // Urgent read from Apple behind the marks' answer, merged in as it comes.
    const off = listen<UrgentRead[]>(REMINDER_URGENT, (e) => {
      const read = Array.isArray(e.payload) ? e.payload : [];
      if (read.length) setMarks((was) => withUrgent(was, read));
    });
    return () => void off.then((f) => f()).catch(() => {});
  }, []);

  // Both reads come from the library. `revision` ticks when the shared refresh finishes —
  // pressed, or on the timer — so a reminder ticked on the phone appears here without this
  // screen ever touching the network.
  useEffect(() => {
    let cancelled = false;
    readLists().catch((e) => {
      if (!cancelled) {
        // Not `loaded`: what could not be read is not said to be empty.
        setError(messageOf(e));
      }
    });
    return () => {
      cancelled = true;
    };
  }, [readLists, revision]);

  useEffect(() => {
    readItems().catch((e) => setError(messageOf(e)));
    // `outbox.tick`: a change sent, or turned down, changes what the library holds; `reread`, a
    // change made here that the library has taken (a list sorted).
  }, [readItems, revision, outbox.tick, reread]);

  // Where Reminders was left, settled once the library says whether it is still there: a list,
  // tag or smart list deleted since falls back to Today; the reminder's details open again
  // once that view's reminders are in, if it is still among them.
  useEffect(() => {
    const was = left;
    if (placed || !was || !loaded) return;
    const c = was.container;
    if ((c.type === "tag" || c.type === "custom") && !extrasIn) return;
    const there =
      c.type === "smart" ||
      (c.type === "list" ? lists.some((l) => l.guid === c.guid)
        : c.type === "tag" ? tags.some((x) => x.name === c.name)
          : customLists.some((x) => x.guid === c.guid));
    if (!there) {
      setPlaced(true);
      setSelection(TODAY);
      return;
    }
    if (itemsIn === 0 || !sameSelection(selection, c)) return;
    setPlaced(true);
    if (was.item && items.some((r) => r.guid === was.item)) setOpenGuid(was.item);
  }, [placed, left, loaded, extrasIn, lists, tags, customLists, itemsIn, selection, items]);

  // Where Reminders is now, kept for the next time it opens.
  useEffect(() => {
    if (placed) keepPlace("reminders", { container: picked, item: openGuid });
  }, [placed, picked, openGuid]);

  useEffect(() => {
    if (!moved) return undefined;
    const timer = window.setTimeout(() => setMoved(null), 2600);
    return () => window.clearTimeout(timer);
  }, [moved]);

  const patch = (guid: string, change: Partial<Reminder>) => (rows: Reminder[]) =>
    rows.map((x) => (x.guid === guid ? { ...x, ...change } : x));

  /**
   * Every write goes through here. What it will do shows at once — a tick, a flag, a row
   * gone — the way the phone answers a tap; then it goes to Apple and the list is re-read,
   * so what stays on screen is what Apple kept. Waiting on the network before showing the
   * tap made every add, tick and delete feel a second behind. A refusal re-reads, which
   * puts the row back as it was, and says why.
   */
  const queue = useRef(new Map<string, Promise<void>>());
  const write = useCallback(
    async (
      reminder: Reminder,
      run: () => Promise<void>,
      predict?: (rows: Reminder[]) => Reminder[],
    ): Promise<Reminder[] | null> => {
      // A stand-in has no id at Apple yet, so there is nothing to send: a tick or an edit on it
      // was refused as "no longer in the local library". It is replaced by the real row the
      // moment the add lands, and that one takes changes.
      if (reminder.guid.startsWith(STAND_IN)) return null;
      setError(null);
      if (predict) setItems((rows) => predict(rows));
      // Kept over any refresh until Apple has it; let go before the read that confirms it.
      const release = predict ? hold(predict) : () => {};
      // One reminder's changes reach Apple in the order they were made, each after the last —
      // so nothing on the row is ever disabled while one is on its way. (Disabled, the title
      // greyed out for the whole round trip, and a ticked reminder looked stuck.)
      const before = queue.current.get(reminder.guid) ?? Promise.resolve();
      let done = () => {};
      const mine = new Promise<void>((r) => (done = r));
      queue.current.set(reminder.guid, mine);
      let read: Reminder[] | null;
      try {
        await before;
        await run();
        release();
        void readListsRef.current().catch(() => {});
        read = await readItemsRef.current();
      } catch (e) {
        release();
        // Not in the library at all — deleted on another device and synced away. Nothing to
        // say about it: the list is read again and the row goes, as on the phone.
        if (messageOf(e) !== REMINDER_GONE) setError(messageOf(e));
        readItemsRef.current().catch(() => {});
        read = null;
      }
      // However it went, the next change to this reminder may go.
      done();
      if (queue.current.get(reminder.guid) === mine) queue.current.delete(reminder.guid);
      release();
      return read;
    },
    [hold],
  );

  /**
   * Ticking a repeating reminder never closes it — Apple rolls it to the next occurrence.
   * The row therefore comes back unticked with a later date, which looks exactly like
   * nothing happened, so the new date is called out for a moment.
   */
  /**
   * A ticked reminder leaves as on the phone: the circle fills at once, the row stays a
   * moment (so a mistaken tick can be undone), then fades and goes, all on the screen's own
   * clock, never waiting for Apple. Apple's answer only matters if it refuses, which brings
   * the row back with the reason.
   */
  const [leaving, setLeaving] = useState<Set<string>>(() => new Set());
  const [departed, setDeparted] = useState<Set<string>>(() => new Set());
  const departure = useRef(new Map<string, number[]>());
  // What is on screen: the list less any ticked reminder that has already left it.
  const shownItems = useMemo(
    () => (departed.size ? items.filter((r) => !departed.has(r.guid)) : items),
    [items, departed],
  );
  const threaded = useMemo(() => {
    const children = new Map<string, Reminder[]>();
    for (const r of shownItems) {
      if (!r.parentGuid) continue;
      const bucket = children.get(r.parentGuid);
      if (bucket) bucket.push(r);
      else children.set(r.parentGuid, [r]);
    }
    const known = new Set(shownItems.map((r) => r.guid));
    const out: { reminder: Reminder; depth: number }[] = [];
    // Open reminders first, in their list's own order; completed ones beneath them, the most
    // recently completed first, as Reminders shows them. In the list's stored order they came
    // out scattered among the open ones, in no order a person could follow.
    const open = shownItems.filter((r) => !r.completedAt);
    const done = shownItems
      .filter((r) => r.completedAt)
      .sort((a, b) => (b.completedAt ?? 0) - (a.completedAt ?? 0));
    for (const r of [...open, ...done]) {
      // A subtask whose parent is not in this view — filtered out, or in another list —
      // has to appear at the top level rather than vanish.
      if (r.parentGuid && known.has(r.parentGuid)) continue;
      out.push({ reminder: r, depth: 0 });
      // Folded away under it, its subtasks are not drawn at all — until it is opened again.
      if (hiddenSubtasks.has(r.guid)) continue;
      for (const child of children.get(r.guid) ?? []) {
        out.push({ reminder: child, depth: 1 });
      }
    }
    return out;
  }, [shownItems, hiddenSubtasks]);
  /** How many subtasks each reminder in view has, for the arrow that folds them. */
  const kidsOf = useMemo(() => {
    const known = new Set(shownItems.map((r) => r.guid));
    const out = new Map<string, number>();
    for (const r of shownItems) if (r.parentGuid && known.has(r.parentGuid)) out.set(r.parentGuid, (out.get(r.parentGuid) ?? 0) + 1);
    return out;
  }, [shownItems]);
  const stay = (guid: string) => {
    for (const t of departure.current.get(guid) ?? []) window.clearTimeout(t);
    departure.current.delete(guid);
    const without = (was: Set<string>) => {
      if (!was.has(guid)) return was;
      const next = new Set(was);
      next.delete(guid);
      return next;
    };
    setLeaving(without);
    setDeparted(without);
  };
  /** The row the keys are on, drawn wherever the list is scrolled: read by the list when it
   *  moves (useWindowed's `held`), so a focus moved draws nothing. */
  const keyRow = useRef<string | null>(null);
  /** The list's own way to draw that row now (set below, once the list is laid out). */
  const drawKeyRow = useRef(() => {});
  /**
   * The keys to a reminder's row (or its title), drawn first if it is out of view: the arrows
   * go by the order of the reminders, not by the rows in the page.
   */
  const focusRow = (guid: string | null, title?: { caret: number }) => {
    if (!guid) return;
    const find = () => document.querySelector<HTMLElement>(`.rx-row[data-guid="${CSS.escape(guid)}"]`);
    // Not drawn: it is, once it is the keys' row.
    if (!find()) {
      keyRow.current = guid;
      drawKeyRow.current();
    }
    const row = find();
    if (!title) return row?.focus();
    const field = row?.querySelector<HTMLInputElement>(".rx-title");
    if (!field) return;
    field.focus();
    const at = Math.min(title.caret, field.value.length);
    field.setSelectionRange(at, at);
  };
  /** What the keys walk, kept for handlers that run after this draw (a timer, a frame). */
  const walk = useRef<{ order: string[]; leaving: Set<string> }>({ order: [], leaving: new Set() });
  const depart = (guid: string) => {
    stay(guid);
    // A moment to see the tick land (and undo a mistaken one), then the row fades and goes.
    // Opacity only, drawn by the page frame by frame (lib/fade): a height fold, or anything
    // handed to the compositor, flickered under WebKitGTK on Hyprland.
    departure.current.set(guid, [
      window.setTimeout(() => {
        setLeaving((was) => new Set(was).add(guid));
        const row = document.querySelector<HTMLElement>(`.rx-row[data-guid="${CSS.escape(guid)}"]`);
        // A row ticked from the keyboard hands the keys on to the one below it (or above),
        // rather than dropping them on the page as it goes.
        const keys = row?.contains(document.activeElement) ?? false;
        // From the reminders in order, not the rows in the page: the one below may not be drawn.
        const { order, leaving: going } = walk.current;
        const at = keys ? order.indexOf(guid) : -1;
        let heirGuid: string | null = null;
        for (let i = at + 1; at >= 0 && i < order.length && !heirGuid; i++) if (!going.has(order[i])) heirGuid = order[i];
        if (at >= 0 && heirGuid === null) heirGuid = order[at - 1] ?? null;
        const gone = () => {
          setDeparted((was) => new Set(was).add(guid));
          if (heirGuid) {
            requestAnimationFrame(() => {
              const active = document.activeElement;
              if (active && active !== document.body && document.contains(active)) return;
              focusRow(heirGuid);
            });
          }
        };
        if (!row) gone();
        else fadeOut(row, gone, 160);
      }, 600),
    ]);
  };
  useEffect(() => {
    const timers = departure.current;
    return () => timers.forEach((ts) => ts.forEach((t) => window.clearTimeout(t)));
  }, []);

  /** Each reminder's ticks, sent to Apple one after another, in the order they were made. */
  const ticks = useRef(new Map<string, Promise<unknown>>());
  /**
   * A repeating reminder ticked: shown ticked for a moment — the circle filled — before it
   * rolls on to its next date, as on the Mac; and while it does, a second click on it is not
   * taken. Rolled on at once, the row came back unticked as if nothing had happened, a click
   * again ticked the next day too, and a daily reminder skipped a day (one ticked twice three
   * seconds apart came out due the day after tomorrow).
   */
  const [settling, setSettling] = useState<Set<string>>(() => new Set());
  // Read by the click itself: a double-click's second click comes before the redraw.
  const held = useRef(new Set<string>());
  const SETTLE_MS = 1500;
  /** Whether ticking it moves it on: a repeat, unless this is the last time before its end. */
  const rollsOn = (r: Reminder) => repeatLabel(words, r) !== null && !ending.has(r.guid);
  const toggle = (r: Reminder) => {
    if (r.guid.startsWith(STAND_IN)) return;
    const wasOpen = !r.completedAt;
    const repeating = rollsOn(r);
    if (repeating) {
      // Not taken while it settles, nor until Apple has the tick before; once it shows open
      // again with its next date, a tick counts.
      if (held.current.has(r.guid) || ticks.current.has(r.guid)) return;
      if (wasOpen) {
        held.current.add(r.guid);
        setSettling((was) => new Set(was).add(r.guid));
        window.setTimeout(() => {
          held.current.delete(r.guid);
          setSettling((was) => {
            const next = new Set(was);
            next.delete(r.guid);
            return next;
          });
        }, SETTLE_MS);
      }
    }
    // Shown at once, every time, even while an earlier tick of this one is on its way — a
    // repeating one too: its circle fills now, and it rolls on to its next date when Apple
    // has made it (waiting for that, a tick on one showed nothing at all for a second or two).
    setItems(patch(r.guid, { completedAt: wasOpen ? Math.floor(Date.now() / 1000) : null }));
    // Only where completed reminders are hidden, and never for a repeating one, which rolls on.
    // Its last time before End Repeat is a completion too, as on the phone.
    // In Completed, a reminder unticked is no longer completed, and leaves it the same way.
    if ((wasOpen && !showDone && !repeating) || (!wasOpen && smartKind === "completed")) depart(r.guid);
    else stay(r.guid);
    const before = ticks.current.get(r.guid) ?? Promise.resolve();
    const next = before.then(() => send(r, wasOpen));
    ticks.current.set(r.guid, next);
    void next.finally(() => {
      if (ticks.current.get(r.guid) === next) ticks.current.delete(r.guid);
    });
  };
  const send = async (r: Reminder, wasOpen: boolean) => {
    const fresh = await write(
      r,
      () => api.reminderSetDone(r.guid, r.listGuid, wasOpen),
      // Held over any refresh until Apple has it. A repeating one then comes back from Apple
      // rolled on, open again with its next date.
      patch(r.guid, { completedAt: wasOpen ? Math.floor(Date.now() / 1000) : null }),
    );
    if (!fresh) stay(r.guid);
    if (!fresh || !wasOpen || !rollsOn(r)) return;
    const after = fresh.find((x) => x.guid === r.guid);
    if (after && after.dueAt !== null && after.dueAt !== r.dueAt) {
      // A day's reminder moves to a day: said without the time it does not have.
      const now = Date.now();
      setMoved({ guid: r.guid, text: dueLabel(wordsNow(), after.dueAt, false, after.allDay, dayOf(now), after.dueAt * 1000 <= now).text });
    }
  };
  const flag = (r: Reminder) =>
    write(
      r,
      () => api.reminderEdit(r.guid, r.listGuid, { flagged: !r.flagged }),
      patch(r.guid, { flagged: !r.flagged }),
    );
  const remove = (r: Reminder) =>
    write(
      r,
      () => api.reminderDelete(r.guid, r.listGuid),
      // A subtask goes with its parent, as on the phone.
      (rows) => rows.filter((x) => x.guid !== r.guid && x.parentGuid !== r.guid),
    );
  /**
   * Undo for the last reminder deleted here, as Edit ▸ Undo has it on the Mac: back in its list
   * at once, its subtasks with it, and the delete taken back at Apple through the outbox (taken
   * off the queue if it had not gone yet, a restore after it if it had). Rows held in a list
   * that is not the one open come back when that list is read.
   */
  const undoDelete = (u: { reminder: Reminder; rows: Reminder[] }) => {
    setUndoable((was) => (was?.reminder.guid === u.reminder.guid ? null : was));
    const here = selection.type === "list" && selection.guid === u.reminder.listGuid;
    return write(
      u.reminder,
      () => api.reminderUndelete(u.reminder.guid),
      here ? (rows) => [...rows.filter((x) => !u.rows.some((y) => y.guid === x.guid)), ...u.rows] : undefined,
    );
  };
  const undoRef = useRef(undoDelete);
  useLayoutEffect(() => {
    undoRef.current = undoDelete;
  });
  // Deleted, said in a toast with Undo, as Calendar says it; Ctrl+Z does the same after. Said
  // once for each delete, in the language of that moment.
  const sayUndoable = useEffectEvent(() => {
    if (!undoable) return null;
    const u = undoable;
    return toast({
      message: t("reminders.undo.deleted", { title: u.reminder.title || t("reminders.newReminder") }),
      action: { label: t("reminders.undo.undo"), run: () => void undoRef.current(u) },
      duration: 8000,
    });
  });
  const undoneAt = undoable?.at ?? null;
  useEffect(() => {
    const id = sayUndoable();
    return id === null ? undefined : () => dismissToast(id);
  }, [undoneAt]);
  const rename = (r: Reminder, title: string) =>
    title.trim() && title.trim() !== r.title
      ? write(
          r,
          () => api.reminderEdit(r.guid, r.listGuid, { title: title.trim() }),
          patch(r.guid, { title: title.trim() }),
        )
      : Promise.resolve();
  /** A date, and whether it has a time — the phone's Date and Time switches. */
  const setDue = (r: Reminder, day: string, time: string | null) => {
    const allDay = Boolean(day) && time === null;
    // A time is read on the clock of the zone it is kept in, as the phone reads it: 11:00 in
    // New York stays 11:00 in New York, whatever this computer's own clock says.
    const dueAt = !day ? null : allDay ? dayToUtc(day) : timedInstant(day, time ?? "09:00", zoneOf(r));
    return write(
      r,
      () => api.reminderEdit(r.guid, r.listGuid, { dueAt, allDay }),
      patch(r.guid, { dueAt: allDay && dueAt !== null ? dayToLocal(dueAt) : dueAt, allDay }),
    );
  };
  const setNotes = (r: Reminder, notes: string) => {
    // Only a real change is sent: leaving the field as it was sent the notes as shown, which
    // could be older than an edit made on the phone that had not arrived yet — and replace it.
    if ((notes.trim() || null) === (r.notes?.trim() || null)) return;
    return write(
      r,
      () => api.reminderEdit(r.guid, r.listGuid, { notes: notes.trim() || null }),
      patch(r.guid, { notes: notes.trim() || null }),
    );
  };
  /** A repeat, or none, and when it ends — shown at once, then sent. Changing how often keeps
   *  the end date, as the phone does. */
  const setRepeat = (r: Reminder, repeat: { frequency: number; interval: number } | null, endAt: number | null, days: number[] = []) => {
    const daysOfWeek = repeat?.frequency === 1 ? days : [];
    setMoreOf((m) =>
      m && m.guid === r.guid
        ? { ...m, repeat: repeat ? { frequency: repeat.frequency, interval: repeat.interval, endAt, occurrenceCount: 0, daysOfWeek, other: [] } : null }
        : m,
    );
    setMarks((was) => {
      const next = new Map(was);
      const at = next.get(r.guid) ?? { guid: r.guid, daysOfWeek: [], urgent: false, location: null, messaging: null, url: null };
      next.set(r.guid, { ...at, daysOfWeek });
      return next;
    });
    return write(
      r,
      () => api.reminderSetRepeat(r.guid, r.listGuid, repeat, repeat ? endAt : null, daysOfWeek),
      patch(r.guid, { recurFrequency: repeat?.frequency ?? null, recurInterval: repeat?.interval ?? null }),
    );
  };
  const setPriority = (r: Reminder, priority: number) =>
    write(r, () => api.reminderEdit(r.guid, r.listGuid, { priority }));
  /** Nest a reminder under the one above it, the way Tab does in Apple's app. */
  const indent = (r: Reminder) => {
    const flat = threaded.map((t) => t.reminder);
    const index = flat.findIndex((x) => x.guid === r.guid);
    // Only under something above it, and never under another subtask: Apple nests one deep.
    const above = flat
      .slice(0, index)
      .reverse()
      .find((x) => !x.parentGuid);
    // One with subtasks of its own stays where it is: nested, they would be two deep, which
    // Apple does not keep, and they vanished from the list.
    if (!above || flat.some((x) => x.parentGuid === r.guid)) return Promise.resolve(null);
    return write(
      r,
      () => api.reminderEdit(r.guid, r.listGuid, { parentGuid: above.guid }),
      patch(r.guid, { parentGuid: above.guid }),
    );
  };

  /** The open reminder's tags, link and early alerts, read again. */
  const readDetail = useCallback(async (guid: string | null) => {
    if (!guid || guid.startsWith(STAND_IN)) {
      setDetailOf(null);
      return;
    }
    try {
      const found = await remindersApi.detail(guid);
      setDetailOf((was) => (found && found.guid === guid ? found : was?.guid === guid ? was : null));
    } catch {
      // An older library without details: the panel shows what the reminder itself holds.
      setDetailOf(null);
    }
  }, []);
  useEffect(() => {
    void readDetail(openGuid);
  }, [openGuid, readDetail, revision, outbox.tick]);
  useEffect(() => {
    let live = true;
    remindersApi
      .ending()
      .then((guids) => live && setEnding(new Set(guids)))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [revision, outbox.tick, items.length, moreOf?.repeat?.endAt]);
  // The rows' marks, read again when the rows or Apple's copy change.
  const markKey = useMemo(() => items.map((r) => r.guid).join(","), [items]);
  useEffect(() => {
    const guids = markKey.split(",").filter((g) => g && !g.startsWith(STAND_IN));
    if (!guids.length) return;
    let live = true;
    remindersApi
      .marks(guids)
      .then((found) => live && setMarks(new Map(found.map((m) => [m.guid, m]))))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [markKey, revision, outbox.tick]);
  /** The rest of the open reminder's Details, read again with it. */
  useEffect(() => {
    const guid = openGuid;
    if (!guid || guid.startsWith(STAND_IN)) {
      setMoreOf(null);
      return;
    }
    let live = true;
    remindersApi
      .more(guid)
      .then((found) => live && setMoreOf(found))
      .catch(() => live && setMoreOf((was) => (was?.guid === guid ? was : null)));
    return () => {
      live = false;
    };
  }, [openGuid, revision, outbox.tick]);
  // Tags and smart lists hold what is still to do, so a change sent or ticked moves them.
  useEffect(() => {
    void readExtras().catch(() => {});
  }, [readExtras, outbox.tick]);

  const openTag = (name: string) => {
    setQuery("");
    setSelection({ type: "tag", name });
    setDetail(true);
  };

  /**
   * A change to what sits beside a reminder: shown at once in its row and its info, sent to
   * Apple, then the details read again — Apple's copy on success, the old one on a refusal.
   */
  const detailWrite = async (r: Reminder, run: () => Promise<void>, predict?: (d: ReminderDetail) => ReminderDetail) => {
    if (!REMINDER_DETAIL_WRITES || r.guid.startsWith(STAND_IN)) return;
    if (predict) {
      setDetailOf((d) => (d && d.guid === r.guid ? predict(d) : d));
      setTagsOf((m) => {
        const base = { guid: r.guid, tags: m.get(r.guid) ?? [], url: null, earlyAlerts: [], otherAttachments: 0, images: [] };
        const next = new Map(m);
        next.set(r.guid, predict(base).tags);
        return next;
      });
    }
    await write(r, run);
    // The reminder open after the write, not the one open when it began: a write takes a few
    // seconds, and re-reading the earlier one showed its details on whatever was opened since.
    await Promise.all([readDetail(openRef.current), readExtras().catch(() => {})]);
  };
  const tagAdd = (r: Reminder, raw: string) => {
    const name = raw.trim().replace(/^#+/, "").replace(/\s+/g, "");
    if (!name) return Promise.resolve();
    return detailWrite(r, () => remindersApi.tagAdd(r.guid, name), (d) =>
      d.tags.some((t) => t.toLowerCase() === name.toLowerCase()) ? d : { ...d, tags: [...d.tags, name] },
    );
  };
  const tagRemove = (r: Reminder, name: string) =>
    detailWrite(r, () => remindersApi.tagRemove(r.guid, name), (d) => ({ ...d, tags: d.tags.filter((t) => t !== name) }));
  const setUrl = (r: Reminder, url: string | null) =>
    detailWrite(r, () => remindersApi.urlSet(r.guid, url), (d) => ({ ...d, url }));
  const setEarly = (r: Reminder, alert: [number, number] | null) =>
    detailWrite(r, () => remindersApi.earlyAlertSet(r.guid, alert?.[0] ?? null, alert?.[1] ?? null), (d) => ({
      ...d,
      earlyAlerts: alert ? [{ id: "pending", count: alert[0], unit: alert[1] }] : [],
    }));

  /** The section of its list a reminder sits in, when that section is still there. */
  const sectionOf = (r: Reminder) =>
    r.sectionGuid && listSections.some((x) => x.guid === r.sectionGuid) ? r.sectionGuid : null;
  const moveToSection = (r: Reminder, section: string | null) =>
    !REMINDER_DETAIL_WRITES || section === sectionOf(r)
      ? Promise.resolve(null)
      : write(r, () => remindersApi.sectionMove(r.listGuid, r.guid, section), patch(r.guid, { sectionGuid: section }));
  /** A new section, named in place at the foot of the list. */
  const [namingSection, setNamingSection] = useState<string | null>(null);
  const createSection = async (title: string) => {
    if (!REMINDER_DETAIL_WRITES || !listGuid || !title.trim()) return;
    const temp: ReminderSection = { guid: `${STAND_IN}section`, listGuid, title: title.trim(), createdAt: null };
    setListSections((was) => [...was, temp]);
    try {
      await remindersApi.sectionCreate(listGuid, title.trim());
    } catch (e) {
      setError(messageOf(e));
    }
    await readItemsRef.current().catch(() => {});
  };
  /** A section moved one place up (-1) or down (1): shown at once, then the order sent to Apple. */
  const moveSection = async (guid: string, by: -1 | 1) => {
    const ordered = listSections.map((x) => x.guid);
    const at = ordered.indexOf(guid);
    const to = at + by;
    if (!REMINDER_DETAIL_WRITES || at < 0 || to < 0 || to >= ordered.length) return;
    [ordered[at], ordered[to]] = [ordered[to], ordered[at]];
    const listGuidOf = listSections[at].listGuid;
    setListSections((was) => ordered.flatMap((g) => was.filter((x) => x.guid === g)));
    try {
      await remindersApi.sectionsOrder(listGuidOf, ordered);
    } catch (e) {
      setError(messageOf(e));
    }
    await readItemsRef.current().catch(() => {});
  };
  /** A section deleted with every reminder in it, as on the iPhone, after asking. */
  const deleteSection = async (section: ReminderSection) => {
    const sure = await confirm({
      title: t("reminders.deleteTitle", { title: section.title }),
      body: t("reminders.deleteSectionBody"),
      action: t("reminders.delete"),
      danger: true,
      symbol: "trash",
    });
    if (!sure) return;
    setListSections((was) => was.filter((x) => x.guid !== section.guid));
    try {
      await remindersApi.sectionDelete(section.listGuid, section.guid);
    } catch (e) {
      setError(messageOf(e));
    }
    await Promise.all([readItemsRef.current(), readLists()]).catch(() => {});
  };
  const renameSection = async (section: ReminderSection, title: string) => {
    if (!REMINDER_DETAIL_WRITES || !title.trim() || title.trim() === section.title) return;
    setListSections((was) => was.map((x) => (x.guid === section.guid ? { ...x, title: title.trim() } : x)));
    try {
      await remindersApi.sectionRename(section.guid, title.trim());
    } catch (e) {
      setError(messageOf(e));
    }
    await readItemsRef.current().catch(() => {});
  };

  /**
   * Clear, as on the Mac and the iPhone: the list's reminders ticked off longer ago than the
   * choice (`months`; null for All Completed) deleted, after a confirmation that says how many.
   * They leave the list at once; the library queues each delete for Apple, which keeps them in
   * Recently Deleted as its own delete does. Refused, the list is read back as it stands.
   */
  const clearCompleted = async (list: string, months: number | null) => {
    const before = months === null ? null : Math.floor(monthsBefore(new Date(), months).getTime() / 1000);
    // False when nothing was asked of the library (none to clear, or not confirmed).
    const asked = await (async () => {
      const count = await api.remindersCompletedCount(list, before);
      if (count === 0) {
        toast(t("reminders.clear.none"));
        return false;
      }
      const sure = await confirm({
        title: count === 1 ? t("reminders.clear.titleOne") : t("reminders.clear.titleMany", { count }),
        body: t("reminders.clear.body"),
        action: t("reminders.delete"),
        danger: true,
        symbol: "trash",
      });
      if (!sure) return false;
      setItems((rows) => rows.filter((r) => r.completedAt === null || (before !== null && r.completedAt >= before)));
      await api.reminderClearCompleted(list, before);
      return true;
    })().catch((e: unknown) => {
      setError(messageOf(e));
      return true;
    });
    if (asked) await readItemsRef.current().catch(() => {});
  };

  /** Deleting asks first, as it takes the reminder from every device; Undo can bring it back. */
  const askRemove = async (r: Reminder) => {
    const subtasks = items.filter((x) => x.parentGuid === r.guid).length;
    const sure = await confirm({
      title: t("reminders.deleteTitle", { title: r.title || t("reminders.newReminder") }),
      body: subtasks
        ? subtasks === 1 ? t("reminders.deleteBodySubtask") : t("reminders.deleteBodySubtasks", { count: subtasks })
        : t("reminders.deleteBody"),
      action: t("reminders.delete"),
      danger: true,
      symbol: "trash",
    });
    if (!sure) return;
    if (openGuid === r.guid) setOpenGuid(null);
    // The focus moves on to the row below, or above, so the keys carry on from there.
    const order = walk.current.order;
    const at = order.indexOf(r.guid);
    const next = at < 0 ? null : (order[at + 1] ?? order[at - 1] ?? null);
    // The row goes at once (remove shows it before Apple answers), and the keys with it.
    const rows = items.filter((x) => x.guid === r.guid || x.parentGuid === r.guid);
    void remove(r);
    setUndoable({ reminder: r, rows, at: Date.now() });
    if (next) requestAnimationFrame(() => focusRow(next));
  };

  /**
   * The keys Reminders on the Mac answers, with Ctrl for Command: Ctrl+N a new reminder,
   * Ctrl+Shift+N a new list, Ctrl+F the search, Ctrl+I the selected reminder's info. For the
   * selected reminder — its row, or its title being typed in — Ctrl+Shift+F flags it,
   * Ctrl+Shift+C completes it and Ctrl+T makes it due today; Ctrl+Shift+H shows or hides a
   * list's completed reminders; Ctrl+E shows every subtask and Ctrl+Shift+E hides them. On a
   * row: Up and Down move, Space ticks it, Return edits it,
   * Delete deletes it (asking first).
   */
  const searchRef = useRef<HTMLInputElement>(null);
  /** Ctrl+N from a view with nowhere to add: the default list opens, and its field takes it. */
  const [wantAdd, setWantAdd] = useState(0);
  useEffect(() => {
    if (!wantAdd) return;
    const field = document.querySelector<HTMLInputElement>(".rx-add input");
    if (!field) return;
    field.focus();
    field.scrollIntoView({ block: "nearest" });
    setWantAdd(0);
  }, [wantAdd, selection, items]);
  /**
   * A field in the open details still being typed in is left before they close: taken off the
   * page with the focus in it, a field sends no blur, and its blur is what saves what was typed.
   */
  const leaveInfoField = () => {
    const active = document.activeElement as HTMLElement | null;
    if (active?.closest?.(".rx-detail")) active.blur();
  };

  /** Drag and drop: what is being dragged (state, for its own row's look; a ref, for the rows
   *  it passes over), and the row it would land before — marked on that row's element. */
  const [dragging, setDragging] = useState<string | null>(null);
  const draggingRef = useRef<string | null>(null);
  const dropRow = useRef<HTMLElement | null>(null);
  const markDrop = (row: HTMLElement | null) => {
    if (dropRow.current !== row) dropRow.current?.classList.remove("is-drop-before");
    // Added again on every dragover: a row drawn again mid-drag takes its class from React.
    row?.classList.add("is-drop-before");
    dropRow.current = row;
  };
  const canReorder = inList && !searching && isICloud(selection.guid);
  /** Put a reminder before another in its list — at once, then to Apple; back if refused. */
  const reorder = (guid: string, before: string) => {
    const r = items.find((x) => x.guid === guid);
    if (!r || !listGuid) return Promise.resolve(null);
    // Dropped among another section's reminders, it goes into that section too, as on the
    // phone: put in order alone, it sprang back under its old heading.
    const target = items.find((x) => x.guid === before);
    const into = target ? sectionOf(target) : sectionOf(r);
    const across = REMINDER_DETAIL_WRITES && into !== sectionOf(r);
    return write(
      r,
      async () => {
        await api.reminderReorder(listGuid, guid, before);
        if (across) await remindersApi.sectionMove(listGuid, guid, into);
      },
      (rows) => {
        const found = rows.find((x) => x.guid === guid);
        if (!found) return rows;
        const moved = across ? { ...found, sectionGuid: into } : found;
        const rest = rows.filter((x) => x.guid !== guid);
        const at = rest.findIndex((x) => x.guid === before);
        return [...rest.slice(0, at < 0 ? rest.length : at), moved, ...rest.slice(at < 0 ? rest.length : at)];
      },
    );
  };

  const outdent = (r: Reminder) =>
    write(
      r,
      () => api.reminderEdit(r.guid, r.listGuid, { parentGuid: null }),
      patch(r.guid, { parentGuid: null }),
    );

  // The reminder goes, and its subtasks with it — the backend moves them after it, as the
  // phone does — at once: out of the list on screen, or re-filed where a view gathers lists.
  const moveToList = (r: Reminder, listGuid: string) =>
    listGuid === r.listGuid
      ? Promise.resolve(null)
      : write(
          r,
          () => api.reminderEdit(r.guid, r.listGuid, { listGuid }),
          (rows) => {
            const moving = (x: Reminder) => x.guid === r.guid || x.parentGuid === r.guid;
            return selection.type === "list"
              ? rows.filter((x) => !moving(x))
              : // Moved on its own, a subtask leaves its parent behind in the old list.
                rows.map((x) =>
                  x.guid === r.guid ? { ...x, listGuid, parentGuid: null } : moving(x) ? { ...x, listGuid } : x,
                );
          },
        );

  /** List writes go to Apple first, then the whole set is re-read. */
  const listWrite = useCallback(
    async (run: () => Promise<void>) => {
      setSyncing(true);
      setError(null);
      try {
        await run();
        await readLists();
        await readItemsRef.current();
      } catch (e) {
        setError(messageOf(e));
        // What was shown at once goes back to what the library holds, the refused change not in it.
        await readLists().catch(() => {});
      }
      setSyncing(false);
    },
    [readLists],
  );

  /**
   * A custom smart list made or changed in its editor: kept in the library at once and sent
   * behind (the outbox), the sidebar and the list on screen read again. A new one opens.
   */
  const saveSmartList = async (list: ReminderSmartList | null, title: string, rules: SmartRules, colour: string | null) => {
    const guid = await remindersApi.smartListSave(list ? list.guid : null, title, rules, colour, null).catch((e: unknown) => {
      setError(messageOf(e));
      return null;
    });
    if (guid === null) return false;
    await readExtras().catch(() => {});
    if (!list) {
      setQuery("");
      setSelection({ type: "custom", guid });
      setDetail(true);
    } else if (picked.type === "custom" && picked.guid === guid) {
      await readItemsRef.current().catch(() => {});
    }
    return true;
  };
  /** A custom smart list deleted: gone at once, its reminders left where they are. */
  const deleteSmartList = async (smart: ReminderSmartList) => {
    setCustomLists((all) => all.filter((x) => x.guid !== smart.guid));
    if (picked.type === "custom" && picked.guid === smart.guid) setSelection(TODAY);
    await remindersApi.smartListDelete(smart.guid).catch((e: unknown) => setError(messageOf(e)));
    await readExtras().catch(() => {});
  };

  /**
   * Sort By, as on the Mac and the iPhone: kept on the list in iCloud, so the phone sorts it
   * the same way. Shown at once — the library takes the choice before Apple has it, and the
   * rows are read back in the new order — and put back, with the reason, if it is refused.
   */
  const sortList = async (list: ReminderList, sorting: string) => {
    if ((list.sorting ?? "manual") === sorting) return;
    const was = list.sorting ?? null;
    setLists((ls) => ls.map((l) => (l.guid === list.guid ? { ...l, sorting } : l)));
    await api.reminderListSort(list.guid, sorting).then(
      // The rows read back in the new order, in whatever view is open by then.
      () => setReread((n) => n + 1),
      (e: unknown) => {
        setLists((ls) => ls.map((l) => (l.guid === list.guid ? { ...l, sorting: was } : l)));
        setError(messageOf(e));
      },
    );
  };

  /**
   * The first list on an account that has none.
   *
   * Named the way Apple names the one it makes for a new account, so the two accounts end up
   * looking the same rather than this one carrying a name only this app would have chosen.
   */
  async function makeFirstList() {
    await listWrite(() => api.reminderListCreate("Reminders"));
  }

  async function createList(e: React.FormEvent) {
    e.preventDefault();
    const title = newList.trim();
    if (!title) return;
    await listWrite(() => api.reminderListCreate(title));
    setNewList("");
    setAddingList(false);
  }

  /**
   * A smart list is a view, not somewhere to keep things, so adding from Today or All has
   * to file the reminder in a real list — as Apple's own app does.
   *
   * Which one was previously just "the first one", which is why everything landed in
   * Assignments with no explanation. Apple's default-list setting is a client preference it
   * does not publish anywhere this app can read, so rather than guess at it, the choice is
   * shown and it is yours: whichever list you last added to, changeable right there.
   */
  const [preferredList, setPreferredList] = useState<string | null>(() => {
    try {
      return window.localStorage.getItem("quince.reminders.defaultList");
    } catch {
      return null;
    }
  });

  const chooseList = useCallback((guid: string) => {
    setPreferredList(guid);
    try {
      window.localStorage.setItem("quince.reminders.defaultList", guid);
    } catch {
      // A browser with storage switched off still works; it just forgets the choice.
    }
  }, []);

  const targetListGuid =
    listGuid ??
    (preferredList && lists.some((l) => l.guid === preferredList)
      ? preferredList
      : (lists[0]?.guid ?? null));
  const targetList = lists.find((l) => l.guid === targetListGuid) ?? null;

  /** A line typed at the foot of the view, added; `false` when it could not be. */
  async function add(typed: string, said: QuickReminder | null): Promise<boolean> {
    if (!typed || !targetListGuid) return false;
    const title = said ? said.title : typed;
    setSyncing(true);
    setError(null);
    // What the view implies, as on the phone: typed into Today or Scheduled it is due today,
    // into Flagged it is flagged — so it stays where it was typed, rather than vanishing.
    const kind = selection.type === "smart" ? selection.kind : null;
    const today = new Date();
    const todayKey = `${today.getFullYear()}-${pad2(today.getMonth() + 1)}-${pad2(today.getDate())}`;
    const keyOf = (d: Date) => `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())}`;
    const viewImplied: { dueAt?: number; allDay?: boolean; flagged?: boolean } =
      kind === "today" || kind === "scheduled"
        ? { dueAt: dayToUtc(todayKey), allDay: true }
        : kind === "flagged"
          ? { flagged: true }
          : {};
    // A day or time typed wins over the one the view implies; a day is kept as Apple keeps
    // one (that day's midnight in UTC), a time as the moment it is.
    const implied: { dueAt?: number; allDay?: boolean; flagged?: boolean } =
      said?.dueAt != null
        ? {
            ...viewImplied,
            ...(said.allDay
              ? { dueAt: dayToUtc(keyOf(new Date(said.dueAt * 1000))), allDay: true }
              : { dueAt: said.dueAt, allDay: false }),
          }
        : viewImplied;
    // The row is there the moment Return is pressed, and the field is ready for the next.
    const standIn = `${STAND_IN}${Date.now()}`;
    const tagged = selection.type === "tag" ? selection.name : null;
    const shownHere = inList || tagged !== null || kind === "today" || kind === "scheduled" || kind === "flagged" || kind === "all";
    if (shownHere) setItems((rows) => [
      ...rows,
      {
        guid: standIn, listGuid: targetListGuid, title, notes: null,
        dueAt: implied.dueAt === undefined ? null : implied.allDay ? dayToLocal(implied.dueAt) : implied.dueAt,
        allDay: implied.allDay ?? false,
        completedAt: null, priority: said?.priority ?? 0, flagged: implied.flagged ?? false, parentGuid: null,
        recurFrequency: said?.repeat?.frequency ?? null, recurInterval: said?.repeat?.interval ?? null, etag: null,
      } as Reminder,
    ]);
    const added = await (async () => {
      const made = await api.reminderCreate(targetListGuid, title, implied);
      // The priority and repeat the line named, through the same edits the detail panel makes.
      if (said && typeof made === "string" && made) {
        if (said.priority) await api.reminderEdit(made, targetListGuid, { priority: said.priority }).catch((e) => setError(messageOf(e)));
        if (said.repeat) await api.reminderSetRepeat(made, targetListGuid, said.repeat).catch((e) => setError(messageOf(e)));
      }
      // Typed into a tag, it carries the tag, as on the phone.
      if (tagged && REMINDER_DETAIL_WRITES && typeof made === "string" && made) {
        await remindersApi.tagAdd(made, tagged).catch((e) => setError(messageOf(e)));
        void readExtras().catch(() => {});
      }
      await readItemsRef.current();
      return true;
    })().catch((err: unknown) => {
      setItems((rows) => rows.filter((r) => r.guid !== standIn));
      setError(messageOf(err));
      return false;
    });
    setSyncing(false);
    return added;
  }

  /**
   * Return on a reminder in a list begins the next one right below it, as on the Mac: a new
   * row there, its title being typed. A subtask's next is a subtask of the same reminder, and
   * one in a section stays in that section. Nothing is made until something is typed.
   */
  /** What a typed line's day or time means for Apple: a day as that day's midnight in UTC, a
   *  time as the moment it is; nothing when the line names neither. */
  const impliedBy = (q: QuickReminder | null): { dueAt?: number; allDay?: boolean } => {
    if (q?.dueAt == null) return {};
    if (!q.allDay) return { dueAt: q.dueAt, allDay: false };
    const d = new Date(q.dueAt * 1000);
    return { dueAt: dayToUtc(`${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())}`), allDay: true };
  };
  /** The reminder the next one goes below; `was` its stand-in's id, once it has its own. */
  const [insertAfter, setInsertAfter] = useState<(Reminder & { was?: string }) | null>(null);
  const addBelow = async (typed: string, anchor: Reminder & { was?: string }, goOn: boolean) => {
    const line = typed.trim();
    if (!line || !listGuid) return;
    const said = parseReminder(line);
    const q = understood(said) ? said : null;
    const title = q ? q.title : line;
    const parentGuid = anchor.parentGuid;
    const section = sectionOf(anchor);
    const implied = impliedBy(q);
    // Where it goes in the list's order: before the reminder that follows this one's block in
    // the same section, or last in it when there is none.
    const flat = threaded.map((t) => t.reminder);
    // The anchor by its id, or by its stand-in's while the list has not been read since it was made.
    const isAnchor = (x: Reminder) => x.guid === anchor.guid || (anchor.was !== undefined && x.guid === anchor.was);
    const at = flat.findIndex(isAnchor);
    const next = parentGuid || at < 0
      ? null
      : flat.slice(at + 1).find((x) => !x.parentGuid && !x.completedAt && sectionOf(x) === section && !x.guid.startsWith(STAND_IN)) ?? null;
    const standIn = `${STAND_IN}${Date.now()}`;
    // Shown in its place at once, the field going on below it for the next.
    const shown = {
      guid: standIn, listGuid, title, notes: null,
      dueAt: implied.dueAt === undefined ? null : implied.allDay ? dayToLocal(implied.dueAt) : implied.dueAt,
      allDay: implied.allDay ?? false, completedAt: null, priority: q?.priority ?? 0, flagged: false,
      parentGuid, sectionGuid: section, recurFrequency: q?.repeat?.frequency ?? null,
      recurInterval: q?.repeat?.interval ?? null, etag: null,
    } as Reminder;
    setItems((rows) => {
      const i = rows.findIndex(isAnchor);
      // After the anchor's own subtasks, where the row is drawn.
      let end = i;
      if (!parentGuid) while (end + 1 < rows.length && rows[end + 1].parentGuid === rows[i].guid) end += 1;
      return i < 0 ? [...rows, shown] : [...rows.slice(0, end + 1), shown, ...rows.slice(end + 1)];
    });
    // Return goes on to another below this one; leaving the field ends there.
    setInsertAfter(goOn ? shown : null);
    setError(null);
    await (async () => {
      const made = await api.reminderCreate(listGuid, title, implied);
      if (typeof made === "string" && made) {
        // The field below follows the real reminder once it has its id.
        setInsertAfter((was) => (was?.guid === standIn ? { ...shown, guid: made, was: standIn } : was));
        if (next) await api.reminderReorder(listGuid, made, next.guid).catch((e) => setError(messageOf(e)));
        if (section && REMINDER_DETAIL_WRITES) await remindersApi.sectionMove(listGuid, made, section).catch((e) => setError(messageOf(e)));
        if (parentGuid) await api.reminderEdit(made, listGuid, { parentGuid }).catch((e) => setError(messageOf(e)));
        if (q?.priority) await api.reminderEdit(made, listGuid, { priority: q.priority }).catch((e) => setError(messageOf(e)));
        if (q?.repeat) await api.reminderSetRepeat(made, listGuid, q.repeat).catch((e) => setError(messageOf(e)));
      }
      await readItemsRef.current();
    })().catch((err: unknown) => {
      setItems((rows) => rows.filter((r) => r.guid !== standIn));
      setInsertAfter((was) => (was?.guid === standIn ? null : was));
      setError(messageOf(err));
    });
  };

  // A press anywhere outside the reminder whose details are open closes them, as a click away
  // closes the info popover on the Mac (Escape is in the keys above). A press that dismisses a
  // menu, a picker's list or a sheet is used up by that, and leaves the details open. They close
  // as the press ends, not as it begins, so the press lands where it was aimed first.
  useEffect(() => {
    if (!openGuid) return undefined;
    let away = false;
    const down = (e: MouseEvent) => {
      const at = e.target as Element | null;
      away = !!at && !overlayOpen() && !at.closest?.(`.rx-row[data-guid="${CSS.escape(openGuid)}"], .rx-pop`);
    };
    const up = () => {
      if (!away) return;
      away = false;
      leaveInfoField();
      setOpenGuid(null);
    };
    document.addEventListener("mousedown", down);
    document.addEventListener("mouseup", up);
    return () => {
      document.removeEventListener("mousedown", down);
      document.removeEventListener("mouseup", up);
    };
  }, [openGuid]);

  /** Sections folded away, kept on this computer: a convenience, so lost storage only unfolds them. */
  const [foldedSections, setFoldedSections] = useState<Set<string>>(readFoldedSections);
  const foldSection = (key: string) =>
    setFoldedSections((was) => {
      const next = new Set(was);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      try {
        localStorage.setItem("skykeep.reminders.folded", JSON.stringify([...next]));
      } catch {
        /* only a fold not kept */
      }
      return next;
    });
  /** A list section's key among the folds, or null where nothing folds: only a list's own
   *  sections fold, as on the iPhone. Others is per list (every list's is called "loose"). */
  const foldKey = useCallback(
    (section: { key: string; heading: string | null }) =>
      inList && section.heading ? (section.key === "loose" ? `${listGuid}/loose` : section.key) : null,
    [inList, listGuid],
  );
  const isFolded = useCallback(
    (section: { key: string; heading: string | null }) => {
      const key = foldKey(section);
      return key !== null && foldedSections.has(key);
    },
    [foldKey, foldedSections],
  );

  /**
   * A reminder typed at the foot of a section, as on the Mac: shown in that section at once,
   * the line read as the field above reads one (a day, a time, a priority, a repeat), then
   * made and filed in the section. Refused, it goes and the words come back to the field.
   */
  const addToSection = async (section: string, typed: string): Promise<boolean> => {
    const line = typed.trim();
    if (!line || !listGuid) return false;
    const said = parseReminder(line);
    const q = understood(said) ? said : null;
    const title = q ? q.title : line;
    const implied = impliedBy(q);
    const standIn = `${STAND_IN}${Date.now()}`;
    setItems((rows) => [...rows, {
      guid: standIn, listGuid, title, notes: null,
      dueAt: implied.dueAt === undefined ? null : implied.allDay ? dayToLocal(implied.dueAt) : implied.dueAt,
      allDay: implied.allDay ?? false, completedAt: null, priority: q?.priority ?? 0, flagged: false,
      parentGuid: null, sectionGuid: section, recurFrequency: q?.repeat?.frequency ?? null,
      recurInterval: q?.repeat?.interval ?? null, etag: null,
    } as Reminder]);
    setError(null);
    return (async () => {
      const made = await api.reminderCreate(listGuid, title, implied);
      if (typeof made === "string" && made) {
        await remindersApi.sectionMove(listGuid, made, section).catch((e) => setError(messageOf(e)));
        if (q?.priority) await api.reminderEdit(made, listGuid, { priority: q.priority }).catch((e) => setError(messageOf(e)));
        if (q?.repeat) await api.reminderSetRepeat(made, listGuid, q.repeat).catch((e) => setError(messageOf(e)));
      }
      await readItemsRef.current();
      return true;
    })().catch((err: unknown) => {
      setItems((rows) => rows.filter((r) => r.guid !== standIn));
      setError(messageOf(err));
      return false;
    });
  };

  /** Whether a section has its own field at its foot: a list's named sections, while not searching. */
  const addsInSection = useCallback(
    (key: string) => inList && REMINDER_DETAIL_WRITES && !searching && key !== "loose" && !key.startsWith(STAND_IN),
    [inList, searching],
  );
  /** The section whose field holds words being typed: drawn wherever the list is scrolled. */
  const [typingIn, setTypingIn] = useState<string | null>(null);
  const heading = inList
    ? (lists.find((l) => l.guid === listGuid)?.title ?? t("reminders.title"))
    : selection.type === "tag"
      ? `#${selection.name}`
      : selection.type === "custom"
        ? (openCustom?.title ?? t("reminders.smartList"))
        : t(SMART.find((s) => s.kind === smartKind)?.title ?? "reminders.title");
  const outstanding = items.filter((r) => !r.completedAt).length;

  /**
   * How many this view actually holds, when that is more than it was handed.
   *
   * The counts come from the library rather than from the list on screen, so they stay true
   * even where the list is only the first thousand of them. Saying nothing would be the
   * dishonest part — a list that quietly stops is worse than one that says where it stopped.
   */
  const heldBack = (() => {
    if (items.length < MOST_AT_ONCE || !counts || gathered) return 0;
    const total = inList
      ? (counts.lists.find(([guid]) => guid === listGuid)?.[1] ?? 0)
      : smartKind ? counts[smartKind] : 0;
    return Math.max(0, total - items.length);
  })();

  /**
   * Reminders in Apple's order, with each subtask directly beneath its parent.
   *
   * The library returns a flat list sorted by date and priority, which is right for the
   * top level and wrong for what hangs off it: a subtask sorted away from its parent reads
   * as an unrelated fragment. This re-threads them without re-sorting either level.
   */
  /**
   * The rows arranged the way Apple arranges them.
   *
   * Every one of Apple's smart lists is grouped, and this app showed each of them as one flat
   * run of reminders — which is most of why the screen felt unlike the real thing even when
   * the same reminders were on it. Today breaks by time of day, Scheduled by date, and the
   * ones that gather from everywhere break by the list each reminder came from.
   *
   * A real list is left alone: Apple does not group inside one either.
   */
  /**
   * Whether a row should name the list it came from.
   *
   * Apple shows it wherever the grouping does not already say so: in Today and Scheduled,
   * which gather from everywhere, but not under a list heading where it would repeat.
   */
  const showListName =
    !searching &&
    !inList &&
    !gathered &&
    smartKind !== "all" &&
    smartKind !== "flagged" &&
    smartKind !== "completed";

  const sections = useMemo(() => {
    if (searching) {
      // Results gather from every list, so the list each came from is the grouping — as in
      // All.
      const byList = new Map<string, typeof threaded>();
      for (const row of threaded) {
        const bucket = byList.get(row.reminder.listGuid);
        if (bucket) bucket.push(row);
        else byList.set(row.reminder.listGuid, [row]);
      }
      return [...byList.entries()].map(([guid, rows]) => {
        const list = listById.get(guid);
        return {
          key: guid,
          heading: list?.title ?? t("reminders.title"),
          colour: list?.colour ?? null,
          dated: false,
          rows,
        };
      });
    }
    if (inList) {
      // Inside a real list the grouping is the list's own sections, which is how Apple shows
      // it: reminders outside any section first with no heading, then each section in the
      // order it was made. A reminder placed in a section that is not here — one deleted
      // since — falls back to the loose ones rather than vanishing.
      const known = new Set(listSections.map((s) => s.guid));
      const loose = threaded.filter(
        (row) => !row.reminder.sectionGuid || !known.has(row.reminder.sectionGuid)
      );
      const named = listSections.map((section) => ({
        key: section.guid,
        heading: section.title as string | null,
        colour: null,
        dated: false,
        rows: threaded.filter((row) => row.reminder.sectionGuid === section.guid),
      }));
      // With sections, the reminders in none come last, under Others, as on the phone;
      // without any, they are the list itself, with no heading.
      return named.length
        ? [...named, { key: "loose", heading: t("reminders.others"), colour: null, dated: false, rows: loose }]
        : [{ key: "loose", heading: null, colour: null, dated: false, rows: loose }];
    }

    const kind = smartKind;
    const now = new Date(clock);
    const listOf = (guid: string) => listById.get(guid);

    if (kind === "today") {
      // Apple's own buckets, each shown only when something is in it: empty "Morning" and
      // "Afternoon" headings above the one reminder due tonight read as missing reminders.
      const buckets: { key: string; heading: string | null; rows: typeof threaded }[] = [
        { key: "loose", heading: null, rows: [] },
        { key: "morning", heading: t("reminders.heading.morning"), rows: [] },
        { key: "afternoon", heading: t("reminders.heading.afternoon"), rows: [] },
        { key: "tonight", heading: t("reminders.heading.tonight"), rows: [] },
      ];
      // A subtask goes where its reminder went, directly under it: filed by its own time, it was
      // drawn nested under whatever reminder ended another part of the day.
      let parentBucket = 0;
      for (const row of threaded) {
        if (row.depth > 0) {
          buckets[parentBucket].rows.push(row);
          continue;
        }
        const due = row.reminder.dueAt;
        // Anything overdue, or with no time at all, sits above the buckets — which is where
        // Apple puts it. A day's reminder has no time either: read as its midnight, it went
        // under Morning, with every one added here.
        if (due === null || row.reminder.allDay || daysApart(now, new Date(due * 1000)) < 0) {
          parentBucket = 0;
        } else {
          const hour = new Date(due * 1000).getHours();
          parentBucket = hour < 12 ? 1 : hour < 17 ? 2 : 3;
        }
        buckets[parentBucket].rows.push(row);
      }
      // Each part of the day in time order, as Today reads; the list's own order put 9:30
      // above 8:30. A subtask keeps its place under its parent.
      // Its subtasks move with it.
      for (const b of buckets.slice(1)) {
        const units: (typeof threaded)[] = [];
        for (const r of b.rows) {
          if (r.depth > 0 && units.length) units[units.length - 1].push(r);
          else units.push([r]);
        }
        units.sort((x, y) => (x[0].reminder.dueAt ?? 0) - (y[0].reminder.dueAt ?? 0));
        b.rows = units.flat();
      }
      return buckets
        .filter((b) => b.rows.length > 0)
        // The buckets are all today, so a row under one needs only its time. The loose rows
        // above are overdue or undated and still have to say which day they mean.
        .map((b) => ({ ...b, colour: null, dated: b.heading !== null }));
    }

    if (kind === "scheduled") {
      const byDay = new Map<number, typeof threaded>();
      const overdue: typeof threaded = [];
      // A subtask goes with its reminder, directly under it, as in Today; one of a reminder not
      // shown here (no date) stands on its own day.
      let parentRows: typeof threaded | null = null;
      for (const row of threaded) {
        if (row.depth > 0 && parentRows) {
          parentRows.push(row);
          continue;
        }
        const due = row.reminder.dueAt;
        if (due === null) {
          parentRows = null;
          continue;
        }
        const days = daysApart(now, new Date(due * 1000));
        if (days < 0) parentRows = overdue;
        else {
          parentRows = byDay.get(days) ?? [];
          byDay.set(days, parentRows);
        }
        parentRows.push(row);
        if (row.depth > 0) parentRows = null;
      }
      const out = overdue.length
        ? [{ key: "overdue", heading: t("reminders.heading.overdue"), colour: null, dated: false, rows: overdue }]
        : [];
      for (const days of [...byDay.keys()].sort((a, b) => a - b)) {
        const when = new Date(now.getFullYear(), now.getMonth(), now.getDate() + days);
        out.push({
          key: `d${days}`,
          heading:
            days === 0
              ? t("reminders.today")
              : days === 1
                ? t("reminders.tomorrow")
                : dateText(when, {
                    weekday: "short",
                    day: "numeric",
                    month: "short",
                  }),
          colour: null,
          dated: true,
          rows: byDay.get(days) ?? [],
        });
      }
      return out;
    }

    // All, Flagged and Completed gather from everywhere, so the list each came from is the
    // grouping.
    const byList = new Map<string, typeof threaded>();
    for (const row of threaded) {
      const bucket = byList.get(row.reminder.listGuid);
      if (bucket) bucket.push(row);
      else byList.set(row.reminder.listGuid, [row]);
    }
    return [...byList.entries()]
      .sort(([a], [b]) => listOrder(listOf(a), listOf(b)))
      .map(([guid, rows]) => ({
        key: guid,
        heading: listOf(guid)?.title ?? t("reminders.title"),
        colour: listOf(guid)?.colour ?? null,
        // Grouped by list rather than by day, so a row still has to name its day.
        dated: false,
        rows,
      }));
  }, [threaded, inList, smartKind, listById, listSections, searching, clock, t, dateText]);

  /**
   * The view as lines, for drawing only those in view (lib/windowed): each section's heading,
   * each reminder's row, and the field for the next reminder below the row it follows. Ten
   * thousand rows were ten thousand in the page, each made, styled and laid out whenever the
   * list changed: a list of 1,000 took WebKit most of a second to open, 10,000 five.
   *
   * A line's kind is a guess at its height until it is drawn and measured: a heading, or a row
   * of one, two or three lines (its notes, its date and tags, its place or link).
   */
  const lines = useMemo(() => {
    const keys: string[] = [];
    const kinds: number[] = [];
    /** Each section's first line, and after the last the count. */
    const starts: number[] = [];
    /** Each reminder's line, by its id. */
    const at = new Map<string, number>();
    /** The reminders' ids top to bottom, as the arrows walk them. */
    const order: string[] = [];
    /** The line of the field for the next reminder, if one is open. */
    let next = -1;
    /** The line of each section's own field at its foot, by the section's key. */
    const adds = new Map<string, number>();
    const anchored = (g: string) => insertAfter !== null && (g === insertAfter.guid || g === insertAfter.was);
    for (const section of sections) {
      starts.push(keys.length);
      if (section.heading) {
        keys.push(`\u0000section:${section.key}`);
        kinds.push(inList ? LINE.listHeading : LINE.heading);
      }
      if (isFolded(section)) continue;
      section.rows.forEach(({ reminder: r, depth }, i) => {
        at.set(r.guid, keys.length);
        order.push(r.guid);
        keys.push(r.guid);
        const mark = marks.get(r.guid);
        const meta = r.dueAt !== null || r.recurFrequency != null || (showListName && listById.has(r.listGuid))
          || (tagsOf.get(r.guid)?.length ?? 0) > 0 || !!mark?.urgent;
        const more = (r.notes ? 1 : 0) + (meta ? 1 : 0) + (mark && (mark.location || mark.messaging || mark.url) ? 1 : 0);
        kinds.push(Math.min(more, 2));
        // Below the one Return was pressed on, after its subtasks.
        const below =
          insertAfter !== null &&
          (anchored(r.guid) || (depth > 0 && r.parentGuid !== null && anchored(r.parentGuid))) &&
          !(section.rows[i + 1]?.reminder.parentGuid && anchored(section.rows[i + 1].reminder.parentGuid!));
        if (below) {
          next = keys.length;
          keys.push("\u0000next");
          kinds.push(LINE.row);
        }
      });
      if (addsInSection(section.key)) {
        adds.set(section.key, keys.length);
        keys.push(`\u0000add:${section.key}`);
        kinds.push(LINE.row);
      }
    }
    starts.push(keys.length);
    return { keys, kinds: Uint8Array.from(kinds), starts, at, order, next, adds };
  }, [isFolded, addsInSection, sections, insertAfter, inList, marks, tagsOf, showListName, listById]);
  // Drawn wherever the list is scrolled: the open reminder's row, the one with the focus, the
  // one being dragged, the next reminder's field and the heading being renamed.
  const lineOf = (guid: string | null) => (guid ? (lines.at.get(guid) ?? -1) : -1);
  const naming = namingSection ? sections.findIndex((s) => s.key === namingSection && s.heading) : -1;
  const keepLines = [
    lineOf(openGuid), lineOf(dragging), lines.next, typingIn ? (lines.adds.get(typingIn) ?? -1) : -1, naming >= 0 ? lines.starts[naming] : -1,
  ];
  const { parts, span, drawHeld } = useWindowed(mainRef, {
    count: lines.keys.length,
    kinds: lines.kinds,
    keys: lines.keys,
    scope: `${JSON.stringify(selection)}\u0000${searching}`,
    estimate: LINE_HEIGHTS,
    keep: keepLines,
    held: keyRow,
  });
  useLayoutEffect(() => {
    drawKeyRow.current = drawHeld;
  });
  const drawn = useMemo(() => {
    const on = new Uint8Array(lines.keys.length);
    for (const p of parts) if (!("skip" in p)) on.fill(1, p.from, p.to);
    return on;
  }, [parts, lines]);
  // The row with the focus, followed without a draw: kept drawn by the next one (a scroll's), so
  // scrolling far from it never takes the focus with it.
  useEffect(() => {
    const main = mainRef.current;
    if (!main) return undefined;
    const onFocus = (e: FocusEvent) => {
      keyRow.current = (e.target as HTMLElement | null)?.closest?.<HTMLElement>(".rx-row[data-guid]")?.dataset.guid ?? null;
    };
    main.addEventListener("focusin", onFocus);
    return () => main.removeEventListener("focusin", onFocus);
  }, []);
  useLayoutEffect(() => {
    walk.current = { order: lines.order, leaving };
  });

  const countOf = (guid: string) => counts?.lists.find(([g]) => g === guid)?.[1] ?? 0;
  const openList = inList ? (lists.find((l) => l.guid === listGuid) ?? null) : null;
  const smartOpen = smartKind ? SMART.find((x) => x.kind === smartKind) : undefined;
  /** The colour the open view is drawn in: its list's, or its built-in view's. */
  const accent = searching
    ? "var(--text)"
    : openList
      ? colourOf(openList)
      : openCustom
        ? smartColour(openCustom)
        : selection.type === "tag"
          ? "var(--sk-blue)"
          : (smartOpen?.colour ?? "var(--sk-blue)");
  /**
   * The view's title in its own colour, as Reminders titles every list: the list's colour at
   * the nearest shade that reads as text (4.5:1) on the window, for each appearance, the
   * stylesheet taking the one drawn (reminders.css). A colour named by the theme keeps the tint.
   */
  const titleShades = /^#[0-9a-f]{6}$/i.test(accent)
    ? { "--list-strong-light": accentShades(hexRgb(accent), "light").strong, "--list-strong-dark": accentShades(hexRgb(accent), "dark").strong }
    : {};

  /**
   * The sidebar in Apple's order: a list or group at the top level wherever it was walked,
   * with a group's lists beneath it. Pinned lists are tiles instead, as on the phone.
   */
  // In the order they were pinned, oldest first, as the phone shows them (not the lists' own
  // order); a pin with no date (kept before it was read) goes last, in the lists' order.
  const pinned = lists
    .filter((l) => l.pinned)
    .map((l, i) => ({ l, i }))
    .sort(pinOrder)
    .map(({ l }) => l);
  // Another account's lists follow iCloud's under the account's name, as Reminders shows them.
  const accountLists = accounts
    .map((account) => ({ account, lists: lists.filter((l) => davAccountOf(l.guid) === account.id) }))
    .filter((a) => a.lists.length > 0);
  const topLevel = [
    ...lists
      .filter((l) => isICloud(l.guid) && !l.pinned && !(l.groupGuid && groups.some((g) => g.guid === l.groupGuid)))
      .map((list) => ({ kind: "list" as const, order: list.sortOrder, list })),
    ...groups.map((group) => ({ kind: "group" as const, order: group.sortOrder, group })),
  ].sort((a, b) => a.order - b.order);
  const inGroup = (guid: string) => lists.filter((l) => !l.pinned && l.groupGuid === guid);

  const listRow = (list: ReminderList, nested: boolean) => (
    <div className={`rx-list-row${nested ? " nested" : ""}${listMenu?.list.guid === list.guid ? " is-menu" : ""}`} key={list.guid}>
      {renaming === list.guid ? (
        <input
          className="field rx-rename"
          defaultValue={list.title}
          autoFocus
          aria-label={t("reminders.renameItem", { title: list.title })}
          onBlur={(e) => {
            const title = e.target.value.trim();
            setRenaming(null);
            if (title && title !== list.title) {
              void listWrite(() => api.reminderListRename(list.guid, title));
            }
          }}
          onKeyDown={(e) => {
            if (composing(e)) return;
            if (e.key === "Enter") e.currentTarget.blur();
            if (e.key === "Escape") {
              e.currentTarget.value = list.title;
              e.currentTarget.blur();
            }
          }}
        />
      ) : (
        <>
          <button
            className="source-row rx-list"
            aria-current={picked.type === "list" && picked.guid === list.guid}
            onClick={() => {
              setQuery("");
              setSelection({ type: "list", guid: list.guid });
              setDetail(true);
            }}
            onDoubleClick={() => setRenaming(list.guid)}
            onContextMenu={(e) => {
              e.preventDefault();
              setListMenu({ list, at: { x: e.clientX, y: e.clientY, alignRight: false } });
            }}
            // A reminder dragged onto another list moves to it, its subtasks with it, as on the
            // Mac. Marked on the element itself while it is over it, as the rows mark a drop.
            onDragOver={(e) => {
              const moving = draggingRef.current ? items.find((x) => x.guid === draggingRef.current) : null;
              if (!moving || moving.listGuid === list.guid || !sameAccount(moving.listGuid, list.guid)) return;
              e.preventDefault();
              e.dataTransfer.dropEffect = "move";
              e.currentTarget.classList.add("is-drop-target");
            }}
            onDragLeave={(e) => e.currentTarget.classList.remove("is-drop-target")}
            onDrop={(e) => {
              e.currentTarget.classList.remove("is-drop-target");
              const moving = draggingRef.current ? items.find((x) => x.guid === draggingRef.current) : null;
              if (!moving || moving.listGuid === list.guid || !sameAccount(moving.listGuid, list.guid)) return;
              e.preventDefault();
              markDrop(null);
              draggingRef.current = null;
              setDragging(null);
              void moveToList(moving, list.guid);
            }}
          >
            <span className="rx-badge" style={{ background: colourOf(list) }}>
              <ListEmblem emblem={list.emblem} />
            </span>
            <span className="source-name rx-list-name">{list.title}</span>
            <span className="count">{countOf(list.guid)}</span>
          </button>
          {/* One ⋯ over where the count sits, as Notes' and Contacts' rows have: three
              buttons there covered the list's own name. Right-click opens the same menu. */}
          <button
            className="icon-button small round row-more rx-list-more"
            aria-label={t("ui.actionsFor", { name: list.title })}
            aria-haspopup="menu"
            onClick={(e) => {
              const r = e.currentTarget.getBoundingClientRect();
              setListMenu({ list, at: { x: r.right, y: r.bottom + 4, alignRight: true } });
            }}
          >
            <span aria-hidden="true">•••</span>
          </button>
        </>
      )}
    </div>
  );

  const tile = (
    key: string,
    title: string,
    glyph: GlyphName | { emblem: string | null | undefined },
    colour: string,
    count: number,
    current: boolean,
    choose: () => void,
  ) => (
    <button
      key={key}
      className="rx-tile"
      aria-current={current}
      aria-label={t("reminders.tileAria", { title, count })}
      style={{ "--tile": colour } as React.CSSProperties}
      onClick={() => {
        setQuery("");
        choose();
        setDetail(true);
      }}
    >
      <span className="rx-tile-glyph">
        {typeof glyph === "string" ? <Glyph name={glyph} /> : <ListEmblem emblem={glyph.emblem} />}
      </span>
      <span className="rx-tile-count">{loaded ? count : "\u00a0"}</span>
      <span className="rx-tile-name">{title}</span>
    </button>
  );

  /** Where a reminder typed at the foot of the view is filed, when that is a choice. */
  // Completed has nothing to add to, as on the Mac: a reminder begins open.
  const canAdd = (!gathered || (selection.type === "tag" && REMINDER_DETAIL_WRITES)) && smartKind !== "completed";
  const addNow = useRef(add);
  useLayoutEffect(() => {
    addNow.current = add;
  });
  const onAdd = useCallback((typed: string, said: QuickReminder | null) => addNow.current(typed, said), []);
  // A completed one chosen from the suggestions comes back open, as unticking it does.
  const toggleNow = useRef(toggle);
  useLayoutEffect(() => {
    toggleNow.current = toggle;
  });
  // Reads only the ref, so the compiler keeps it the same function for the row's whole life.
  const onRevive = (r: Reminder) => toggleNow.current(r);
  const addRow = targetListGuid && !searching && canAdd && (
    <AddReminder
      key={draftPlace}
      drafts={drafts}
      place={draftPlace}
      onAdd={onAdd}
      label={inList ? t("reminders.addTo", { name: heading }) : targetList ? t("reminders.addTo", { name: targetList.title }) : t("reminders.addToAList")}
      // From a built-in view, where it lands is a real choice, so it is shown.
      lists={!inList && targetList && lists.length > 1 ? lists : null}
      target={targetListGuid}
      onChooseList={chooseList}
      onRevive={onRevive}
    />
  );

  const rowActions = useRef<RowActions>(null!);
  const actions: RowActions = {
    toggle, askRemove, rename, indent, outdent, flag, setNotes, setUrl, setDue, setEarly, setRepeat,
    tagAdd, tagRemove, setPriority, moveToList, moveToSection, openTag, setOpenGuid, reorder,
    foldSubtasks,
    step: (guid, key) => {
      const order = lines.order;
      const at = order.indexOf(guid);
      const to = key === "Home" ? 0 : key === "End" ? order.length - 1 : at + (key === "ArrowDown" ? 1 : -1);
      focusRow(order[Math.max(0, Math.min(order.length - 1, to))] ?? null);
    },
    stepTitle: (guid, down, caret) => {
      // The field for the next reminder is a stop too; a heading is not.
      let to = (lines.at.get(guid) ?? -1) + (down ? 1 : -1);
      while (to >= 0 && to < lines.keys.length && lines.keys[to].startsWith("\u0000section:")) to += down ? 1 : -1;
      if (to < 0 || to >= lines.keys.length) return false;
      if (to === lines.next) {
        const field = document.querySelector<HTMLInputElement>(".rx-next .rx-title");
        if (!field) return false;
        field.focus();
        field.setSelectionRange(Math.min(caret, field.value.length), Math.min(caret, field.value.length));
      } else focusRow(lines.keys[to], { caret });
      return true;
    },
    next: (r) => {
      // Below it in a list, where its order is the list's; elsewhere, at the foot of the view.
      if (inList && !searching && !r.completedAt) setInsertAfter(r);
      else window.setTimeout(() => document.querySelector<HTMLInputElement>(".rx-add input")?.focus(), 0);
    },
    openMenu: (reminder, at) => setRowMenu({ reminder, at }),
    dragging: () => draggingRef.current,
    startDrag: (guid) => {
      draggingRef.current = guid;
      setDragging(guid);
    },
    endDrag: () => {
      draggingRef.current = null;
      setDragging(null);
      markDrop(null);
    },
    markDrop,
  };
  // Set after each draw, before any row can be pressed: every row reads the latest.
  useLayoutEffect(() => {
    rowActions.current = actions;
  });
  // The window's keys, read with everything as it is when each is pressed.
  const keys = useEffectEvent((e: KeyboardEvent) => {
    if (e.defaultPrevented) return;
    // A menu, a picker's list or a sheet over the screen has the keys to itself — not a screen's
    // own list of rows, which overlayOpen skips.
    if (overlayOpen()) return;
    const target = e.target as HTMLElement | null;
    const typing = !!target?.closest?.("input, textarea, select, [contenteditable]");
    const command = (e.ctrlKey || e.metaKey) && !e.altKey;
    const k = e.key.toLowerCase();
    if (command && k === "n") {
      e.preventDefault();
      if (e.shiftKey) {
        setDetail(false);
        setAddingList(true);
        document.querySelector<HTMLInputElement>(".rx-new-list input")?.focus();
        return;
      }
      if (!targetListGuid) return;
      setDetail(true);
      if (searching) setQuery("");
      if (!canAdd) setSelection({ type: "list", guid: targetListGuid });
      setWantAdd((n) => n + 1);
      return;
    }
    if (command && !e.shiftKey && k === "f") {
      e.preventDefault();
      searchRef.current?.focus();
      searchRef.current?.select();
      return;
    }
    // Ctrl+Z, Edit ▸ Undo: the last delete taken back. A field being typed in keeps its own undo.
    if (command && !e.shiftKey && k === "z" && !typing && undoable) {
      e.preventDefault();
      if (e.repeat) return;
      void undoDelete(undoable);
      return;
    }
    // The reminder the keys act on: the row the focus is in, or the one whose details are open.
    const chosen = () => {
      const row = (document.activeElement as HTMLElement | null)?.closest?.<HTMLElement>(".rx-row");
      // In a row with no reminder yet (the next one being typed), there is none to act on.
      const guid = row ? (row.dataset.guid ?? null) : openGuid;
      return guid ? (items.find((r) => r.guid === guid) ?? null) : null;
    };
    if (command && e.shiftKey && (k === "f" || k === "c")) {
      e.preventDefault();
      if (e.repeat) return;
      const r = chosen();
      if (!r || r.guid.startsWith(STAND_IN)) return;
      if (k === "f") void flag(r);
      else toggle(r);
      return;
    }
    if (command && k === "e") {
      // Show All Subtasks (Ctrl+E) and Hide All Subtasks (Ctrl+Shift+E), as the View menu has them.
      e.preventDefault();
      const next = e.shiftKey ? new Set([...hiddenSubtasks, ...kidsOf.keys()]) : new Set<string>();
      setHiddenSubtasks(next);
      keepHiddenSubtasks(next);
      return;
    }
    if (command && e.shiftKey && k === "h") {
      e.preventDefault();
      if (inList) setShowDone((v) => !v);
      return;
    }
    if (command && !e.shiftKey && k === "t") {
      // Due Today: the day moves to today; a time it had is kept, on its own zone's clock.
      e.preventDefault();
      if (e.repeat) return;
      const r = chosen();
      if (!r || r.guid.startsWith(STAND_IN)) return;
      const now = new Date();
      const day = `${now.getFullYear()}-${pad2(now.getMonth() + 1)}-${pad2(now.getDate())}`;
      const w = r.dueAt !== null && !r.allDay ? wallIn(zoneOf(r), r.dueAt) : null;
      void setDue(r, day, w ? `${pad2(w.h)}:${pad2(w.min)}` : null);
      return;
    }
    if (command && !e.shiftKey && k === "i") {
      e.preventDefault();
      const row = (document.activeElement as HTMLElement | null)?.closest?.<HTMLElement>(".rx-row");
      const guid = row?.dataset.guid ?? openGuid;
      if (!guid) return;
      if (openGuid === guid) leaveInfoField();
      setOpenGuid(openGuid === guid ? null : guid);
      // The row keeps the keys, so Ctrl+I again closes what it opened.
      if (row && openGuid === guid) row.focus();
      return;
    }
    // Escape, as in the Mac's info popover: while a field in the details is being typed in it
    // leaves the field, keeping what it holds; then it closes the details, and the keys go back
    // to the reminder's row. A field elsewhere (a title, the search) keeps Escape to itself.
    if (e.key === "Escape" && openGuid && !command && !e.altKey && !e.isComposing) {
      const row = document.querySelector<HTMLElement>(`.rx-row[data-guid="${CSS.escape(openGuid)}"]`);
      const editing = !!target?.matches?.('textarea, [contenteditable], input:not([type="checkbox"]):not([type="radio"])');
      if (editing && !target?.closest?.(".rx-detail")) return;
      e.preventDefault();
      if (editing) {
        row?.focus();
        return;
      }
      const active = document.activeElement;
      setOpenGuid(null);
      if (!active || active === document.body || row?.contains(active) || active.closest(".rx-pop")) row?.focus();
      return;
    }
    if (typing || command || e.altKey) return;
    // Arrows from nowhere in particular start at the first (or last) reminder.
    if ((e.key === "ArrowDown" || e.key === "ArrowUp") && !target?.closest?.(".rx-row, .rx-side, button, [role]")) {
      const order = walk.current.order;
      const pick = e.key === "ArrowDown" ? order[0] : order[order.length - 1];
      if (pick) {
        e.preventDefault();
        focusRow(pick);
      }
    }
  });
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => keys(e);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <div
      className={`rx${detail && !searching ? " is-detail" : ""}${searching ? " is-searching" : ""}`}
      style={{ "--accent": accent, ...titleShades } as unknown as React.CSSProperties}
    >
      <aside className="rx-side" aria-label={t("ui.reminderLists")}>
        <SearchField
          ref={searchRef}
          className="rx-search"
          placeholder={t("reminders.search")}
          aria-label={t("reminders.searchAria")}
          value={query}
          onChange={setQuery}
          onKeyDown={(e) => {
            if (composing(e)) return;
            if (e.key === "Escape") setQuery("");
          }}
        />

        <div className="rx-tiles">
          {SMART.map((smart) =>
            tile(
              smart.kind,
              t(smart.title),
              smart.glyph,
              smart.colour,
              counts?.[smart.kind] ?? 0,
              !searching && picked.type === "smart" && picked.kind === smart.kind,
              () => setSelection({ type: "smart", kind: smart.kind }),
            ),
          )}
          {pinned.map((list) =>
            tile(
              list.guid,
              list.title,
              { emblem: list.emblem },
              colourOf(list),
              countOf(list.guid),
              !searching && picked.type === "list" && picked.guid === list.guid,
              () => setSelection({ type: "list", guid: list.guid }),
            ),
          )}
        </div>

        {/* With another account's lists below, iCloud's are headed by their account too. */}
        <p className="side-heading rx-side-heading">{accountLists.length > 0 ? "iCloud" : t("reminders.myLists")}</p>
        <div className="rx-lists">
          {topLevel.map((entry) =>
            entry.kind === "list" ? (
              listRow(entry.list, false)
            ) : (
              <div className="rx-group" key={entry.group.guid}>
                <button
                  className="source-row rx-group-row"
                  aria-expanded={!folded.has(entry.group.guid)}
                  onClick={() => toggleFolded(entry.group.guid)}
                >
                  <span className="rx-group-glyph">
                    <Glyph name="folder" />
                  </span>
                  <span className="source-name rx-list-name">{entry.group.title}</span>
                  <span className="rx-chevron">
                    <Glyph name="chevron" />
                  </span>
                </button>
                {!folded.has(entry.group.guid) &&
                  inGroup(entry.group.guid).map((list) => listRow(list, true))}
              </div>
            ),
          )}
          {/* Smart lists made by hand, after the lists, as the Mac shows them: a filter in its
              colour, with what it holds now. */}
          {customLists.map((smart) => {
            const title = smart.title ?? t("reminders.smartList");
            return (
              <div className={`rx-list-row${smartMenu?.list.guid === smart.guid ? " is-menu" : ""}`} key={smart.guid}>
                <button
                  className="source-row rx-list rx-smart-row"
                  aria-current={picked.type === "custom" && picked.guid === smart.guid}
                  onClick={() => {
                    setQuery("");
                    setSelection({ type: "custom", guid: smart.guid });
                    setDetail(true);
                  }}
                  onDoubleClick={() => setSmartEdit({ list: smart })}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    setSmartMenu({ list: smart, at: { x: e.clientX, y: e.clientY, alignRight: false } });
                  }}
                >
                  <span className="rx-badge" style={{ background: smartColour(smart) }}>
                    {smart.emblem ? <ListEmblem emblem={smart.emblem} /> : <ListFilter aria-hidden="true" {...icon("md")} />}
                  </span>
                  <span className="source-name rx-list-name">{title}</span>
                  <span className="count">{customCounts.get(smart.guid) ?? 0}</span>
                </button>
                <button
                  className="icon-button small round row-more rx-list-more"
                  aria-label={t("ui.actionsFor", { name: title })}
                  aria-haspopup="menu"
                  onClick={(e) => {
                    const r = e.currentTarget.getBoundingClientRect();
                    setSmartMenu({ list: smart, at: { x: r.right, y: r.bottom + 4, alignRight: true } });
                  }}
                >
                  <span aria-hidden="true">•••</span>
                </button>
              </div>
            );
          })}
        </div>
        {accountLists.map(({ account, lists: own }) => (
          <Fragment key={account.id}>
            <p className="side-heading rx-side-heading rx-account-heading" title={account.problem ?? undefined}>
              {account.title}
              {account.problem && <span className="rx-account-problem" aria-label={account.problem}>!</span>}
            </p>
            <div className="rx-lists" role="group" aria-label={account.title}>
              {own.map((list) => listRow(list, false))}
            </div>
          </Fragment>
        ))}
        {loaded && lists.length === 0 && !arriving && <p className="side-heading">{t("ui.noListsYet")}</p>}

        {tags.length > 0 && (
          <>
            <p className="side-heading rx-side-heading">{t("reminders.tagsHeading")}</p>
            <div className="rx-tags" role="group" aria-label={t("reminders.tagsHeading")}>
              {tags.map((tag) => {
                const current = !searching && picked.type === "tag" && picked.name.toLowerCase() === tag.name.toLowerCase();
                return (
                  <button
                    key={tag.name}
                    className="rx-tag-chip"
                    data-tag={tag.name}
                    aria-current={current}
                    aria-label={t(`reminders.tagCount${plural(tag.open)}`, { tag: tag.name, count: tag.open })}
                    onClick={() => {
                      setQuery("");
                      setSelection({ type: "tag", name: tag.name });
                      setDetail(true);
                    }}
                  >
                    #{tag.name}
                  </button>
                );
              })}
            </div>
          </>
        )}

        {addingList ? (
          <form className="rx-new-list" onSubmit={createList}>
            <input
              className="field rx-rename"
              value={newList}
              onChange={(e) => setNewList(e.target.value)}
              placeholder={t("reminders.listName")}
              aria-label={t("reminders.newListName")}
              autoFocus
              onBlur={() => !newList.trim() && setAddingList(false)}
              onKeyDown={(e) => {
                if (e.key !== "Escape") return;
                e.stopPropagation();
                setNewList("");
                setAddingList(false);
              }}
            />
          </form>
        ) : (
          <div className="rx-side-adds">
            <button className="side-add" onClick={() => setAddingList(true)}>
              <Glyph name="plus" />
              {t("reminders.addList")}
            </button>
            {/* A smart list, as File ▸ New Smart List makes one on a Mac. */}
            <button
              className="icon-button small rx-side-smart"
              aria-label={t("reminders.smartRules.newSmartList")}
              title={t("reminders.smartRules.newSmartList")}
              onClick={() => setSmartEdit({ list: null })}
            >
              <ListFilter {...icon("md")} aria-hidden="true" />
            </button>
          </div>
        )}
        <AppFoot />
      </aside>

      <section className="rx-main" ref={mainRef}>
        <button className="compact-back" onClick={() => setDetail(false)}>
          <ChevronLeft {...icon("lg")} aria-hidden="true" />
          <span>{t("reminders.lists")}</span>
        </button>
        <header className="pane-head rx-head">
          <PaneTitle
            count={
              // Its line is kept until the first read answers, so nothing moves when it comes.
              itemsIn === 0
                ? "\u00a0"
                : smartKind === "completed" && !searching
                  ? t("reminders.completedCount", { count: items.length - outstanding })
                  : t(`reminders.count${plural(outstanding)}`, { count: outstanding })
            }
          >
            {searching ? t("reminders.resultsFor", { query: query.trim() }) : heading}
          </PaneTitle>
          {inList && openList && !searching && (
            <button
              className="link rx-sort"
              aria-haspopup="menu"
              aria-expanded={sortMenu !== null}
              onClick={(e) => {
                const box = e.currentTarget.getBoundingClientRect();
                setSortMenu({ x: box.right, y: box.bottom + 4, alignRight: true });
              }}
            >
              {t("reminders.sort.sortBy")}
            </button>
          )}
          {inList && showDone && !searching && items.some((r) => r.completedAt) && (
            <button
              className="link rx-clear"
              aria-haspopup="menu"
              aria-expanded={clearMenu !== null}
              onClick={(e) => {
                const box = e.currentTarget.getBoundingClientRect();
                setClearMenu({ x: box.right, y: box.bottom + 4, alignRight: true });
              }}
            >
              {t("reminders.clear.clear")}
            </button>
          )}
          {inList && (
            <button className="link rx-show-done" onClick={() => setShowDone((v) => !v)}>
              {showDone ? t("reminders.hideCompleted") : t("reminders.showCompleted")}
            </button>
          )}
        </header>
        {sortMenu && openList && (
          <RowMenu
            at={sortMenu}
            onClose={() => setSortMenu(null)}
            entries={sortEntries(words, openList, (sorting) => void sortList(openList, sorting))}
          />
        )}
        {clearMenu && listGuid && (
          <RowMenu
            at={clearMenu}
            onClose={() => setClearMenu(null)}
            entries={CLEAR_CHOICES.map((c) => ({ label: t(c.label), run: () => void clearCompleted(listGuid, c.months) }))}
          />
        )}
        <Unsent refused={outbox.refused} what="a change to a reminder" onResend={(r) => void outbox.resend(r)} onDiscard={(r) => void outbox.discard(r)} />

        {/* An account with no lists: a reminder cannot exist outside one, so the one thing
            that helps is offered instead of an add field with nowhere to go. */}
        <Arriving service="reminders" text={t("reminders.arriving")} />
        {lists.length === 0 && loaded && !arriving && (
          <EmptyState
            className="rem-nolists"
            title={t("empty.noLists")}
            action={{ label: t("reminders.createList"), run: () => void makeFirstList(), disabled: syncing }}
          >
            {t("reminders.emptyLists")}
          </EmptyState>
        )}

        {unknownRules.length > 0 && selection.type === "custom" && !searching && (
          <p className="rx-capped" role="status">
            {t("reminders.partialRules")}
          </p>
        )}

        {heldBack > 0 && (
          <p className="rx-capped" role="status">
            {t("reminders.capped", { shown: MOST_AT_ONCE.toLocaleString(), more: heldBack.toLocaleString() })}
          </p>
        )}

        {/* Only the lines in view are drawn, and a screenful either side (lib/windowed); the
            rest is held as space of their height. Each section is still a list of its own. */}
        {(() => {
          const out: React.ReactNode[] = [];
          let pending = 0;
          const space = (key: string) => {
            if (pending > 0) out.push(<div key={key} className="list-skip" aria-hidden="true" style={{ height: pending }} />);
            pending = 0;
          };
          sections.forEach((section, k) => {
            const from = lines.starts[k];
            const to = lines.starts[k + 1];
            let any = from === to;
            for (let l = from; l < to && !any; l++) any = drawn[l] === 1;
            if (!any) {
              pending += span(from, to);
              return;
            }
            const head = section.heading ? from : -1;
            if (head >= 0 && !drawn[head]) pending += span(head, head + 1);
            space(`space-${section.key}`);
            const rows: React.ReactNode[] = [];
            let gap = 0;
            const skipped = (key: string) => {
              if (gap > 0) rows.push(<li key={key} className="list-skip" role="presentation" aria-hidden="true" style={{ height: gap }} />);
              gap = 0;
            };
            if (!isFolded(section)) section.rows.forEach(({ reminder, depth }, i) => {
              const line = lines.at.get(reminder.guid)!;
              if (!drawn[line]) gap += span(line, line + 1);
              else {
                skipped(`skip-${reminder.guid}`);
                const isOpen = openGuid === reminder.guid;
                rows.push(
                  <ReminderRow
                    key={reminder.guid}
                    reminder={reminder}
                    line={line}
                    place={i + 1}
                    of={section.rows.length}
                    depth={depth}
                    dated={section.dated}
                    today={reminder.dueAt === null ? 0 : today}
                    pastDue={reminder.dueAt !== null && reminder.dueAt * 1000 <= clock}
                    isOpen={isOpen}
                    marks={marks.get(reminder.guid)}
                    tags={isOpen && detailOf?.guid === reminder.guid ? detailOf.tags : (tagsOf.get(reminder.guid) ?? NO_TAGS)}
                    knownTags={isOpen ? tagNames : NO_TAGS}
                    home={listById.get(reminder.listGuid)}
                    showListName={showListName}
                    justMoved={moved?.guid === reminder.guid ? moved.text : null}
                    waiting={outbox.waiting.has(reminder.guid)}
                    leaving={leaving.has(reminder.guid)}
                    settling={settling.has(reminder.guid)}
                    isDragging={dragging === reminder.guid}
                    canReorder={canReorder}
                    inList={inList}
                    act={rowActions}
                    focusedRef={focusedBeforePress}
                    // What only the open row's details read: left out of every other row, so a
                    // change to any of it draws one row again, not a thousand.
                    detailOf={isOpen ? detailOf : null}
                    moreOf={isOpen ? moreOf : null}
                    lists={isOpen ? lists : NO_LISTS}
                    sections={isOpen ? listSections : NO_SECTIONS}
                    section={isOpen ? sectionOf(reminder) : null}
                    subtasks={isOpen ? items.filter((x) => x.parentGuid === reminder.guid).length : 0}
                    kids={depth === 0 ? (kidsOf.get(reminder.guid) ?? 0) : 0}
                    kidsHidden={hiddenSubtasks.has(reminder.guid)}
                  />,
                );
              }
              // The next reminder's field goes below the one Return was pressed on, after its
              // subtasks: the same field throughout, keyed apart from the rows, so a row
              // becoming real under it (its stand-in replaced) never takes what is being typed.
              // It is always drawn.
              if (lines.next === line + 1 && insertAfter) {
                skipped("skip-next");
                rows.push(
                  <NextReminder
                    key="rx-next"
                    line={line + 1}
                    subtask={Boolean(insertAfter.parentGuid)}
                    onAdd={(text, goOn) => {
                      const anchor = insertAfter;
                      if (text.trim()) void addBelow(text, anchor, goOn);
                      else setInsertAfter(null);
                    }}
                    onCancel={() => setInsertAfter(null)}
                  />,
                );
              }
            });
            const addLine = lines.adds.get(section.key);
            if (addLine !== undefined) {
              if (!drawn[addLine]) gap += span(addLine, addLine + 1);
              else {
                skipped(`skip-add-${section.key}`);
                rows.push(
                  <SectionAdd
                    key={`rx-add-${section.key}`}
                    line={addLine}
                    name={section.heading ?? ""}
                    drafts={drafts}
                    place={`${draftPlace} ${section.key}`}
                    onAdd={(title) => addToSection(section.key, title)}
                    onTyping={(typing) => setTypingIn((was) => (typing ? section.key : was === section.key ? null : was))}
                  />,
                );
              }
            }
            skipped("skip-end");
            // Spaced by a class of its own rather than by what is next to it in the page, which
            // depends on what is drawn: the first section's heading close under the title, and a
            // list's section after an empty one close under that one.
            const place = `${k === 0 ? " is-top" : ""}${k > 0 && sections[k - 1].rows.length === 0 ? " after-empty" : ""}`;
            out.push(
              <Fragment key={section.key}>
                {section.heading && drawn[head] === 1 &&
                  (inList && REMINDER_DETAIL_WRITES && namingSection === section.key ? (
                    <input
                      className="field rx-section-name"
                      data-line={head}
                      defaultValue={section.heading}
                      autoFocus
                      aria-label={t("reminders.renameSection", { name: section.heading })}
                      onBlur={(e) => {
                        setNamingSection(null);
                        const found = listSections.find((x) => x.guid === section.key);
                        if (found) void renameSection(found, e.target.value);
                      }}
                      onKeyDown={(e) => {
                        if (composing(e)) return;
                        if (e.key === "Enter") e.currentTarget.blur();
                        if (e.key === "Escape") {
                          e.currentTarget.value = section.heading ?? "";
                          e.currentTarget.blur();
                        }
                      }}
                    />
                  ) : (
                    <h2
                      className={`rx-section${section.dated ? " is-quiet" : ""}${inList ? " is-list-section" : ""}${place}`}
                      data-line={head}
                      style={section.colour ? { color: section.colour } : undefined}
                      data-section={inList ? section.key : undefined}
                      onContextMenu={
                        inList && REMINDER_DETAIL_WRITES && listSections.some((x) => x.guid === section.key)
                          ? (e) => {
                              e.preventDefault();
                              setSectionMenu({ guid: section.key, at: { x: e.clientX, y: e.clientY, alignRight: false } });
                            }
                          : undefined
                      }
                      onDoubleClick={
                        inList && REMINDER_DETAIL_WRITES && section.key !== "loose" && !section.key.startsWith(STAND_IN)
                          ? () => setNamingSection(section.key)
                          : undefined
                      }
                    >
                      {section.heading}
                      {foldKey(section) !== null && (
                        <button
                          type="button"
                          className="rx-section-fold"
                          aria-label={t(isFolded(section) ? "reminders.expandGroup" : "reminders.collapseGroup", { name: section.heading ?? "" })}
                          aria-expanded={!isFolded(section)}
                          onClick={(event) => {
                            event.stopPropagation();
                            foldSection(foldKey(section)!);
                          }}
                          onDoubleClick={(event) => event.stopPropagation()}
                        >
                          <ChevronDown {...icon("md")} aria-hidden="true" />
                        </button>
                      )}
                    </h2>
                  ))}
                <ul className="rx-rows">{rows}</ul>
              </Fragment>,
            );
          });
          space("space-foot");
          return out;
        })()}

        {addRow}

        {inList && REMINDER_DETAIL_WRITES && !searching && isICloud(selection.guid) && (
          namingSection === "new" ? (
            <input
              className="field rx-section-name"
              autoFocus
              placeholder={t("reminders.sectionName")}
              aria-label={t("reminders.newSectionName")}
              onBlur={(e) => {
                setNamingSection(null);
                void createSection(e.target.value);
              }}
              onKeyDown={(e) => {
                if (composing(e)) return;
                if (e.key === "Enter") e.currentTarget.blur();
                if (e.key === "Escape") {
                  e.currentTarget.value = "";
                  e.currentTarget.blur();
                }
              }}
            />
          ) : (
            <button className="link rx-add-section" onClick={() => setNamingSection("new")}>
              {t("reminders.addSection")}
            </button>
          )
        )}

        {itemsIn > 0 && items.length === 0 && !error && lists.length > 0 && (
          <EmptyState
            className="rx-empty"
            title={searching ? t("empty.noResults") : smartKind === "completed" && !inList ? t("reminders.noCompleted") : t("reminders.noReminders")}
          >
            {!searching && inList ? (showDone ? t("reminders.nothingInList") : t("reminders.allDoneHere")) : null}
          </EmptyState>
        )}
      </section>
      {rowMenu && (
        <RowMenu
          at={rowMenu.at}
          onClose={() => setRowMenu(null)}
          entries={(() => {
            const r = rowMenu.reminder;
            return [
              { label: t("reminders.showInfo"), run: () => setOpenGuid(r.guid) },
              { label: r.flagged ? t("reminders.unflag") : t("reminders.flag"), run: () => void flag(r) },
              { label: r.completedAt ? t("reminders.markNotCompleted") : t("reminders.markCompleted"), run: () => void toggle(r) },
              null,
              ...(r.parentGuid
                ? [{ label: t("reminders.outdent"), run: () => void outdent(r) }]
                : items.some((x) => x.parentGuid === r.guid)
                  ? []
                  : [{ label: t("reminders.indent"), run: () => void indent(r) }]),
              // Only where there is somewhere else to go: an empty submenu is a dead end.
              ...(lists.some((l) => l.guid !== r.listGuid && sameAccount(l.guid, r.listGuid))
                ? [{
                    label: t("reminders.moveToList"),
                    submenu: lists
                      .filter((l) => l.guid !== r.listGuid && sameAccount(l.guid, r.listGuid))
                      .map((l) => ({ label: l.title, run: () => void moveToList(r, l.guid) })),
                  }]
                : []),
              ...(REMINDER_DETAIL_WRITES && inList && listSections.length > 0 && isICloud(r.listGuid)
                ? [{
                    label: t("reminders.moveToSection"),
                    submenu: [
                      ...(sectionOf(r) ? [{ label: t("reminders.none"), run: () => void moveToSection(r, null) }] : []),
                      ...listSections
                        .filter((x) => x.guid !== sectionOf(r) && !x.guid.startsWith(STAND_IN))
                        .map((x) => ({ label: x.title, run: () => void moveToSection(r, x.guid) })),
                    ],
                  }]
                : []),
              null,
              { label: t("reminders.delete"), danger: true, run: () => void askRemove(r) },
            ];
          })()}
        />
      )}
      {sectionMenu && (() => {
        const at = listSections.findIndex((x) => x.guid === sectionMenu.guid);
        const section = listSections[at];
        if (!section) return null;
        return (
          <RowMenu
            at={sectionMenu.at}
            onClose={() => setSectionMenu(null)}
            entries={[
              { label: t("reminders.renameSectionMenu"), run: () => setNamingSection(section.guid) },
              ...(at > 0 ? [{ label: t("reminders.moveSectionUp"), run: () => void moveSection(section.guid, -1) }] : []),
              ...(at < listSections.length - 1 ? [{ label: t("reminders.moveSectionDown"), run: () => void moveSection(section.guid, 1) }] : []),
              null,
              { label: t("reminders.deleteSection"), danger: true, run: () => void deleteSection(section) },
            ]}
          />
        );
      })()}
      {smartMenu && (
        <RowMenu
          at={smartMenu.at}
          onClose={() => setSmartMenu(null)}
          entries={[
            { label: t("reminders.listDetails"), run: () => setSmartEdit({ list: smartMenu.list }) },
            null,
            {
              label: t("reminders.deleteList"),
              danger: true,
              run: () => {
                const smart = smartMenu.list;
                void confirm({
                  title: t("reminders.deleteTitle", { title: smart.title ?? t("reminders.smartList") }),
                  body: t("reminders.smartRules.deleteBody"),
                  action: t("reminders.delete"),
                  danger: true,
                  symbol: "trash",
                }).then((sure) => {
                  if (sure) void deleteSmartList(smart);
                });
              },
            },
          ]}
        />
      )}
      {smartEdit && (
        <SmartListSheet
          list={smartEdit.list}
          lists={lists.filter((l) => isICloud(l.guid))}
          tags={tags}
          onClose={() => setSmartEdit(null)}
          onSave={(title, rules, colour) => saveSmartList(smartEdit.list, title, rules, colour)}
        />
      )}
      {listMenu && (
        <RowMenu
          at={listMenu.at}
          onClose={() => setListMenu(null)}
          entries={[
            { label: t("reminders.listDetails"), run: () => setInfoFor(listMenu.list) },
            { label: t("reminders.renameList"), run: () => setRenaming(listMenu.list.guid) },
            {
              label: t("reminders.sort.sortBy"),
              submenu: sortEntries(words, listMenu.list, (sorting) => void sortList(listMenu.list, sorting)),
            },
            // Another account's list may be a calendar of events too: it is deleted on its own
            // server, never from here.
            ...(isICloud(listMenu.list.guid) ? [null, {
              label: t("reminders.deleteList"),
              danger: true,
              run: () => {
                const list = listMenu.list;
                // Deleting a list takes its reminders, so ask before doing it.
                void confirm({
                  title: t("reminders.deleteTitle", { title: list.title }),
                  body: t("ui.everyReminderInItIsDeletedTooOnAllYourDevices"),
                  action: t("reminders.delete"),
                  danger: true,
                  symbol: "trash",
                }).then((sure) => {
                  if (sure) void listWrite(() => api.reminderListDelete(list.guid));
                });
              },
            }] : []),
          ]}
        />
      )}
      {confirmSheet}
      {infoFor && (
        <ListInfo
          list={infoFor}
          onClose={() => setInfoFor(null)}
          onDone={(title, colour, emblem) => {
            const list = infoFor;
            setInfoFor(null);
            // Shown at once; Apple's answer confirms or puts it back.
            setLists((ls) => ls.map((l) => (l.guid === list.guid
              ? {
                  ...l,
                  title: title || l.title,
                  colour: colour ? LIST_COLOURS.find((c) => c.key === colour)!.hex : l.colour,
                  emblem: emblem === undefined ? l.emblem : emblem,
                }
              : l)));
            void listWrite(async () => {
              if (title && title !== list.title) await api.reminderListRename(list.guid, title);
              // iCloud keeps one of its twelve by name; another account's server, the colour.
              if (colour) await api.reminderListColour(list.guid, isICloud(list.guid) ? colour : LIST_COLOURS.find((c) => c.key === colour)!.hex);
              if (emblem !== undefined) await api.reminderListEmblem(list.guid, emblem);
            });
          }}
        />
      )}
    </div>
  );
}

/** The actions a row takes, kept in one ref the list fills on every draw: the row reads them
 *  when it acts, so handing them down never changes a row's props. */
type RowActions = {
  toggle: (r: Reminder) => void;
  /** The keys from a row to the one above or below, or the first or last (Home, End). */
  step: (guid: string, key: "ArrowUp" | "ArrowDown" | "Home" | "End") => void;
  /** From a row's title to the title above or below, the caret where it was; false at an end. */
  stepTitle: (guid: string, down: boolean, caret: number) => boolean;
  askRemove: (r: Reminder) => Promise<void>;
  rename: (r: Reminder, title: string) => Promise<unknown>;
  indent: (r: Reminder) => Promise<unknown>;
  outdent: (r: Reminder) => Promise<unknown>;
  flag: (r: Reminder) => Promise<unknown>;
  setNotes: (r: Reminder, notes: string) => Promise<unknown> | undefined;
  setUrl: (r: Reminder, url: string | null) => Promise<unknown>;
  setDue: (r: Reminder, day: string, time: string | null) => Promise<unknown>;
  setEarly: (r: Reminder, alert: [number, number] | null) => Promise<unknown>;
  setRepeat: (r: Reminder, repeat: { frequency: number; interval: number } | null, endAt: number | null, days?: number[]) => Promise<unknown>;
  tagAdd: (r: Reminder, name: string) => Promise<unknown>;
  tagRemove: (r: Reminder, name: string) => Promise<unknown>;
  setPriority: (r: Reminder, priority: number) => Promise<unknown>;
  moveToList: (r: Reminder, listGuid: string) => Promise<unknown>;
  moveToSection: (r: Reminder, section: string | null) => Promise<unknown>;
  openTag: (name: string) => void;
  setOpenGuid: (guid: string | null) => void;
  openMenu: (r: Reminder, at: { x: number; y: number; alignRight: boolean }) => void;
  reorder: (guid: string, before: string) => Promise<unknown>;
  /** Fold a reminder's subtasks away under it, or open them again. */
  foldSubtasks: (guid: string) => void;
  /** Return on a reminder's title: begin the next one, below it. */
  next: (r: Reminder) => void;
  /** The reminder being dragged now, read at the moment it is asked. */
  dragging: () => string | null;
  startDrag: (guid: string) => void;
  endDrag: () => void;
  /** Mark the row a drop would land before, and only that one. */
  markDrop: (row: HTMLElement) => void;
};

/** Marks with Urgent read from Apple laid in: a row that had none gains them; the map is
 *  replaced only when a row's Urgent changes, so nothing else is drawn again. */
function withUrgent(was: Map<string, ReminderMarks>, read: UrgentRead[]): Map<string, ReminderMarks> {
  let next: Map<string, ReminderMarks> | null = null;
  for (const { guid, urgent } of read) {
    const at = was.get(guid);
    if ((at?.urgent ?? false) === urgent) continue;
    next ??= new Map(was);
    next.set(guid, { ...(at ?? { guid, daysOfWeek: [], urgent: false, location: null, messaging: null, url: null }), urgent });
  }
  return next ?? was;
}

const NO_TAGS: string[] = [];
const NO_LISTS: ReminderList[] = [];
const NO_SECTIONS: ReminderSection[] = [];

/** The kinds of line in the list (lib/windowed): a row of one, two or three lines, a heading. */
const LINE = { row: 0, twoLines: 1, threeLines: 2, heading: 3, listHeading: 4 } as const;
/** Each kind's height as the CSS draws it at the usual text size, until one is measured. */
const LINE_HEIGHTS = [37, 55, 72, 44, 51];

type ReminderRowProps = {
  reminder: Reminder;
  /** Its line in the list (lib/windowed), and where it is in its section, of how many: the rows
   *  not drawn still count for a screen reader. */
  line: number;
  place: number;
  of: number;
  depth: number;
  /** Under a heading that already says the day, so the row says only the time. */
  dated: boolean;
  /** What its due label is said against, moving only when the label or its red can change:
   *  the local midnight that began today (ms; 0 with no due date), and whether it is past due. */
  today: number;
  pastDue: boolean;
  isOpen: boolean;
  marks: ReminderMarks | undefined;
  tags: string[];
  /** Every tag on the account, most used first: what the open row's tag field suggests. */
  knownTags: string[];
  home: ReminderList | undefined;
  showListName: boolean;
  justMoved: string | null;
  waiting: boolean;
  leaving: boolean;
  settling: boolean;
  isDragging: boolean;
  canReorder: boolean;
  inList: boolean;
  act: React.MutableRefObject<RowActions>;
  focusedRef: React.RefObject<Element | null>;
  detailOf: ReminderDetail | null;
  moreOf: ReminderMore | null;
  lists: ReminderList[];
  sections: ReminderSection[];
  section: string | null;
  subtasks: number;
  /** How many subtasks it has in view, and whether they are folded away under it. */
  kids: number;
  kidsHidden: boolean;
};

/**
 * New Reminder at the foot of the view, keeping what is being typed to itself. Kept in the
 * screen, each key drew the whole screen again: every section worked out anew and every row's
 * props compared, ten thousand of them in a big list (desktop audit H7). Here a key draws this
 * field and its preview, and the list is drawn when a reminder is added.
 */
/**
 * A section's own field at its foot, as the Mac has one: a line of the list (lib/windowed), so
 * its height counts where the list is scrolled. Return shows the reminder at once and empties the
 * field for the next; a refusal puts the words back if nothing new was typed meanwhile.
 */
function SectionAdd({ drafts, place, line, name, onAdd, onTyping }: {
  drafts: Map<string, string>;
  place: string;
  line: number;
  name: string;
  onAdd: (title: string) => Promise<boolean>;
  onTyping: (typing: boolean) => void;
}) {
  const { t } = useI18n();
  const [draft, setDraft] = useDraft(drafts, place);
  return (
    <li className="rx-row rx-section-add" data-line={line}>
      <form
        className="rx-add"
        onSubmit={(e) => {
          e.preventDefault();
          const typed = draft.trim();
          if (!typed) return;
          setDraft("");
          void onAdd(typed).then((made) => {
            if (!made) setDraft((now) => (now === "" ? typed : now));
          });
        }}
      >
        <span className="rx-tick ghost" aria-hidden="true">
          <Glyph name="plus" />
        </span>
        <input
          value={draft}
          onChange={(e) => {
            setDraft(e.target.value);
            onTyping(e.target.value !== "");
          }}
          onBlur={() => onTyping(draft !== "")}
          placeholder={t("reminders.newReminder")}
          aria-label={t("reminders.newInSection", { name })}
        />
      </form>
    </li>
  );
}
const plainWords = (text: string) => text.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLocaleLowerCase().trim();

/**
 * What is typed in a New Reminder field, kept with its own list: half a reminder for Groceries is
 * still there on coming back to Groceries, and never in the field of the list gone to. One turned
 * down after its field went is put back the same way.
 */
function useDraft(drafts: Map<string, string>, place: string) {
  const [draft, set] = useState(() => drafts.get(place) ?? "");
  const setDraft = useCallback((next: string | ((was: string) => string)) => {
    const now = typeof next === "string" ? next : next(drafts.get(place) ?? "");
    if (now) drafts.set(place, now);
    else drafts.delete(place);
    set(now);
  }, [drafts, place]);
  return [draft, setDraft] as const;
}

const AddReminder = memo(function AddReminder({
  drafts, place, onAdd, label, lists, target, onChooseList, onRevive,
}: {
  drafts: Map<string, string>;
  place: string;
  onAdd: (typed: string, said: QuickReminder | null) => Promise<boolean>;
  /** A completed reminder of the list, chosen from the suggestions: open again, not a copy. */
  onRevive?: (r: Reminder) => void;
  label: string;
  /** The lists to choose from, when where it lands is a choice; otherwise null. */
  lists: ReminderList[] | null;
  target: string;
  onChooseList: (guid: string) => void;
}) {
  const words = useI18n();
  const { t } = words;
  // What the typed date is read against: "Tomorrow" says tomorrow after midnight too.
  const clock = useClock();
  const [draft, setDraft] = useDraft(drafts, place);
  /** The line is added exactly as typed, its dates and marks left in the title (the preview's
   *  Add as Typed). Cleared once the line changes or is added. */
  const [literal, setLiteral] = useState(false);
  const quick = useMemo<QuickReminder | null>(() => {
    if (literal || !draft.trim()) return null;
    const q = parseReminder(draft);
    return understood(q) ? q : null;
  }, [draft, literal]);
  const options = useMemo(() => lists?.map((l) => ({ value: l.guid, label: l.title })) ?? [], [lists]);
  // What this list has already had done, offered while a new one is typed — as the phone
  // suggests last week's shopping. Read once a line is begun, again for another list.
  const [done, setDone] = useState<{ list: string; items: Reminder[] } | null>(null);
  const suggestId = useId();
  const [picked, setPicked] = useState(0);
  const [closed, setClosed] = useState(false);
  useEffect(() => {
    if (!onRevive || !draft.trim() || done?.list === target) return;
    let live = true;
    api.remindersIn(target, true).then(
      (all) => {
        if (!live || !Array.isArray(all)) return;
        const items = all.filter((r) => r.completedAt).sort((a, b) => (b.completedAt ?? 0) - (a.completedAt ?? 0));
        setDone({ list: target, items });
      },
      () => {},
    );
    return () => {
      live = false;
    };
  }, [draft, target, onRevive, done?.list]);
  const suggestions = useMemo(() => {
    const typed = plainWords(draft);
    if (!typed || closed || !done || done.list !== target) return [];
    const seen = new Set<string>();
    const starts: Reminder[] = [];
    const inside: Reminder[] = [];
    for (const r of done.items) {
      const title = plainWords(r.title);
      if (!title || seen.has(title) || !title.includes(typed)) continue;
      seen.add(title);
      (title.startsWith(typed) ? starts : inside).push(r);
    }
    return [...starts, ...inside].slice(0, 6);
  }, [draft, done, target, closed]);
  const revive = (r: Reminder) => {
    setDraft("");
    setLiteral(false);
    setPicked(0);
    setDone((current) => current && ({ ...current, items: current.items.filter((item) => item.guid !== r.guid) }));
    onRevive?.(r);
  };
  return (
    <form
      className="rx-add"
      onSubmit={(e) => {
        e.preventDefault();
        const typed = draft.trim();
        if (!typed) return;
        // What the line said beyond its title, as the preview showed it.
        const said = quick;
        setLiteral(false);
        // The field is ready for the next the moment Return is pressed; a line that could not
        // be added comes back, unless something new was typed meanwhile.
        setDraft("");
        void onAdd(typed, said).then((added) => {
          if (!added) setDraft((d) => d || typed);
        });
      }}
    >
      <span className="rx-tick ghost" aria-hidden="true">
        <Glyph name="plus" />
      </span>
      <input
        value={draft}
        onChange={(e) => {
          setDraft(e.target.value);
          setLiteral(false);
          setPicked(0);
          setClosed(false);
        }}
        onKeyDown={(e) => {
          if (!suggestions.length) return;
          if (e.key === "ArrowDown") {
            e.preventDefault();
            setPicked((i) => Math.min(suggestions.length - 1, i + 1));
          } else if (e.key === "ArrowUp") {
            e.preventDefault();
            setPicked((i) => Math.max(0, i - 1));
          } else if (e.key === "Tab" && !e.shiftKey) {
            e.preventDefault();
            revive(suggestions[picked] ?? suggestions[0]);
          } else if (e.key === "Escape") {
            setClosed(true);
          }
        }}
        placeholder={t("reminders.newReminder")}
        aria-label={label}
        // A combobox, as the tag field's: the suggestion the arrows are on is the one read out.
        role="combobox"
        aria-autocomplete="list"
        aria-expanded={suggestions.length > 0}
        aria-controls={suggestions.length > 0 ? suggestId : undefined}
        aria-activedescendant={suggestions[picked] ? `${suggestId}-${picked}` : undefined}
      />
      {suggestions.length > 0 && (
        <div className="rx-suggest">
          <span className="rx-suggest-head" aria-hidden="true">{t("reminders.suggestDone")}</span>
          <ul id={suggestId} role="listbox" aria-label={t("reminders.suggestDone")}>
            {suggestions.map((r, i) => (
              <li
                key={r.guid}
                id={`${suggestId}-${i}`}
                role="option"
                aria-selected={i === picked}
                className={`rx-suggest-item${i === picked ? " is-picked" : ""}`}
                onMouseEnter={() => setPicked(i)}
                // Taken on press, before the field loses its focus; only the main button picks.
                onMouseDown={(e) => {
                  e.preventDefault();
                  if (e.button === 0) revive(r);
                }}
              >
                <span className="rx-suggest-tick" aria-hidden="true">✓</span>
                <span className="rx-suggest-title">{r.title}</span>
              </li>
            ))}
          </ul>
        </div>
      )}
      {/* From a built-in view, where it lands is a real choice, so it is shown — but only
          once something is being typed, not as a permanent control on the screen. */}
      {lists && draft.trim() && (
        <Picker
          className="rx-add-target"
          label={t("reminders.listToAddTo")}
          value={target}
          onChange={onChooseList}
          options={options}
        />
      )}
      {quick && (
        <div className="rx-add-understood" role="status">
          <span className="rx-add-reading">
            {[
              quick.dueAt !== null && dueLabel(words, quick.dueAt, false, quick.allDay, dayOf(clock), quick.dueAt * 1000 <= clock).text,
              quick.repeat && repeatWords(words, quick.repeat),
              quick.priority === 1 ? t("reminders.priority.highAria") : quick.priority === 5 ? t("reminders.priority.mediumAria") : quick.priority === 9 ? t("reminders.priority.lowAria") : null,
            ]
              .filter(Boolean)
              .join(" · ")}
          </span>
          <button type="button" className="rx-add-literal" onClick={() => setLiteral(true)}>
            {t("reminders.addAsTyped")}
          </button>
        </div>
      )}
    </form>
  );
});

/**
 * One reminder's row, drawn again only when something it shows changes. Inline, every row of
 * up to a thousand was rebuilt on each key typed into New Reminder or the search, each tick and
 * each row the pointer crossed while dragging.
 */
const ReminderRow = memo(function ReminderRow({
  reminder, line, place, of, depth, dated, today, pastDue, isOpen, marks: rowMarks, tags: rowTags, knownTags, home, showListName, justMoved, waiting,
  leaving, settling, isDragging, canReorder, inList, act, focusedRef, detailOf, moreOf, lists, sections, section, subtasks,
  kids, kidsHidden,
}: ReminderRowProps) {
  // Its times in the clock chosen, or this computer's, redrawn when that changes (hourCycle.ts).
  const words = useI18n();
  const { t } = words;
  const due = reminder.dueAt === null ? null : dueLabel(words, reminder.dueAt, dated, reminder.allDay, today, pastDue);
  const repeat = repeatLabel(words, reminder);
  const mark = priorityMark(reminder.priority);
  // Kept in another zone, the phone adds that zone's clock: "8:30 PM (11:00 AM GMT-4)".
  const elsewhere =
    due && reminder.dueAt !== null && !reminder.allDay && reminder.timezone && reminder.timezone !== LOCAL_ZONE
      ? zonedClock(words, reminder.timezone, reminder.dueAt)
      : null;
  const chips = rowMarks && (rowMarks.location || rowMarks.messaging || rowMarks.url) ? rowMarks : null;
  // The title field is the reminder's for its life, and takes a new title from a sync only
  // while nobody is in it. Keyed on the title, a phone's edit landing while this one was being
  // typed made a new field under the cursor and the words typed were gone (desktop audit M3).
  const titleRef = useRef<HTMLInputElement | null>(null);
  /** The title the field was last given, to tell typing from a field only visited. */
  const titleShown = useRef(reminder.title);
  useEffect(() => {
    const field = titleRef.current;
    if (!field || document.activeElement === field) return;
    field.value = reminder.title;
    titleShown.current = reminder.title;
  }, [reminder.title]);
  return (
    <li
      className={`rx-row${reminder.completedAt ? " is-done" : ""}${leaving ? " is-leaving" : ""}${
        depth > 0 ? " is-subtask" : ""
      }${isOpen ? " is-open" : ""}${isDragging ? " is-dragging" : ""}`}
      // Drag to reorder, in a list, as Reminders does — open ones among themselves.
      draggable={canReorder && depth === 0 && !reminder.completedAt}
      onDragStart={(e) => {
        if (!canReorder) return;
        e.dataTransfer.effectAllowed = "move";
        e.dataTransfer.setData("text/plain", reminder.guid);
        // Its name under the pointer, not the whole row (lib/dragPicture).
        carryLabel(e, reminder.title);
        act.current.startDrag(reminder.guid);
      }}
      onDragEnd={() => act.current.endDrag()}
      // The row itself takes the keyboard, as on icloud.com and the Mac: arrows go
      // from row to row, Space ticks it, Return edits its title, Delete deletes it
      // once confirmed — a reminder deleted here cannot be brought back.
      tabIndex={-1}
      data-guid={reminder.guid}
      data-line={line}
      aria-posinset={place}
      aria-setsize={of}
      // The list's colour for everything on the row drawn in it: the circle, the
      // priority marks.
      style={{ "--tick": colourOf(home) } as React.CSSProperties}
      onKeyDown={(e) => {
        if (e.target !== e.currentTarget) return;
        if (e.key === "ArrowDown" || e.key === "ArrowUp" || e.key === "Home" || e.key === "End") {
          e.preventDefault();
          act.current.step(reminder.guid, e.key);
        } else if (e.key === " ") {
          e.preventDefault();
          act.current.toggle(reminder);
        } else if (e.key === "Enter") {
          e.preventDefault();
          const title = e.currentTarget.querySelector<HTMLInputElement>(".rx-title");
          title?.focus();
          title?.select();
        } else if (e.key === "Delete" || e.key === "Backspace") {
          e.preventDefault();
          void act.current.askRemove(reminder);
        }
      }}
      // Right-click, as on the Mac: what can be done to this reminder, in one menu.
      onMouseDownCapture={() => {
        // What had focus before this press: the press itself focuses a title it
        // lands on, which is not the same as someone already typing in it.
        focusedRef.current = document.activeElement;
      }}
      onContextMenu={(e) => {
        // Text being edited keeps its own menu; anywhere else on the row, the
        // reminder's — its title included, until someone is typing in it.
        const field = (e.target as HTMLElement).closest("input, textarea, [contenteditable=true]");
        if (field && field === focusedRef.current) return;
        (document.activeElement as HTMLElement | null)?.blur?.();
        e.preventDefault();
        act.current.openMenu(reminder, { x: e.clientX, y: e.clientY, alignRight: false });
      }}
      onDragOver={(e) => {
        const dragging = act.current.dragging();
        if (!dragging || dragging === reminder.guid || depth > 0 || reminder.completedAt) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = "move";
        // Marked on the row itself, not in state: a state change here drew the whole list
        // again each time the pointer crossed into another row.
        act.current.markDrop(e.currentTarget);
      }}
      onDrop={(e) => {
        e.preventDefault();
        const moving = act.current.dragging();
        act.current.endDrag();
        if (moving && moving !== reminder.guid) void act.current.reorder(moving, reminder.guid);
      }}
    >
      <button
        className="rx-tick"
        role="checkbox"
        aria-checked={Boolean(reminder.completedAt) || settling}
        aria-label={reminder.title}
        style={{ "--tick": colourOf(home) } as React.CSSProperties}
        // The fill fades in on the press itself, and only then (kept as state, it came
        // in again every time Reminders came back into view): opacity alone, on a
        // twenty-pixel circle, drawn by the page (lib/fade) — never the compositor.
        onClick={(e) => {
          const fill = e.currentTarget.querySelector<HTMLElement>(".rx-tick-fill");
          const filling = !reminder.completedAt;
          act.current.toggle(reminder);
          if (filling) requestAnimationFrame(() => fadeIn(fill, { from: 0.25, duration: 140 }));
        }}
      >
        <span className="rx-tick-fill" aria-hidden="true" />
      </button>

      <div className="rx-text">
        <div className="rx-title-row">
          {mark && (
            <span
              className="rx-priority"
              role="img"
              aria-label={t(
                reminder.priority === 1 ? "reminders.priority.highAria"
                : reminder.priority === 5 ? "reminders.priority.mediumAria"
                : "reminders.priority.lowAria",
              )}
            >
              {mark}
            </span>
          )}
          <input
            className="rx-title"
            dir="auto"
            ref={titleRef}
            defaultValue={reminder.title}
            aria-label={t("reminders.renameItem", { title: reminder.title })}
            onBlur={(e) => {
              const typed = e.target.value;
              // Visited, nothing typed: it shows the title as it is now, which a sync may have
              // changed meanwhile, rather than send the old one back over it.
              if (typed === titleShown.current) {
                e.target.value = reminder.title;
                titleShown.current = reminder.title;
                return;
              }
              titleShown.current = typed;
              void act.current.rename(reminder, typed);
            }}
            onKeyDown={(e) => {
              if (composing(e)) return;
              // As in Reminders on a Mac: Return finishes it and starts the next,
              // Tab tucks it under the one above, Shift-Tab brings it back out.
              if (e.key === "Enter") {
                e.preventDefault();
                e.currentTarget.blur();
                act.current.next(reminder);
              } else if (e.key === "Escape") {
                // Back to the row, which then takes the arrows and Space.
                e.currentTarget.value = reminder.title;
                e.currentTarget.closest<HTMLElement>(".rx-row")?.focus();
              } else if (inList && (e.key === "Tab" || ((e.ctrlKey || e.metaKey) && (e.key === "]" || e.key === "[")))) {
                // Tab and Shift-Tab, or Command-] and Command-[ as the Mac's menu has them.
                e.preventDefault();
                const typed = e.currentTarget.value;
                const out = e.key === "[" || (e.key === "Tab" && e.shiftKey);
                const caret = e.currentTarget.selectionStart ?? typed.length;
                const renamed = act.current.rename(reminder, typed);
                const moved = out ? (reminder.parentGuid ? act.current.outdent(reminder) : null) : (reminder.parentGuid ? null : act.current.indent(reminder));
                // The cursor stays in the title, as on the Mac: the rename redraws the field (and
                // the move the row), which had dropped it.
                const refocus = () => {
                  const active = document.activeElement;
                  if (active && active !== document.body && !active.closest(".rx-row")) return;
                  const field = document.querySelector<HTMLInputElement>(`.rx-row[data-guid="${CSS.escape(reminder.guid)}"] .rx-title`);
                  if (!field || field === active) return;
                  field.focus();
                  field.setSelectionRange(caret, caret);
                };
                window.setTimeout(refocus, 0);
                void Promise.all([renamed, moved]).then(refocus, refocus);
              } else if ((e.key === "ArrowUp" || e.key === "ArrowDown") && !e.shiftKey && !e.altKey) {
                // Up and Down walk the list, keeping where the caret was.
                if (act.current.stepTitle(reminder.guid, e.key === "ArrowDown", e.currentTarget.selectionStart ?? 0)) e.preventDefault();
              }
            }}
          />
        </div>
        {reminder.notes && !isOpen && (
          <span className="rx-notes" dir="auto">{reminder.notes}</span>
        )}
        <Waiting shown={waiting} />
        {(due || repeat || justMoved || (showListName && home) || rowTags.length > 0 || rowMarks?.urgent) && (
          <span className="rx-meta">
            {justMoved ? (
              <span className="rx-moved" role="status">
                {t("reminders.movedTo", { list: justMoved })}
              </span>
            ) : (
              <>
                {showListName && (
                  <span className="rx-from">{home?.title ?? "Reminders"}</span>
                )}
                {due && (
                  <span className={`rx-due${due.overdue ? " overdue" : ""}`}>
                    {elsewhere ? `${due.text} (${elsewhere})` : due.text}
                  </span>
                )}
                {repeat && (
                  <span className="rx-repeat" title={repeat}>
                    <span aria-hidden="true">↻</span> {repeatWord(words, reminder, rowMarks?.daysOfWeek)}
                    <span className="visually-hidden">{repeat}</span>
                  </span>
                )}
                {rowMarks?.urgent && (
                  <span className="rx-urgent" role="img" aria-label={t("ui.urgent")} title={t("ui.urgent")}>
                    <AlarmClock {...icon("sm")} aria-hidden="true" />
                  </span>
                )}
                {rowTags.map((name) => (
                  <button
                    key={name}
                    type="button"
                    className="rx-tag"
                    tabIndex={-1}
                    aria-label={t("reminders.showTagged", { tag: name })}
                    onClick={() => act.current.openTag(name)}
                  >
                    #{name}
                  </button>
                ))}
              </>
            )}
          </span>
        )}
        {chips && !justMoved && (
          <span className="rx-chips">
            {chips.location && (
              <span className="rx-chip">
                <MapPin {...icon("sm")} aria-hidden="true" className="rx-chip-place" />
                {chips.location.proximity && <b>{chips.location.proximity === "arriving" ? t("reminders.arrivingColon") : t("reminders.leavingColon")}</b>}
                {chips.location.title ?? "A place"}
              </span>
            )}
            {chips.messaging && (
              <span className="rx-chip">
                <MessageCircle {...icon("sm")} aria-hidden="true" />
                <b>{t("reminders.messaging")}</b>
                {chips.messaging}
              </span>
            )}
            {chips.url && outsideHref(chips.url) && (
              <a className="rx-chip rx-chip-link" href={outsideHref(chips.url)!} target="_blank" rel="noreferrer" tabIndex={-1} title={chips.url}>
                <Link2 {...icon("sm")} aria-hidden="true" />
                {hostOf(chips.url)}
              </a>
            )}
          </span>
        )}

        {isOpen && (
          <ReminderInfo guid={reminder.guid} label={t("reminders.infoFor", { title: reminder.title })}>
            <div className="rx-detail-head">
              {/* The title, edited here too: Return or leaving the field saves it. */}
              <PopTitle reminder={reminder} onRename={(typed) => void act.current.rename(reminder, typed)} />
            </div>
            <PopNotes key={`n${reminder.guid}`} reminder={reminder} onSave={(notes) => void act.current.setNotes(reminder, notes)} />
            {isICloud(reminder.listGuid) && (
              <UrlField
                reminder={reminder}
                url={detailOf?.guid === reminder.guid ? detailOf.url : null}
                onSave={(url) => void act.current.setUrl(reminder, url)}
              />
            )}
            <div className="rx-detail-rule" aria-hidden="true" />
            <DueField reminder={reminder} onChange={(day, time) => void act.current.setDue(reminder, day, time)} />
            {moreOf?.guid === reminder.guid && <ZoneAndUrgent reminder={reminder} more={moreOf} />}
            {isICloud(reminder.listGuid) && (
              <>
                <EarlyField
                  reminder={reminder}
                  alerts={detailOf?.guid === reminder.guid ? detailOf.earlyAlerts : []}
                  onChange={(alert) => void act.current.setEarly(reminder, alert)}
                />
                <RepeatField
                  reminder={reminder}
                  rule={moreOf?.guid === reminder.guid ? moreOf.repeat : null}
                  onChange={(repeat, endAt, days) => void act.current.setRepeat(reminder, repeat, endAt, days)}
                />
                <div className="rx-detail-rule" aria-hidden="true" />
                <TagsField
                  reminder={reminder}
                  tags={rowTags}
                  known={knownTags}
                  onOpen={(name) => act.current.openTag(name)}
                  onAdd={(name) => void act.current.tagAdd(reminder, name)}
                  onRemove={(name) => void act.current.tagRemove(reminder, name)}
                />
              </>
            )}
            {!isICloud(reminder.listGuid) && <div className="rx-detail-rule" aria-hidden="true" />}
            <div className="rx-field">
              <span>{t("reminders.subtasks")}</span>
              <span className="rx-value">{subtasks}</span>
            </div>
            <div className="rx-field">
              <span>{t("reminders.flag")}</span>
              <label className="rx-switch">
                <input
                  type="checkbox"
                  role="switch"
                  aria-label={t("reminders.flagFor", { title: reminder.title })}
                  checked={reminder.flagged}
                  onChange={() => void act.current.flag(reminder)}
                />
                <span className="switch" aria-hidden="true" />
              </label>
            </div>
            <div className="rx-field">
              <span>{t("reminders.priorityLabel")}</span>
              <Picker
                label={t("reminders.priorityFor", { title: reminder.title })}
                value={String(reminder.priority)}
                onChange={(v) => void act.current.setPriority(reminder, Number(v))}
                options={PRIORITIES.map((p) => ({
                  value: String(p.value),
                  label: t(p.label),
                }))}
              />
            </div>
            {moreOf?.guid === reminder.guid && <PlacesAndPeople more={moreOf} />}
            {detailOf?.guid === reminder.guid && detailOf.images.length > 0 && (
              <div className="rx-images" role="list" aria-label={t("ui.pictures")}>
                {detailOf.images.map((id) => (
                  <img
                    key={id}
                    role="listitem"
                    className="rx-image"
                    src={reminderImageSrc(id)}
                    alt={t("reminders.attachedPicture")}
                    loading="lazy"
                    decoding="async"
                    draggable={false}
                  />
                ))}
              </div>
            )}
            {(detailOf?.guid === reminder.guid ? detailOf.otherAttachments - detailOf.images.length : 0) > 0 && (
              <div className="rx-field">
                <span>{t("reminders.attachments")}</span>
                <span className="rx-value">
                  {detailOf!.otherAttachments - detailOf!.images.length === 1
                    ? "1 file"
                    : `${detailOf!.otherAttachments - detailOf!.images.length} files`}
                </span>
              </div>
            )}
            <div className="rx-detail-rule" aria-hidden="true" />
            <div className="rx-field">
              <span>{t("reminders.list")}</span>
              <Picker
                label={t("reminders.listFor", { title: reminder.title })}
                value={reminder.listGuid}
                onChange={(guid) => void act.current.moveToList(reminder, guid)}
                options={lists.filter((l) => sameAccount(l.guid, reminder.listGuid)).map((l) => ({ value: l.guid, label: l.title }))}
              />
            </div>
            {inList && sections.length > 0 && (
              <div className="rx-field">
                <span>{t("reminders.section")}</span>
                {REMINDER_DETAIL_WRITES ? (
                  <Picker
                    label={t("reminders.sectionFor", { title: reminder.title })}
                    value={section ?? ""}
                    onChange={(guid) => void act.current.moveToSection(reminder, guid || null)}
                    options={[
                      { value: "", label: t("reminders.none") },
                      ...sections.map((x) => ({ value: x.guid, label: x.title })),
                    ]}
                  />
                ) : (
                  <span className="rx-value">
                    {sections.find((x) => x.guid === section)?.title ?? t("reminders.none")}
                  </span>
                )}
              </div>
            )}
            <div className="rx-detail-actions">
              {depth > 0 ? (
                <button
                  className="link"
                  onClick={() => void act.current.outdent(reminder)}
                >
                  {t("reminders.moveOutOfSubtasks")}
                </button>
              ) : subtasks > 0 ? null : (
                <button
                  className="link"
                  onClick={() => void act.current.indent(reminder)}
                >
                  {t("reminders.makeSubtask")}
                </button>
              )}
              <button
                className="link danger"
                aria-label={t("reminders.deleteItem", { title: reminder.title })}
                onClick={() => void act.current.askRemove(reminder)}
              >
                {t("reminders.delete")}
              </button>
            </div>
          </ReminderInfo>
        )}
      </div>

      <span className="rx-trailing">
        {/* A reminder with subtasks shows they are there, and folds them away under it. */}
        {kids > 0 && (
          <button
            className={`icon-button small rx-kids${kidsHidden ? "" : " is-open"}`}
            aria-expanded={!kidsHidden}
            aria-label={t(`reminders.${kidsHidden ? "show" : "hide"}Subtasks${kids === 1 ? "One" : "Many"}`, { count: kids, title: reminder.title })}
            title={kidsHidden ? `${kids === 1 ? "1 subtask" : `${kids} subtasks`}` : undefined}
            onClick={() => act.current.foldSubtasks(reminder.guid)}
          >
            {kidsHidden && <span className="rx-kids-count">{kids}</span>}
            <ChevronRight {...icon("sm")} aria-hidden="true" />
          </button>
        )}
        <button
          className="icon-button small rx-icon-button rx-info-button"
          aria-label={
            isOpen ? t("reminders.closeDetailsFor", { title: reminder.title }) : t("reminders.detailsFor", { title: reminder.title })
          }
          aria-expanded={isOpen}
          onClick={() => act.current.setOpenGuid(isOpen ? null : reminder.guid)}
        >
          <Glyph name="info" />
        </button>
        <button
          className={`icon-button small is-glyph-state rx-icon-button rx-flag${reminder.flagged ? " on" : ""}`}
          aria-label={
            reminder.flagged ? t("reminders.unflagItem", { title: reminder.title }) : t("reminders.flagItem", { title: reminder.title })
          }
          aria-pressed={reminder.flagged}
          
          onClick={() => void act.current.flag(reminder)}
        >
          <Glyph name="flagged" />
        </button>
      </span>
    </li>
  );
});

/** A field of several lines as tall as what is in it, as a Mac's grows: no grip, no scroll. */
/** The open reminder's title in its Info popover: Return or leaving it renames; Escape puts it
 *  back. Saved even when the popover closes while it is typed in (useLeaveSave). */
function PopTitle({ reminder, onRename }: { reminder: Reminder; onRename: (typed: string) => void }) {
  const { t } = useI18n();
  const leave = useLeaveSave<HTMLTextAreaElement>((value) => {
    const typed = value.replace(/\s*\n\s*/g, " ").trim();
    if (typed && typed !== reminder.title) onRename(typed);
  });
  return (
    <textarea
      className="rx-detail-title"
      dir="auto"
      rows={1}
      defaultValue={reminder.title}
      key={reminder.title}
      placeholder={t("reminders.newReminder")}
      aria-label={t("reminders.renameItem", { title: reminder.title })}
      onInput={(e) => grow(e.currentTarget)}
      ref={(el) => {
        leave.attach(el);
        if (el) grow(el);
      }}
      onFocus={leave.onFocus}
      onKeyDown={(e) => {
        if (e.key === "Enter" && !e.shiftKey && !composing(e)) {
          e.preventDefault();
          e.currentTarget.blur();
        } else if (e.key === "Escape") {
          // Put back as it was, as the row's own title field does.
          e.stopPropagation();
          e.currentTarget.value = reminder.title;
          e.currentTarget.blur();
        }
      }}
      onBlur={leave.onBlur}
    />
  );
}

/** The open reminder's notes in its Info popover, saved as they are left (useLeaveSave). */
function PopNotes({ reminder, onSave }: { reminder: Reminder; onSave: (notes: string) => void }) {
  const { t } = useI18n();
  const leave = useLeaveSave<HTMLTextAreaElement>(onSave);
  return (
    <textarea
      className="rx-pop-notes"
      dir="auto"
      defaultValue={reminder.notes ?? ""}
      rows={1}
      placeholder={t("reminders.notes")}
      aria-label={t("reminders.notes")}
      onInput={(e) => grow(e.currentTarget)}
      ref={(el) => {
        leave.attach(el);
        if (el) grow(el);
      }}
      onFocus={leave.onFocus}
      onBlur={leave.onBlur}
    />
  );
}

function grow(el: HTMLTextAreaElement) {
  el.style.height = "auto";
  el.style.height = `${el.scrollHeight}px`;
}

/**
 * A reminder's details as Reminders on the Mac shows them: an Info popover from its (i), beside
 * the row rather than in it, so the list under it never moves. Placed to the left of the (i) —
 * which sits at the list's trailing edge — and under it where the window is too narrow; kept on
 * screen as the list scrolls. A group, not a dialog: the list's keys go on working with it open,
 * and Escape or a click elsewhere closes it (RemindersView, above).
 */
function ReminderInfo({ guid, label, children }: { guid: string; label: string; children: React.ReactNode }) {
  const box = useRef<HTMLDivElement | null>(null);
  const [place, setPlace] = useState<{ left: number; top: number } | null>(null);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return undefined;
    const put = () => {
      const button = document.querySelector(`.rx-row[data-guid="${CSS.escape(guid)}"] .rx-info-button`);
      const at = button?.getBoundingClientRect();
      if (!at) return;
      const pad = 8;
      const width = el.offsetWidth;
      const height = el.offsetHeight;
      let left = at.left - 10 - width;
      let top = at.top + at.height / 2 - 40;
      if (left < pad) {
        left = Math.max(pad, Math.min(at.right - width, window.innerWidth - pad - width));
        top = at.bottom + 6;
      }
      top = Math.max(pad, Math.min(top, window.innerHeight - pad - height));
      setPlace((p) => (p && p.left === left && p.top === top ? p : { left, top }));
    };
    put();
    const grown = new ResizeObserver(put);
    grown.observe(el);
    window.addEventListener("resize", put);
    window.addEventListener("scroll", put, true);
    return () => {
      grown.disconnect();
      window.removeEventListener("resize", put);
      window.removeEventListener("scroll", put, true);
    };
  }, [guid]);
  return (
    <Portal>
      <div
        ref={box}
        className="popover rx-detail rx-pop"
        role="group"
        aria-label={label}
        style={place ? { left: place.left, top: place.top } : { left: 0, top: 0, visibility: "hidden" }}
      >
        {children}
      </div>
    </Portal>
  );
}

/**
 * The next reminder, being typed right below the one Return was pressed on. Return adds it and
 * goes on to another; Return or Escape on an empty one ends there, and leaving it with words
 * in it adds them.
 */
function NextReminder({ line, subtask, onAdd, onCancel }: { line: number; subtask: boolean; onAdd: (text: string, goOn: boolean) => void; onCancel: () => void }) {
  const { t } = useI18n();
  const done = useRef(false);
  return (
    <li className={`rx-row rx-next${subtask ? " is-subtask" : ""}`} data-line={line}>
      <span className="rx-tick" aria-hidden="true" />
      <div className="rx-text">
        <div className="rx-title-row">
          <input
            className="rx-title"
            dir="auto"
            autoFocus
            aria-label={t("reminders.newReminderAria")}
            onKeyDown={(e) => {
              if (composing(e)) return;
              if (e.key === "Enter") {
                e.preventDefault();
                const typed = e.currentTarget.value;
                // Added, and the same field goes on below it, empty, for the next.
                if (typed.trim()) e.currentTarget.value = "";
                else done.current = true;
                onAdd(typed, true);
              } else if (e.key === "Escape") {
                e.preventDefault();
                done.current = true;
                onCancel();
              }
            }}
            onBlur={(e) => {
              const field = e.currentTarget;
              // Moved down past the row just added, the field can lose the focus for a moment and
              // have it put back: only a focus that stays elsewhere is leaving it.
              window.setTimeout(() => {
                if (done.current || document.activeElement === field || !field.isConnected) return;
                done.current = true;
                onAdd(field.value, false);
              }, 0);
            }}
          />
        </div>
      </div>
    </li>
  );
}

/** Apple's twelve list colours, in its picker's order, keyed as CloudKit names them. */
/** Clear's choices, in the Mac's order: completed longer ago than each, or all of them. */
const CLEAR_CHOICES = [
  { label: "reminders.clear.olderThanMonth", months: 1 },
  { label: "reminders.clear.olderThan6Months", months: 6 },
  { label: "reminders.clear.olderThanYear", months: 12 },
  { label: "reminders.clear.allCompleted", months: null },
] as const;


/**
 * Sort By's choices, as the Mac and the iPhone offer them, keyed as Apple keeps them on the
 * list (`SortingStyle`, Due Date as `displayDate`): the key, the direction a fresh pick starts in,
 * and the words each direction goes by.
 */
const SORT_KEYS = [
  { key: "displayDate", label: "reminders.sort.dueDate", first: "asc", asc: "reminders.sort.earliestFirst", desc: "reminders.sort.latestFirst" },
  { key: "creationDate", label: "reminders.sort.creationDate", first: "asc", asc: "reminders.sort.oldestFirst", desc: "reminders.sort.newestFirst" },
  { key: "priority", label: "reminders.sort.priority", first: "desc", asc: "reminders.sort.lowestFirst", desc: "reminders.sort.highestFirst" },
  { key: "title", label: "reminders.sort.title", first: "asc", asc: "reminders.sort.ascending", desc: "reminders.sort.descending" },
] as const;

/** A list's sorting read as its key and direction. Due Date is `displayDate` on the account's own lists. */
function sortParts(sorting: string | null | undefined): { key: string; dir: "asc" | "desc" } {
  const at = sorting?.lastIndexOf("_") ?? -1;
  if (!sorting || at < 0) return { key: "manual", dir: "asc" };
  const key = sorting.slice(0, at);
  return { key: key === "dueDate" ? "displayDate" : key, dir: sorting.slice(at + 1) === "desc" ? "desc" : "asc" };
}

/** Sort By's menu for a list: Manual and the four keys, then the chosen key's two directions. */
function sortEntries({ t }: Words, list: ReminderList, pick: (sorting: string) => void): MenuEntry[] {
  const now = sortParts(list.sorting);
  const chosen = SORT_KEYS.find((k) => k.key === now.key);
  return [
    { label: t("reminders.sort.manual"), checked: !chosen, run: () => pick("manual") },
    ...SORT_KEYS.map((k) => ({
      label: t(k.label),
      checked: chosen?.key === k.key,
      run: () => pick(`${k.key}_${chosen?.key === k.key ? now.dir : k.first}`),
    })),
    ...(chosen
      ? [
          null,
          { label: t(chosen.asc), checked: now.dir === "asc", run: () => pick(`${chosen.key}_asc`) },
          { label: t(chosen.desc), checked: now.dir === "desc", run: () => pick(`${chosen.key}_desc`) },
        ]
      : []),
  ];
}

/** The families of Apple's list icons, each with its name in every language. */
type EmblemFamily = keyof (typeof import("../locales/en.json"))["reminders"]["listIconNames"];

/**
 * A list icon's name, for a screen reader and the pointer's tooltip. Apple keeps each as a
 * family and a number (`shopping2`), so it reads that way: "Shopping 2".
 */
function emblemLabel({ t }: Words, name: string | null): string {
  const [, family, number] = /^([a-z]+)(\d*)$/.exec(name ?? "default") ?? [];
  const named = t(`reminders.listIconNames.${(family ?? "default") as EmblemFamily}`);
  return number ? t("reminders.listIconNumbered", { name: named, number }) : named;
}

/** List Details: the list's mark, its name, the twelve colours iCloud keeps for lists and Apple's icons. */
function ListInfo({ list, onClose, onDone }: {
  list: ReminderList;
  onClose: () => void;
  onDone: (title: string, colour: string | null, emblem: string | null | undefined) => void;
}) {
  const words = useI18n();
  const { t } = words;
  const [title, setTitle] = useState(list.title);
  // The list's icon as it is, `default` being the plain list as no icon is (BadgeEmblem).
  const had = list.emblem && list.emblem !== "default" ? list.emblem : null;
  const [emblem, setEmblem] = useState<string | null>(had);
  const icons = useRef<(HTMLButtonElement | null)[]>([]);
  const current = LIST_COLOURS.find((c) => c.hex.toLowerCase() === (list.colour ?? "").toLowerCase())?.key ?? null;
  const [colour, setColour] = useState<string | null>(current);
  const shown = LIST_COLOURS.find((c) => c.key === colour)?.hex ?? list.colour ?? "#0068D6";
  const sheet = useRef<HTMLDivElement | null>(null);
  useModalFocus(sheet);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  const done = () => onDone(title.trim(), colour !== current ? colour : null, emblem !== had ? emblem : undefined);
  // One stop on Tab for the whole grid, as a radio group is: the chosen icon, or the first when
  // the list's is one the grid doesn't hold (an emoji); arrows move and choose, as radios do.
  const chosenAt = Math.max(0, EMBLEM_PICKER.findIndex(([name]) => name === emblem));
  const pickAt = (i: number) => {
    const at = (i + EMBLEM_PICKER.length) % EMBLEM_PICKER.length;
    setEmblem(EMBLEM_PICKER[at][0]);
    icons.current[at]?.focus();
  };
  const across = () => {
    const first = icons.current[0];
    return Math.max(1, first ? icons.current.filter((b) => b && b.offsetTop === first.offsetTop).length : 1);
  };
  return (
    <Portal>
    <div className="modal-veil" onClick={onClose}>
      <div ref={sheet} className="modal-sheet rx-info" role="dialog" aria-modal="true" aria-label={t("reminders.listInfoTitle", { title: list.title })} onClick={(e) => e.stopPropagation()}>
        <h2>{t("reminders.listInfoTitle", { title: list.title })}</h2>
        <span className="rx-info-mark" style={{ background: shown }} aria-hidden="true">
          <ListEmblem emblem={emblem} />
        </span>
        <input
          className="field rx-info-name"
          value={title}
          aria-label={t("reminders.listName")}
          // The list's colour, deepened toward the text colour so the name reads at 4.5:1.
          style={{ color: `color-mix(in srgb, ${shown} 55%, var(--text))` }}
          autoFocus
          onChange={(e) => setTitle(e.target.value)}
          onKeyDown={(e) => !composing(e) && e.key === "Enter" && done()}
        />
        <div className="rx-info-colours" role="radiogroup" aria-label={t("ui.colour")}>
          {LIST_COLOURS.map((c) => (
            <button
              key={c.key}
              role="radio"
              aria-checked={colour === c.key}
              aria-label={c.key}
              className={`rx-info-swatch${colour === c.key ? " is-on" : ""}`}
              style={{ background: c.hex }}
              onClick={() => setColour(c.key)}
            />
          ))}
        </div>
        {/* Another account's server keeps no icon for a list. */}
        {isICloud(list.guid) && (
          <div className="rx-info-emblems" role="radiogroup" aria-label={t("reminders.listIcon")}>
            {EMBLEM_PICKER.map(([name, Icon], i) => (
              <button
                key={name ?? "default"}
                ref={(el) => {
                  icons.current[i] = el;
                }}
                role="radio"
                aria-checked={emblem === name}
                aria-label={emblemLabel(words, name)}
                title={emblemLabel(words, name)}
                tabIndex={i === chosenAt ? 0 : -1}
                className={`rx-info-emblem${emblem === name ? " is-on" : ""}`}
                onClick={() => setEmblem(name)}
                onKeyDown={(e) => {
                  const by = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: across(), ArrowUp: -across() }[e.key];
                  const to = by ? i + by : e.key === "Home" ? 0 : e.key === "End" ? EMBLEM_PICKER.length - 1 : null;
                  if (to === null) return;
                  e.preventDefault();
                  pickAt(to);
                }}
              >
                <Icon {...icon("md")} aria-hidden="true" />
              </button>
            ))}
          </div>
        )}
        <div className="sheet-actions rx-info-actions">
          <button className="quiet" onClick={onClose}>{t("ui.cancel")}</button>
          <button className="primary" onClick={done} disabled={!title.trim()}>{t("ui.done")}</button>
        </div>
      </div>
    </div>
    </Portal>
  );
}

/**
 * The phone's date controls: a date, and a Time switch. Off, the reminder is due on the
 * day — all day, no alert; on, at the time chosen. Each change is saved when it is made.
 */
function DueField({ reminder, onChange }: { reminder: Reminder; onChange: (day: string, time: string | null) => void }) {
  const { t } = useI18n();
  // Read on the clock of the reminder's own zone, where it has one.
  const w = reminder.dueAt === null ? null : reminder.allDay ? localWall(reminder.dueAt) : wallIn(zoneOf(reminder), reminder.dueAt);
  const day = w ? `${w.y}-${pad2(w.m)}-${pad2(w.d)}` : "";
  const time = w && !reminder.allDay ? `${pad2(w.h)}:${pad2(w.min)}` : null;
  const today = () => {
    const d = new Date();
    return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())}`;
  };
  // Date and Time each a switch with its field beside it, as the Mac's info popover has them:
  // a first date is today, a first time 9:00, and Time turned on with no date gives it today.
  return (
    <>
      <div className="rx-field">
        <span>{t("reminders.date")}</span>
        <div className="rx-due">
          <label className="rx-switch">
            <input
              type="checkbox"
              role="switch"
              aria-label={t("reminders.date")}
              checked={day !== ""}
              onChange={(e) => onChange(e.target.checked ? today() : "", null)}
            />
            <span className="switch" aria-hidden="true" />
          </label>
          {day && (
            <DateField
              label={t("reminders.dateFor", { title: reminder.title })}
              value={day}
              // A new date keeps the time already set.
              onChange={(next) => onChange(next, time)}
            />
          )}
        </div>
      </div>
      <div className="rx-field">
        <span>{t("reminders.time")}</span>
        <div className="rx-due">
          <label className="rx-switch">
            <input
              type="checkbox"
              role="switch"
              aria-label={t("reminders.timeFor", { title: reminder.title })}
              checked={time !== null}
              onChange={(e) => onChange(day || today(), e.target.checked ? "09:00" : null)}
            />
            <span className="switch" aria-hidden="true" />
          </label>
          {time !== null && w && (
            <TimeField
              label={t("reminders.timeOfDayFor", { title: reminder.title })}
              hours={w.h}
              minutes={w.min}
              onChange={(h, m) => onChange(day, `${pad2(h)}:${pad2(m)}`)}
            />
          )}
        </div>
      </div>
    </>
  );
}

/**
 * The reminder's link: opened in the browser with a click. Typed in or cleared once Apple takes
 * the change (REMINDER_DETAIL_WRITES); until then shown only where there is one.
 */
function UrlField({ reminder, url, onSave }: { reminder: Reminder; url: string | null; onSave: (url: string | null) => void }) {
  const words = useI18n();
  const { t } = words;
  if (!REMINDER_DETAIL_WRITES) {
    if (!url) return null;
    // A link of a kind Skykeep does not open (lib/links.ts) is shown, never followed.
    const out = outsideHref(url);
    return (
      <div className="rx-field">
        <span>URL</span>
        {out ? (
          <a className="rx-url" href={out} target="_blank" rel="noreferrer" title={url}>
            {url.replace(/^https?:\/\//, "").replace(/\/$/, "")}
          </a>
        ) : (
          <span className="rx-url" title={refusedLink(words)}>{url}</span>
        )}
      </div>
    );
  }
  return (
    <span className="rx-pop-url">
      <input
        className="rx-pop-line"
        type="url"
        key={`${reminder.guid}-${url ?? ""}`}
        defaultValue={url ?? ""}
        placeholder={t("reminders.url")}
        aria-label={t("reminders.urlFor", { title: reminder.title })}
        onBlur={(e) => {
          const typed = e.target.value.trim();
          if (typed !== (url ?? "")) onSave(typed || null);
        }}
        onKeyDown={(e) => {
          if (composing(e)) return;
          if (e.key === "Enter") e.currentTarget.blur();
          if (e.key === "Escape") {
            e.currentTarget.value = url ?? "";
            e.currentTarget.blur();
          }
        }}
      />
      {url && /^(https?:|mailto:)/i.test(url) && outsideHref(url) && (
        <a className="rx-url rx-url-open" href={outsideHref(url)!} target="_blank" rel="noreferrer" title={url}>
          {t("reminders.open")}
        </a>
      )}
    </span>
  );
}

/** "30 minutes early": a second alert before the due one. Shown once there is a date. */
function EarlyField({ reminder, alerts, onChange }: {
  reminder: Reminder;
  alerts: { count: number; unit: number }[];
  onChange: (alert: [number, number] | null) => void;
}) {
  const { t } = useI18n();
  const said = alerts.map((a) => earlyText(a.count, a.unit)).join(", ");
  if (!REMINDER_DETAIL_WRITES) {
    if (!alerts.length) return null;
    return (
      <div className="rx-field">
        <span>{t("reminders.earlyReminder")}</span>
        <span className="rx-value">{said}</span>
      </div>
    );
  }
  if (reminder.dueAt === null && !alerts.length) return null;
  const now = alerts[0] ? `${alerts[0].count}:${alerts[0].unit}` : "none";
  const known = EARLY_CHOICES.some(([c, u]) => `${c}:${u}` === now);
  return (
    <div className="rx-field">
      <span>{t("reminders.earlyReminder")}</span>
      <Picker
        label={t("reminders.earlyFor", { title: reminder.title })}
        value={now}
        onChange={(v) => {
          if (v === now) return;
          const [c, u] = v.split(":").map(Number);
          onChange(v === "none" ? null : [c, u]);
        }}
        options={[
          { value: "none", label: t("reminders.none") },
          ...(!known && alerts[0] ? [{ value: now, label: said }] : []),
          ...EARLY_CHOICES.map(([c, u]) => ({ value: `${c}:${u}`, label: earlyText(c, u) })),
        ]}
      />
    </div>
  );
}

/** The most tags the field suggests at once. */
const TAG_SUGGESTIONS = 6;

/**
 * The account's tags that fit what is typed, for the tag field: those starting with it first,
 * then those holding it, most used first within each, none the reminder already has.
 */
function tagSuggestions(known: string[], typed: string, has: string[]): string[] {
  const want = typed.replace(/^#+/, "").toLocaleLowerCase();
  const taken = new Set(has.map((x) => x.toLocaleLowerCase()));
  const open = known.filter((name) => !taken.has(name.toLocaleLowerCase()));
  if (!want) return open.slice(0, TAG_SUGGESTIONS);
  const lower = (name: string) => name.toLocaleLowerCase();
  const starts = open.filter((name) => lower(name).startsWith(want));
  const holds = open.filter((name) => !lower(name).startsWith(want) && lower(name).includes(want));
  return [...starts, ...holds].slice(0, TAG_SUGGESTIONS);
}

/** Tags as Apple writes them, #name. Tap one to see everything carrying it. */
function TagsField({ reminder, tags, known, onOpen, onAdd, onRemove }: {
  reminder: Reminder;
  tags: string[];
  /** Every tag on the account, most used first. */
  known: string[];
  onOpen: (name: string) => void;
  onAdd: (name: string) => void;
  onRemove: (name: string) => void;
}) {
  const { t } = useI18n();
  const [typed, setTyped] = useState("");
  /** Whether the field is being typed in: the suggestions show only then. */
  const [typing, setTyping] = useState(false);
  /** The suggestion the arrow keys are on, or -1 for none (Enter adds what is typed). */
  const [active, setActive] = useState(-1);
  const listId = useId();
  const offered = typing ? tagSuggestions(known, typed, tags) : [];
  const field = useRef<HTMLInputElement | null>(null);
  const menu = useRef<HTMLUListElement | null>(null);
  /** Where the list is drawn: under the field, or over it where there is no room below. */
  const [place, setPlace] = useState<{ left: number; top: number; maxHeight: number } | null>(null);
  const shown = offered.length > 0;
  useLayoutEffect(() => {
    if (!shown) {
      setPlace(null);
      return undefined;
    }
    const measure = () => {
      const at = field.current?.getBoundingClientRect();
      const list = menu.current;
      if (!at || !list) return;
      const pad = 8;
      const height = list.scrollHeight;
      const below = window.innerHeight - pad - (at.bottom + 4);
      const fitsBelow = below >= Math.min(height, 120);
      const room = fitsBelow ? below : at.top - 4 - pad;
      const top = fitsBelow ? at.bottom + 4 : at.top - 4 - Math.min(height, room);
      const left = Math.max(pad, Math.min(at.left - 5, window.innerWidth - pad - list.offsetWidth));
      setPlace({ left, top, maxHeight: room });
    };
    measure();
    // The detail scrolled or the window resized while it is open: it follows the field.
    window.addEventListener("resize", measure);
    window.addEventListener("scroll", measure, true);
    return () => {
      window.removeEventListener("resize", measure);
      window.removeEventListener("scroll", measure, true);
    };
  }, [shown, offered.length]);
  const pick = (name: string) => {
    onAdd(name);
    setTyped("");
    setActive(-1);
  };
  if (!REMINDER_DETAIL_WRITES && tags.length === 0) return null;
  return (
    <div className="rx-field">
      <span>{t("reminders.tags")}</span>
      <div className="rx-tag-field">
        {tags.map((name) => (
          <span className="rx-tag is-chip" key={name}>
            <button type="button" className="rx-tag-name" onClick={() => onOpen(name)} aria-label={t("reminders.showTagged", { tag: name })}>
              #{name}
            </button>
            {REMINDER_DETAIL_WRITES && (
              <button type="button" className="rx-tag-remove" aria-label={t("reminders.removeTag", { tag: name })} onClick={() => onRemove(name)}>
                <X {...icon("sm")} aria-hidden="true" />
              </button>
            )}
          </span>
        ))}
        {REMINDER_DETAIL_WRITES && (
          <span className="rx-tag-entry">
            <input
              ref={field}
              className="rx-tag-input"
              value={typed}
              placeholder={tags.length ? t("reminders.add") : t("reminders.addTag")}
              aria-label={t("reminders.addTagTo", { title: reminder.title })}
              role="combobox"
              aria-autocomplete="list"
              aria-expanded={offered.length > 0}
              aria-controls={listId}
              aria-activedescendant={active >= 0 && offered[active] ? `${listId}-${active}` : undefined}
              onFocus={() => setTyping(true)}
              onChange={(e) => {
                setTyped(e.target.value.replace(/\s/g, ""));
                setTyping(true);
                setActive(-1);
              }}
              onKeyDown={(e) => {
                if (composing(e)) return;
                if (e.key === "ArrowDown" && offered.length) {
                  e.preventDefault();
                  setActive((a) => (a + 1) % offered.length);
                } else if (e.key === "ArrowUp" && offered.length) {
                  e.preventDefault();
                  setActive((a) => (a <= 0 ? offered.length - 1 : a - 1));
                } else if (e.key === "Escape" && offered.length) {
                  // The list closes; the reminder stays open.
                  e.preventDefault();
                  e.stopPropagation();
                  setTyping(false);
                  setActive(-1);
                } else if (e.key === "Enter" && active >= 0 && offered[active]) {
                  e.preventDefault();
                  pick(offered[active]);
                } else if ((e.key === "Enter" || e.key === "," || e.key === " ") && typed.replace(/^#+/, "")) {
                  e.preventDefault();
                  pick(typed);
                } else if (e.key === "Backspace" && !typed && tags.length) {
                  onRemove(tags[tags.length - 1]);
                }
              }}
              onBlur={() => {
                if (typed.replace(/^#+/, "")) onAdd(typed);
                setTyped("");
                setTyping(false);
                setActive(-1);
              }}
            />
            {shown && (
              <Portal>
              <ul
                ref={menu}
                className="picker-menu rx-tag-suggest"
                id={listId}
                role="listbox"
                aria-label={t("reminders.tags")}
                style={place ? { left: place.left, top: place.top, maxHeight: place.maxHeight } : { left: 0, top: 0, visibility: "hidden" }}
              >
                {offered.map((name, i) => (
                  <li
                    key={name}
                    id={`${listId}-${i}`}
                    role="option"
                    aria-selected={i === active}
                    className={i === active ? "is-active" : undefined}
                    onMouseEnter={() => setActive(i)}
                    // Taken on press, before the field loses its focus to the click. Only the
                    // main button picks: a right-click on a suggestion took it as well.
                    onMouseDown={(e) => {
                      e.preventDefault();
                      if (e.button === 0) pick(name);
                    }}
                  >
                    #{name}
                  </li>
                ))}
              </ul>
              </Portal>
            )}
          </span>
        )}
      </div>
    </div>
  );
}

/** The weekday, month-day or month a rule falls on by its due date, as the phone preselects. */
const WEEKDAY_LETTERS = ["S", "M", "T", "W", "T", "F", "S"];
/** The twelve months' short names, in the reader's language. */
const MONTHS = Array.from({ length: 12 }, (_, i) => i);

/** "every day", "every 2 weeks", "every hour". */
function everyText({ t }: Words, frequency: number, interval: number): string {
  const unit = UNIT_KEYS[frequency] ?? "Day";
  return interval > 1 ? t(`reminders.repeats.${unit}Many`, { count: interval }) : t(`reminders.repeats.${unit}`);
}

/** The end of a day, on the clock of `zone`: an end date takes in every time on that day. */
const endOfDayIn = (day: string, zone: string) => timedInstant(day, "23:59", zone);

/**
 * Repeat, as the iPhone lays it out: the preset menu; Custom's Frequency and Every, with the
 * days the rule falls on; then End Repeat, Never or On Date. Each change is shown at once
 * and saved as it is made.
 */
function RepeatField({ reminder, rule, onChange }: {
  reminder: Reminder;
  rule: RepeatRule | null;
  onChange: (repeat: { frequency: number; interval: number } | null, endAt: number | null, days?: number[]) => void;
}) {
  const words = useI18n();
  const { t } = words;
  const [customOpen, setCustomOpen] = useState(false);
  const days = rule?.daysOfWeek ?? [];
  useEffect(() => setCustomOpen(false), [reminder.guid]);
  const repeating = reminder.recurFrequency !== null && reminder.recurFrequency !== undefined;
  const frequency = reminder.recurFrequency ?? 0;
  const interval = reminder.recurInterval ?? 1;
  const endAt = rule?.endAt ?? null;
  const key = repeatKey(reminder, rule, days);
  const custom = repeating && (customOpen || key === "custom");
  const dated = reminder.dueAt !== null;
  const zone = zoneOf(reminder);
  const endWall = endAt === null ? null : wallIn(zone, endAt);
  const endDay = endWall ? `${endWall.y}-${pad2(endWall.m)}-${pad2(endWall.d)}` : "";
  const [typed, setTyped] = useState(String(interval));
  useEffect(() => setTyped(String(interval)), [interval, reminder.guid]);
  const commitEvery = (raw: string) => {
    const n = Math.max(1, Math.min(999, Math.round(Number(raw)) || 1));
    setTyped(String(n));
    if (n !== interval) onChange({ frequency, interval: n }, endAt, days);
  };
  // The day the rule falls on, read from the due date on its own zone's clock.
  const due = reminder.dueAt === null ? null : reminder.allDay ? localWall(reminder.dueAt) : wallIn(zone, reminder.dueAt);
  const dueWeekday = due ? new Date(Date.UTC(due.y, due.m - 1, due.d)).getUTCDay() : -1;
  const fromPhone = (rule?.other.length ?? 0) > 0;
  const on = (() => {
    if (fromPhone) return t("reminders.repeats.onPhoneDays");
    if (!due) return "";
    if (frequency === 1) {
      const on = days.length ? days : [dueWeekday + 1];
      return t("reminders.repeats.onDays", { days: list(words, on.map((d) => weekdayName(words, d - 1))) });
    }
    if (frequency === 2) return t("reminders.repeats.onDay", { day: due.d });
    if (frequency === 3) return t("reminders.repeats.inMonth", { month: monthShort(words, due.m - 1) });
    return "";
  })();
  return (
    <>
      <div className="rx-field">
        <span>{t("reminders.repeatLabel")}</span>
        <Picker
          label={t("reminders.repeatFor", { title: reminder.title })}
          value={custom ? "custom" : key}
          disabled={!dated && !repeating}
          onChange={(k) => {
            if (k === "custom") {
              setCustomOpen(true);
              // The phone's Custom starts at Daily, every 1.
              if (!repeating) onChange({ frequency: 0, interval: 1 }, null);
              return;
            }
            const chosen = REPEATS.find((o) => o.key === k);
            if (!chosen || chosen.disabled) return;
            setCustomOpen(false);
            onChange(chosen.repeat, chosen.repeat ? endAt : null, chosen.days ?? []);
          }}
          options={REPEATS.map((o) => ({ value: o.key, label: t(o.label), divider: o.divider, disabled: o.disabled }))}
        />
      </div>
      {!dated && !repeating && <p className="rx-hint">{t("ui.addADateToRepeatIt")}</p>}
      {custom && (
        <div className="rx-custom" role="group" aria-label={t("reminders.customRepeatFor", { title: reminder.title })}>
          <div className="rx-field">
            <span>{t("reminders.frequency")}</span>
            <Picker
              label={t("reminders.frequencyFor", { title: reminder.title })}
              value={String(frequency)}
              options={FREQUENCIES.map((f) => ({ ...f, label: t(f.label) }))}
              onChange={(f) => Number(f) !== frequency && onChange({ frequency: Number(f), interval }, endAt, Number(f) === 1 ? days : [])}
            />
          </div>
          <div className="rx-field">
            <span>{t("reminders.everyLabel")}</span>
            <span className="rx-every">
              <button
                type="button"
                className="rx-step"
                aria-label={t("reminders.fewer")}
                disabled={interval <= 1}
                onClick={() => commitEvery(String(interval - 1))}
              >
                −
              </button>
              <input
                className="field rx-every-count"
                inputMode="numeric"
                aria-label={t("reminders.repeatInterval")}
                value={typed}
                onChange={(e) => setTyped(e.target.value.replace(/\D/g, "").slice(0, 3))}
                onBlur={(e) => commitEvery(e.target.value)}
                onKeyDown={(e) => !composing(e) && e.key === "Enter" && e.currentTarget.blur()}
              />
              <button type="button" className="rx-step" aria-label={t("ui.more")} disabled={interval >= 999} onClick={() => commitEvery(String(interval + 1))}>
                +
              </button>
              <span className="rx-every-unit">{t(`reminders.unit.${UNIT_KEYS[frequency] ?? "Day"}${interval === 1 ? "One" : "Many"}`)}</span>
            </span>
          </div>
          {frequency === 1 && (
            <div className="rx-days" role="group" aria-label={t("ui.daysOfTheWeek")}>
              {WEEKDAY_LETTERS.map((letter, i) => {
                // The days it falls on; none chosen is its due date's day, as the phone shows.
                const on = days.length ? days.includes(i + 1) : i === dueWeekday;
                return (
                  <button
                    key={i}
                    type="button"
                    className={`rx-day is-pick${on ? " is-on" : ""}`}
                    aria-label={weekdayName(words, i)}
                    aria-pressed={on}
                    disabled={fromPhone}
                    onClick={() => {
                      const now = days.length ? days : dueWeekday >= 0 ? [dueWeekday + 1] : [];
                      const next = now.includes(i + 1) ? now.filter((d) => d !== i + 1) : [...now, i + 1].sort((a, b) => a - b);
                      // The last day off is its due date's day again, as the phone keeps one.
                      onChange({ frequency, interval }, endAt, next.length === 1 && next[0] === dueWeekday + 1 ? [] : next);
                    }}
                  >
                    {letter}
                  </button>
                );
              })}
            </div>
          )}
          {frequency === 2 && (
            <div className="rx-days is-month" role="group" aria-label={t("ui.daysOfTheMonth")}>
              {Array.from({ length: 31 }, (_, i) => i + 1).map((d) => (
                <span key={d} className={`rx-day${!fromPhone && due?.d === d ? " is-on" : ""}`}
                  aria-current={!fromPhone && due?.d === d ? "true" : undefined}>
                  {d}
                </span>
              ))}
            </div>
          )}
          {frequency === 3 && (
            <div className="rx-days is-year" role="group" aria-label={t("reminders.monthsOfYear")}>
              {MONTHS.map((m, i) => (
                <span key={m} className={`rx-day${!fromPhone && due?.m === i + 1 ? " is-on" : ""}`}
                  aria-current={!fromPhone && due?.m === i + 1 ? "true" : undefined}>
                  {monthShort(words, m)}
                </span>
              ))}
            </div>
          )}
          <p className="rx-hint rx-custom-hint">
            {on ? t("reminders.repeats.sentenceOn", { repeats: everyText(words, frequency, interval), on }) : t("reminders.repeats.sentence", { repeats: everyText(words, frequency, interval) })}
            {frequency >= 2 && frequency <= 3 && !fromPhone && " Pick other days on your iPhone or iPad."}
          </p>
        </div>
      )}
      {repeating && (
        <div className="rx-field">
          <span>{t("reminders.endRepeat")}</span>
          <div className="rx-due">
            <Picker
              label={t("reminders.endRepeatFor", { title: reminder.title })}
              value={endAt === null ? "never" : "date"}
              options={[
                { value: "never", label: t("reminders.repeat.never") },
                { value: "date", label: t("reminders.onDate") },
              ]}
              onChange={(v) => {
                if (v === "never" && endAt !== null) onChange({ frequency, interval }, null, days);
                if (v === "date" && endAt === null && due) {
                  // A month on from the day it is due, to start from.
                  const at = new Date(Date.UTC(due.y, due.m, due.d));
                  onChange({ frequency, interval }, endOfDayIn(`${at.getUTCFullYear()}-${pad2(at.getUTCMonth() + 1)}-${pad2(at.getUTCDate())}`, zone), days);
                }
              }}
            />
            {endAt !== null && (
              <DateField
                label={t("reminders.endRepeatDateFor", { title: reminder.title })}
                value={endDay}
                min={due ? `${due.y}-${pad2(due.m)}-${pad2(due.d)}` : undefined}
                onChange={(day) => day !== endDay && onChange({ frequency, interval }, endOfDayIn(day, zone), days)}
              />
            )}
          </div>
        </div>
      )}
    </>
  );
}

/** The phone's Time Zone row, and Urgent where it is on. */
function ZoneAndUrgent({ reminder, more }: { reminder: Reminder; more: ReminderMore }) {
  const { t } = useI18n();
  const zone = more.timeZone;
  const timed = reminder.dueAt !== null && !reminder.allDay;
  const named = zone && timed ? zoneName(zone, reminder.dueAt!) : null;
  if (!named && !more.urgent) return null;
  return (
    <>
      {named && (
        <div className="rx-field">
          <span>{t("reminders.timeZone")}</span>
          <span className="rx-value">
            {named.city}
            <span className="rx-quiet">{named.offset}</span>
          </span>
        </div>
      )}
      {more.urgent && (
        <>
          <div className="rx-field">
            <span>{t("reminders.urgent")}</span>
            <span className="rx-value">{t("reminders.urgentOn")}</span>
          </div>
          <p className="rx-hint">{t("ui.setOnYourIPhoneItRingsAsAnAlarmEvenInAFocusOrOnS")}</p>
        </>
      )}
    </>
  );
}

/** Places & People: where it rings, and who it comes up for when messaging. */
function PlacesAndPeople({ more }: { more: ReminderMore }) {
  const { t } = useI18n();
  const { location, messaging } = more;
  if (!location && !messaging) return null;
  const side = location?.proximity === "arriving" ? t("reminders.proximityArriving") : location?.proximity === "leaving" ? t("reminders.proximityLeaving") : null;
  return (
    <>
      <div className="rx-detail-rule" aria-hidden="true" />
      {location && (
        <div className="rx-field">
          <span>{t("reminders.location")}</span>
          <span className="rx-value">
            {location.title ?? t("reminders.aPlace")}
            {side && <span className="rx-quiet">{side}</span>}
          </span>
        </div>
      )}
      {messaging && (
        <div className="rx-field">
          <span>{t("reminders.whenMessaging")}</span>
          <span className="rx-value">{messaging.name ?? messaging.handles[0]}</span>
        </div>
      )}
      <p className="rx-hint">{t("ui.setOnYourIPhoneAndKeptJustAsItIsWhenYouEditHere")}</p>
    </>
  );
}
