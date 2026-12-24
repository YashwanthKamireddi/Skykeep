import { Fragment, memo, useCallback, useEffect, useEffectEvent, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useI18n, type Key, type Words } from "../lib/i18n";
import { onFlush } from "../lib/flush";
import { familyFirst, personName as ordered } from "../lib/names";
import { AppFoot } from "../components/AppFoot";
import { Face } from "../components/Face";
import { Unsent, Waiting } from "../components/Unsent";
import { useOutbox } from "../lib/outbox";
import { toast, toastSaved, useErrorToast } from "../components/Toast";
import { ConfirmSheet, useConfirm } from "../components/Confirm";
import { EmptyState } from "../components/EmptyState";
import { SearchField } from "../components/SearchField";
import { PaneTitle } from "../components/PaneTitle";
import { Camera, ChevronLeft, Minus, Plus, UserPlus, UsersRound, UserRound } from "lucide-react";
import {
  api,
  contactsApi,
  displayName,
  messageOf,
  photoSrc,
  type Contact,
  type ContactList,
  type Duplicates,
  type ContactMethod,
  type AddressEdit,
  type AddressPart,
  type PostalAddress,
  type ItemChanges,
  davApi,
  type DavAccount,
  type DavBook,
  DAV_PREFIX,
} from "../lib/ipc";
import { Arriving } from "../components/EmptyState";
import { useArriving, useItemChanges } from "../lib/sync";
import { overlayOpen } from "../lib/screen";
import { Picker } from "../components/Picker";
import { RowMenu, type MenuEntry } from "../components/RowMenu";
import { pickOpen } from "../lib/pick";
import { useReveal } from "../lib/reveal";
import { FIRST_LABEL, OFFERED, labelText, offeredMatch, profileHref } from "../lib/contactLabels";
import { mapsHref, refusedLink, outsideHref } from "../lib/links";
import { DateField, dateWords } from "./contacts/DateField";
import { PhotoSheet } from "./contacts/PhotoSheet";
import { DuplicatesBanner, DuplicatesView } from "./contacts/Duplicates";
import { DavServerForm, NextcloudForm } from "../components/DavForms";
import { keepSame } from "../lib/same";
import { usePending } from "../lib/pending";
import { composing } from "../lib/keys";
import { useUndoDelete } from "../lib/undo";
import { firstContact, letterOf, onSortByChange, search as searchBook, sortBy, sortedContacts, type SortBy } from "./contacts/search";
import { useChosen, useIsChosen, type Chosen } from "../lib/chosen";
import { useWindowed, type Part } from "../lib/windowed";
import { useArrivals } from "../lib/arrival";
import { copyText } from "../lib/clipboard";
import { carryLabel } from "../lib/dragPicture";
import { isText, keepPlace, keptPlace } from "../lib/place";

/** The sidebar row that is every contact rather than a list. */
const ALL = "";
/** All iCloud: everyone but another account's cards, as Contacts lists it with more accounts. */
const ICLOUD = "icloud";
/** Whether a card is iCloud's. Another account's (a CardDAV server's) has no lists, no My
 *  Card, no picture set here and no merge: those are iCloud's alone. */
const isICloud = (guid: string) => !guid.startsWith(DAV_PREFIX);
/** The cards of one address book of another account, or of everything else. */
const inBook = (guid: string, book: string) => guid.startsWith(`${book}:`);

type MenuAt = { x: number; y: number; alignRight: boolean };

/** The kinds of detail a card can hold, in the order Apple lists them. */
const KINDS = [
  { value: "phone", label: "contacts.add.phone" },
  { value: "email", label: "contacts.add.email" },
  { value: "url", label: "contacts.add.url" },
] as const;

const CUSTOM = "\u0000custom";
/** A label menu's choice that turns the detail into another kind (a phone into an email). */
const KIND_PICK = "\u0001kind:";

/**
 * A contact's picture where there is one, initials where there is not.
 *
 * The image is allowed to fail — a photo Apple has moved, or no network yet — and when it
 * does the initials underneath are what shows, rather than a broken frame.
 */
function Avatar({ contact, large, preview }: { contact: Contact; large?: boolean; preview?: string | null }) {
  return (
    <span className={`avatar${large ? " large" : ""}`} aria-hidden="true">
      <Face src={preview !== undefined ? preview : photoSrc(contact)} initials={initials(contact)} />
    </span>
  );
}

/** The parts of a name and work that Contacts adds only when asked, in its order. */
const NAME_FIELDS = [
  { key: "prefix", label: "contacts.nameField.prefix" as Key },
  { key: "phoneticFirstName", label: "contacts.nameField.phoneticFirstName" as Key },
  { key: "middleName", label: "contacts.nameField.middleName" as Key },
  { key: "phoneticLastName", label: "contacts.nameField.phoneticLastName" as Key },
  { key: "suffix", label: "contacts.nameField.suffix" as Key },
  { key: "nickname", label: "contacts.nameField.nickname" as Key },
  { key: "jobTitle", label: "contacts.nameField.jobTitle" as Key },
  { key: "department", label: "contacts.nameField.department" as Key },
  { key: "phoneticCompany", label: "contacts.nameField.phoneticCompany" as Key },
] as const;
type NameKey = (typeof NAME_FIELDS)[number]["key"];

/** The details a card can gain from Add Field, by Apple's names for them. */
const ADDABLE = [
  { kind: "phone", label: "contacts.kind.phone" as Key },
  { kind: "email", label: "contacts.kind.email" as Key },
  { kind: "url", label: "contacts.kind.url" as Key },
  { kind: "date", label: "contacts.kind.date" as Key },
  { kind: "related", label: "contacts.kind.related" as Key },
  { kind: "profile", label: "contacts.kind.profile" as Key },
  { kind: "im", label: "contacts.kind.im" as Key },
] as const;

/** The whole name, as the top of a card shows it: prefix and suffix included. */
function fullName(c: Contact): string {
  if (c.isCompany && c.company?.trim()) return c.company.trim();
  const name = [c.prefix, ordered(c.firstName, c.middleName, c.lastName)].filter(Boolean).join(" ");
  if (!name.trim()) return displayName(c);
  return c.suffix ? `${name}, ${c.suffix}` : name;
}

/** The person's own name on a card, prefix and suffix included; empty when it has none. */
function personName(c: Contact): string {
  const name = [c.prefix, ordered(c.firstName, c.middleName, c.lastName)].filter(Boolean).join(" ").trim();
  return name && c.suffix ? `${name}, ${c.suffix}` : name;
}

const blank = (): Contact => ({
  guid: "",
  firstName: null,
  middleName: null,
  photoUrl: null,
  photoSignature: null,
  lastName: null,
  company: null,
  isCompany: false,
  birthday: null,
  notes: null,
  etag: null,
  methods: [],
});

const KIND_LABEL: Record<string, Key> = {
  phone: "contacts.kindLower.phone",
  email: "contacts.kindLower.email",
  url: "contacts.kindLower.url",
  address: "contacts.kindLower.address",
  profile: "contacts.kindLower.profile",
  date: "contacts.kindLower.date",
  related: "contacts.kindLower.related",
  im: "contacts.kindLower.im",
};
/** A kind's word, in the reader's language. */
const kindWord = ({ t }: Words, kind: string) => (KIND_LABEL[kind] ? t(KIND_LABEL[kind]) : kind);

/** What a value of each kind looks like, as a field's hint. */
const PLACEHOLDER: Record<string, string> = {
  phone: "+1 555 0100",
  email: "name@example.com",
  url: "example.com",
  related: "contacts.hint.related",
  profile: "contacts.hint.profile",
  im: "contacts.hint.im",
};

/** Every kind written back here. An address is written part by part, on its own (below). */
const EDITABLE_KINDS = new Set(["phone", "email", "url", "date", "related", "profile", "im"]);
/** The kinds a detail can be switched between, as the first three always could. */
const SWITCHABLE = new Set(["phone", "email", "url"]);

/** Initials for the avatar, from whichever name fields exist. */
function initials(contact: Contact): string {
  const name = displayName(contact).trim();
  const parts = name.split(/\s+/).filter(Boolean);
  if (parts.length === 0) return "?";
  // A number-only contact has no useful initial, so show a glyph instead of a digit.
  if (/^[+\d]/.test(parts[0])) return "#";
  return parts
    .slice(0, 2)
    .map((p) => [...p][0]?.toUpperCase() ?? "")
    .join("");
}

/** A delete Undo can take back: each card as it was, the lists it was in, its addresses part by
 *  part (read before it went), and when the deletes have all been made. */
type ContactsDeleted = {
  went: { card: Contact; lists: string[]; addresses: PostalAddress[] | null }[];
  done: Promise<void>;
};

export function ContactsView() {
  // Through the hook, so the screen draws again in a language chosen while it is open.
  const words = useI18n();
  const { plural, t } = words;
  const [contacts, setContacts] = useState<Contact[]>([]);
  const [search, setSearch] = useState("");
  // Sort By, changed in Settings: the list is sorted again, and each name bolds the part it is
  // sorted by.
  const [sortOrder, setSortOrder] = useState<SortBy>(sortBy);
  useEffect(() => onSortByChange(() => setSortOrder(sortBy())), []);
  const byFirst = sortOrder === "first";
  /**
   * What the list is filtered by: the search as typed, once typing pauses (120 ms, as
   * Calendar's search waits), and at once when it is cleared. Each key used to filter, sort
   * and redraw the whole book while the next key was already on its way.
   */
  const [query, setQuery] = useState("");
  useEffect(() => {
    if (!search.trim()) return setQuery(search);
    const timer = window.setTimeout(() => setQuery(search), 120);
    return () => window.clearTimeout(timer);
  }, [search]);
  const [openGuid, setOpenGuid] = useState<string | null>(null);
  /** In a narrow window, the person picked rather than the list — as on iPhone. */
  const [detail, setDetail] = useState(false);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useErrorToast(error, () => setError(null));
  const [confirm, confirmSheet] = useConfirm();
  // A pass that names the cards it changed has those alone read again (`patch`, below); one
  // that can't say moves `due`, and the book is read whole.
  const patch = useRef<(items: ItemChanges) => void>(() => {});
  const due = useItemChanges("contacts", (items) => patch.current(items));
  const arriving = useArriving("contacts");
  /** The card being written, or null while simply looking. */
  const [draft, setDraft] = useState<Contact | null>(null);
  /** Details whose label is being typed rather than picked, by their place on the card. */
  const [customAt, setCustomAt] = useState<Set<number>>(() => new Set());
  /** The photo sheet, open over the form. */
  const [photoSheet, setPhotoSheet] = useState(false);
  /** A picture chosen in the form, small, shown until iCloud has it; null once taken away. */
  const [draftPreview, setDraftPreview] = useState<string | null | undefined>(undefined);
  /** Name and work fields added to the form, besides those already holding something. */
  const [shownFields, setShownFields] = useState<Set<NameKey>>(() => new Set());
  const [addMenu, setAddMenu] = useState<MenuAt | null>(null);
  /** A detail just added takes the focus, once. */
  const [focusAt, setFocusAt] = useState<number | null>(null);
  /** A name field or the birthday just added takes the focus, once. */
  const [focusName, setFocusName] = useState<string | null>(null);
  /** Cards that look like one person, and whether they are what the pane shows. */
  const [dupes, setDupes] = useState<Duplicates[]>([]);
  const [showDupes, setShowDupes] = useState(false);
  /** The cards just made one, while their merge can still be undone. */
  const [lastMerge, setLastMerge] = useState<string[]>([]);
  /**
   * The card as the form opened it. Saving writes only what differs from it, over Apple's
   * card as it is then — so a change made on the phone while the form was open stays.
   */
  const draftBase = useRef<Contact | null>(null);
  /**
   * The open card's addresses part by part: as last read, or as just edited here — drawn at
   * once, and put back if Apple turns the change down.
   */
  const [addresses, setAddresses] = useState<{ guid: string; list: PostalAddress[] } | null>(null);
  /** Address writes go to Apple one after another; while any is out, a read does not undo it. */
  const addressQueue = useRef<Promise<unknown>>(Promise.resolve());
  const addressesOut = useRef(0);
  /** The addresses being written, and the list the form opened them from. */
  const [draftAddresses, setDraftAddresses] = useState<DraftAddress[]>([]);
  const addressBase = useRef<PostalAddress[]>([]);
  /** Addresses whose label is being typed, by their key. */
  const [addressCustom, setAddressCustom] = useState<Set<number>>(() => new Set());
  const addressKey = useRef(0);
  /** A just-added address takes the focus, once. */
  const [addedKey, setAddedKey] = useState<number | null>(null);
  const startAddresses = (list: PostalAddress[]) => {
    addressBase.current = list;
    setDraftAddresses(list.map((address, from) => ({ key: ++addressKey.current, from, address })));
    setAddressCustom(new Set());
    setAddedKey(null);
  };
  const resetForm = () => {
    setCustomAt(new Set());
    setDraftPreview(undefined);
    setShownFields(new Set());
    setFocusAt(null);
    setFocusName(null);
  };
  const startNew = () => {
    resetForm();
    setShowDupes(false);
    setDraft(blank());
    startAddresses([]);
  };
  const edit = (c: Contact) => {
    draftBase.current = c;
    setDraft({ ...c });
    resetForm();
    if (addresses?.guid === c.guid) startAddresses(addresses.list);
    else {
      startAddresses([]);
      contactsApi
        .addresses(c.guid)
        .then((list) => {
          if (draftBase.current === c) startAddresses(Array.isArray(list) ? list : []);
        })
        .catch(() => {});
    }
  };
  const [busy, setBusy] = useState(false);
  /** The detail whose label was just clicked to copy it, said for a moment. */
  const [copied, setCopied] = useState<string | null>(null);
  useEffect(() => {
    if (!copied) return undefined;
    const timer = window.setTimeout(() => setCopied(null), 1200);
    return () => window.clearTimeout(timer);
  }, [copied]);
  const [lists, setLists] = useState<ContactList[]>([]);
  /** Other accounts showing contacts, and their address books, each under its account. */
  const [accounts, setAccounts] = useState<DavAccount[]>([]);
  const [books, setBooks] = useState<DavBook[]>([]);
  // Read by an Undo that runs after the screen has moved on.
  const booksNow = useRef(books);
  useLayoutEffect(() => {
    booksNow.current = books;
  });
  /** Add Account, in the sidebar where the account's books will be: its form, if open. */
  const [addingAccount, setAddingAccount] = useState<"carddav" | "nextcloud" | null>(null);
  /** The menu of an account's heading: Refresh Now, Stop Showing Contacts. */
  const [accountMenu, setAccountMenu] = useState<(MenuAt & { account: DavAccount }) | null>(null);
  /** Whether the lists have been read once: until then an open list is not yet missing. */
  const [listsIn, setListsIn] = useState(false);
  /** Where Contacts was left (lib/place): that list, and that card open in it, once both are
   *  known to still be there. Read once; null once settled, either way. */
  const [place] = useState(() => keptPlace("contacts", isText));
  const left = useRef(place);
  /** The list being looked at, or ALL. */
  const [list, setList] = useState<string>(() => place?.container ?? ALL);
  // A contact found by the search across everything: shown, from All Contacts and with this
  // screen's own search cleared, so nothing here hides it.
  useReveal("contacts", (r) => {
    setList(ALL);
    setSearch("");
    setDraft(null);
    setOpenGuid(r.id);
    setDetail(true);
  });
  /** A list whose name is being typed: "new" for one not made yet. */
  const [naming, setNaming] = useState<string | null>(null);
  const [listMenu, setListMenu] = useState<(MenuAt & { list: ContactList }) | null>(null);
  /** A contact's menu: its actions, or — one step in — the lists it can go into. */
  const [contactMenu, setContactMenu] = useState<(MenuAt & { contact: Contact; lists: boolean }) | null>(null);
  /** The card that is this person's own. */
  const [me, setMe] = useState<string | null>(null);
  const meNow = useRef(me);
  useLayoutEffect(() => {
    meNow.current = me;
  });
  const [moreMenu, setMoreMenu] = useState<MenuAt | null>(null);
  /** A contact being deleted while a list is open: out of the list, or gone everywhere? */
  const [deleting, setDeleting] = useState<Contact | null>(null);
  /** The people being dragged onto a list — one, or everyone selected. */
  const [dragging, setDragging] = useState<string[] | null>(null);
  /** More than one person selected, as Command- and Shift-click select in Contacts. */
  const [picked, setPicked] = useState<string[]>([]);
  const [pickMenu, setPickMenu] = useState<MenuAt | null>(null);
  const [dropOn, setDropOn] = useState<string | null>(null);
  /** List writes go to Apple one after another, in the order they were made. */
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const rowsRef = useRef<HTMLUListElement | null>(null);
  /** The row for a person brought into view and given focus, as the arrows and the index do. */
  const showRow = (guid: string, focus: boolean) =>
    requestAnimationFrame(() => {
      const row = rowsRef.current?.querySelector<HTMLButtonElement>(`.contact-row[data-guid="${CSS.escape(guid)}"]`);
      row?.scrollIntoView({ block: "nearest" });
      if (focus) row?.focus({ preventScroll: true });
    });

  /** Cards saved here and not yet at Apple, and any Apple turned down. */
  const outbox = useOutbox("contacts");
  const tickDue = outbox.tick;
  /**
   * Saves and deletes still on their way into the library, laid over every read until they
   * land. Without them a read finishing mid-write (a pass storing, or a pass's cards being
   * patched in) put the library's older copy back: an edit flashed back, a deleted card
   * reappeared, and a new card vanished, which moved the selection to the first contact so
   * the card was never opened once it was saved.
   */
  const { hold, over } = usePending<Contact>();
  /** Each read is numbered: one overtaken by a later one never draws. */
  const reads = useRef(0);
  /** Whole reads on their way: a pass's cards landing meanwhile are read whole too (`patch`). */
  const reading = useRef(0);
  /** The whole book; the search filters it in the window (contacts/search). */
  const read = useCallback(async () => {
    const mine = ++reads.current;
    reading.current += 1;
    const found = await api.contactsList(null).finally(() => {
      reading.current -= 1;
    });
    if (mine !== reads.current) return;
    // Each card unchanged keeps its row as it was (lib/same).
    setContacts((was) => keepSame(was, over(Array.isArray(found) ? found : []), (c) => c.guid));
    setLoaded(true);
  }, [over]);
  /** The book as last drawn, for a handler that runs after awaiting something. */
  const shownBook = useRef(contacts);
  useLayoutEffect(() => {
    shownBook.current = contacts;
  });
  /** Moves when the open card was among those a pass changed: its addresses are read again. */
  const [cardRead, setCardRead] = useState(0);

  // The library is the only thing this screen reads. `revision` ticks whenever a refresh
  // finishes — pressed or on the timer — so a change made on the phone lands here without
  // this screen knowing anything about the network.
  useEffect(() => {
    let cancelled = false;
    read().catch((e) => {
      if (!cancelled) {
        setError(messageOf(e));
        setLoaded(true);
      }
    });
    return () => {
      cancelled = true;
    };
    // Not on a key typed: the search filters the book already here. `outbox.tick`: a card
    // sent, or turned down, changes what the library holds.
  }, [read, due, tickDue]);

  /** List changes made here that Apple has not answered yet, each laid over every read. */
  const pendingLists = useRef<((lists: ContactList[]) => ContactList[])[]>([]);
  const readLists = useCallback(async () => {
    const [found, mine, davAccounts, davBooks] = await Promise.all([
      api.contactLists(),
      api.contactMe(),
      davApi.list().catch(() => [] as DavAccount[]),
      davApi.books().catch(() => [] as DavBook[]),
    ]);
    setAccounts(Array.isArray(davAccounts) ? davAccounts : []);
    setBooks(Array.isArray(davBooks) ? davBooks : []);
    // What Apple holds, with the changes still on their way laid over it: a read made when an
    // earlier change was answered dropped a later one from the column (a new list vanished
    // until its own answer came, most of a second later).
    setLists(pendingLists.current.reduce((ls, change) => change(ls), Array.isArray(found) ? found : []));
    setListsIn(true);
    setMe(typeof mine === "string" ? mine : null);
  }, []);

  /** The open list and its order as last drawn, for Export, which hands them on to be written:
   *  read from here, the lists drawn stay the compiler's to keep from one draw to the next. */
  const drawnLists = useRef<{ inList: Contact[]; sorted: Contact[] }>({ inList: [], sorted: [] });
  /** People out as a vCard, named as icloud.com names the file. */
  const exportCards = async (people: Contact[], label?: string) => {
    if (people.length === 0) return;
    const name =
      people.length === 1 ? displayName(people[0])
      : people.length === 2 ? `${displayName(people[0])} and ${displayName(people[1])}`
      : label ?? "iCloud vCards";
    try {
      const path = await api.contactsExport(people.map((c) => c.guid), `${name}.vcf`);
      toastSaved(path);
    } catch (e) {
      setError(messageOf(e));
    }
  };
  /**
   * Export All Contacts, or the open list: everyone in it, whatever the search shows. With a
   * search typed it exported only the people found, under the whole book's name.
   */
  const exportWhole = async () => {
    const { inList, sorted } = drawnLists.current;
    await exportCards(query.trim() ? sortedContacts(inList, sortOrder) : sorted, openList?.name);
  };
  const importCards = async () => {
    await (async () => {
      // Any number of files at once, vCard or a CSV exported from Google Contacts or Outlook.
      const paths =
        (await pickOpen({
          multiple: true,
          title: t("contacts.importTitle"),
          filters: [{ name: t("contacts.title"), extensions: ["vcf", "vcard", "csv"] }],
        })) ?? [];
      if (paths.length === 0) return;
      setBusy(true);
      const [added, failed, known] = await api.contactsImport(paths);
      await Promise.all([read(), readLists()]);
      toast(
        [
          t(`contacts.imported${plural(added)}`, { count: added }),
          known ? t(`contacts.importKnown${plural(known)}`, { count: known }) : "",
          failed ? t(`contacts.importFailed${plural(failed)}`, { count: failed }) : "",
        ]
          .filter(Boolean)
          .join(" "),
      );
    })()
      .catch((e: unknown) => setError(messageOf(e)))
      .finally(() => setBusy(false));
  };
  const makeMine = async (c: Contact) => {
    const was = me;
    setMe(c.guid);
    try {
      await api.contactSetMe(c.guid);
    } catch (e) {
      setMe(was);
      setError(messageOf(e));
    }
  };
  useEffect(() => {
    readLists().catch((e) => {
      setError(messageOf(e));
      // No lists to open: the one Contacts was left in is not waited on.
      setListsIn(true);
    });
  }, [readLists, due]);

  const readDupes = useCallback(async () => {
    const found = await api.contactsDuplicates();
    setDupes(Array.isArray(found) ? found : []);
  }, []);
  useEffect(() => {
    readDupes().catch(() => {});
  }, [readDupes, due, tickDue]);
  /**
   * A pass that named the cards it changed: those alone are read and put in their places, and
   * every other row is left as it is. It used to read the whole book again for one card edited
   * on the phone — every card, every number — and compare each row. With a read of the whole
   * book already on its way, the book is read whole instead: that read decides who shows.
   */
  useLayoutEffect(() => {
    patch.current = (items: ItemChanges) => {
      const ids = [...items.added, ...items.changed];
      const next = () => {
        readDupes().catch(() => {});
        if (openGuid && (ids.includes(openGuid) || items.removed.includes(openGuid))) setCardRead((n) => n + 1);
      };
      if (reading.current > 0 || !loaded) {
        read().then(next, () => {});
        return;
      }
      const before = reads.current;
      (ids.length ? contactsApi.get(ids) : Promise.resolve([] as Contact[]))
        .then((found) => {
          // A whole read started since has every card as it is now.
          if (before !== reads.current) return;
          const fresh = new Map((Array.isArray(found) ? found : []).map((c) => [c.guid, c]));
          // Named but not found: gone since, as a removal is.
          const gone = new Set([...items.removed, ...ids.filter((id) => !fresh.has(id))]);
          setContacts((was) => {
            const placed = new Set<string>();
            const kept = was
              .filter((c) => !gone.has(c.guid))
              .map((c) => {
                const now = fresh.get(c.guid);
                if (!now) return c;
                placed.add(c.guid);
                return now;
              });
            const added = [...fresh.values()].filter((c) => !placed.has(c.guid));
            return over(added.length ? [...kept, ...added] : kept);
          });
          next();
        })
        .catch(() => read().then(next, () => {}));
    };
  });

  /** Everyone by id, for the duplicates view to draw from. */
  const byGuid = useMemo(() => new Map(contacts.map((c) => [c.guid, c])), [contacts]);

  /**
   * Cards made one: shown at once, sent shortly after (contacts_merge.rs), and undoable until
   * they are. Merging a group the view shows goes on with the rest; the last shows the card.
   */
  const undoMerge = useCallback(async (kept: string[]) => {
    const undone = await Promise.all(kept.map((k) => api.contactsMergeUndo(k).catch(() => false)));
    setLastMerge([]);
    await Promise.all([read(), readLists(), readDupes()]).catch(() => {});
    if (undone.every(Boolean)) toast({ message: t("contacts.mergeUndone"), tone: "done" });
    else toast({ message: "iCloud already has this merge, so the cards stay merged.", tone: "error" });
  }, [read, readLists, readDupes, t]);
  /** Merged, with Undo; answers the cards each group became. */
  const mergeGroups = async (groups: Duplicates[]): Promise<string[]> => {
    if (groups.length === 0) return [];
    const name = (g: Duplicates) => {
      const people = g.guids.map((id) => byGuid.get(id)).filter((c): c is Contact => !!c);
      return people.map(displayName).find((n) => /\p{L}/u.test(n)) ?? "this person";
    };
    setBusy(true);
    setError(null);
    const kept: string[] = [];
    await (async () => {
      for (const g of groups) kept.push(await api.contactsMerge(g.guids));
    })().catch((e: unknown) => setError(messageOf(e)));
    setBusy(false);
    await Promise.all([read(), readLists(), readDupes()]).catch(() => {});
    if (kept.length === 0) return kept;
    setLastMerge(kept);
    const left = dupes.length - groups.length;
    if (left <= 0) {
      setShowDupes(false);
      setOpenGuid(kept[0]);
    }
    toast({
      message: groups.length === 1
        ? t("contacts.mergedOne", { count: groups[0].guids.length, name: name(groups[0]) })
        : t("contacts.mergedMany", { count: groups.length }),
      tone: "done",
      duration: 10000,
      action: { label: t("contacts.undo"), run: () => void undoMerge(kept) },
    });
    return kept;
  };
  // A list deleted elsewhere is not left open, empty, with nothing to say why.
  // The list Contacts was left in, deleted since, is one of these: All Contacts instead.
  // So is All iCloud with no other account, and another account's book gone.
  const listKnown =
    list === ALL || lists.some((l) => l.guid === list) || books.some((b) => b.guid === list) || (list === ICLOUD && books.length > 0);
  useEffect(() => {
    if (listsIn && !listKnown) setList(ALL);
  }, [listsIn, listKnown]);

  // The open card's addresses, part by part — read again whenever the library may have moved,
  // unless a change of this screen's own is still on its way to Apple.
  useEffect(() => {
    if (!openGuid || openGuid.startsWith("pending-")) return undefined;
    let cancelled = false;
    if (addressesOut.current === 0)
      contactsApi
        .addresses(openGuid)
        .then((list) => {
          if (!cancelled && addressesOut.current === 0) setAddresses({ guid: openGuid, list: Array.isArray(list) ? list : [] });
        })
        .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [openGuid, due, tickDue, cardRead]);

  /**
   * Address edits: drawn at once, then sent. Turned down, the list goes back to what it was,
   * then to what Apple holds, and a toast says so with the way to try again.
   */
  const sendAddresses = useCallback(
    (guid: string, base: PostalAddress[], edits: AddressEdit[], after: PostalAddress[]) => {
      function send() {
        setAddresses({ guid, list: after });
        addressesOut.current += 1;
        addressQueue.current = addressQueue.current.then(() =>
          contactsApi
            .addressEdit(guid, base, edits)
            .then(
              (written) => {
                if (Array.isArray(written)) setAddresses((cur) => (cur?.guid === guid ? { guid, list: written } : cur));
                read().catch(() => {});
              },
              async (e: unknown) => {
                setAddresses((cur) => (cur?.guid === guid ? { guid, list: base } : cur));
                toast({
                  message: t("contacts.addressNotSaved", { why: messageOf(e) }),
                  tone: "error",
                  action: { label: t("contacts.tryAgain"), run: send },
                });
                const held = await contactsApi.addresses(guid).catch(() => null);
                if (Array.isArray(held)) setAddresses((cur) => (cur?.guid === guid ? { guid, list: held } : cur));
              },
            )
            .finally(() => {
              addressesOut.current -= 1;
            }),
        );
      }
      send();
    },
    [read, t],
  );

  /** Everyone, or the people in the open list, whatever the search. */
  const inList = useMemo(() => {
    if (list === ALL) return contacts;
    if (list === ICLOUD) return contacts.filter((c) => isICloud(c.guid));
    if (list.startsWith(DAV_PREFIX)) return contacts.filter((c) => inBook(c.guid, list));
    const members = new Set((lists.find((l) => l.guid === list)?.members ?? []).map((m) => m.toUpperCase()));
    return contacts.filter((c) => members.has(c.guid.toUpperCase()));
  }, [contacts, lists, list]);
  /** Who shows: those of them the search finds. */
  const shown = useMemo(() => searchBook(inList, query), [inList, query]);

  useEffect(() => {
    // The card Contacts was left on, once the book and its lists are in (and a list deleted
    // since has gone back to All): until then the list shown is not yet the one to look in.
    const was = left.current;
    if (was && !(loaded && listsIn && listKnown)) return;
    left.current = null;
    if (shown.length === 0) return setOpenGuid(null);
    const wanted = was?.item ?? null;
    // The first in the list's order, found without sorting everyone a second time.
    setOpenGuid((current) =>
      current && shown.some((c) => c.guid === current)
        ? current
        : wanted && shown.some((c) => c.guid === wanted) ? wanted : firstContact(shown, sortOrder)!.guid
    );
  }, [shown, loaded, listsIn, listKnown, sortOrder]);

  // Where Contacts is now, kept for the next time it opens — once where it was left is settled.
  useEffect(() => {
    if (!loaded || left.current) return;
    keepPlace("contacts", { container: list, item: openGuid });
  }, [loaded, list, openGuid]);

  /**
   * A change to a list: drawn at once, then sent. When Apple says no, the lists are read
   * back as Apple holds them, so nothing stays on screen that did not happen.
   */
  const changeList = useCallback(
    (
      predict: (lists: ContactList[]) => ContactList[],
      change: Parameters<typeof api.contactListWrite>[0],
      // Sent only once this has settled: a card made here a moment ago is put in a list once
      // Apple has the card, never before it exists there. Shown in the list meanwhile.
      after?: Promise<unknown>,
    ) => {
      setLists(predict);
      setError(null);
      pendingLists.current.push(predict);
      const settled = () => {
        pendingLists.current = pendingLists.current.filter((p) => p !== predict);
      };
      const send = () => {
        const sent = queue.current.then(() =>
          api
            .contactListWrite(change)
            .then(async (guid) => {
              settled();
              await readLists();
              return guid;
            })
            .catch(async (e: unknown) => {
              settled();
              setError(messageOf(e));
              await readLists().catch(() => {});
              return null;
            }),
        );
        queue.current = sent;
        return sent;
      };
      return after ? after.then(send, send) : send();
    },
    [readLists]
  );

  const createList = useCallback(
    async (name: string, members: string[] = []) => {
      const title = name.trim() || t("contacts.untitledList");
      const standIn = `pending-list-${Date.now()}`;
      const guid = await changeList(
        (ls) => [...ls, { guid: standIn, name: title, members, etag: null }],
        { name: title, add: members }
      );
      if (guid) setList((current) => (current === standIn ? guid : current));
      else setList((current) => (current === standIn ? ALL : current));
    },
    [changeList, t]
  );
  const renameList = (l: ContactList, name: string) => {
    setNaming(null);
    const title = name.trim();
    if (!title || title === l.name) return;
    void changeList((ls) => ls.map((x) => (x.guid === l.guid ? { ...x, name: title } : x)), { guid: l.guid, name: title });
  };
  const deleteList = (l: ContactList) => {
    // icloud.com's own words for it.
    void confirm({
      title: t("contacts.deleteListTitle", { name: l.name }),
      body: t("ui.thisListWillBeDeletedFromEveryDeviceTheContactsI"),
      action: t("contacts.delete"),
      danger: true,
      symbol: "trash",
    }).then((sure) => {
      if (!sure) return;
      if (list === l.guid) setList(ALL);
      void changeList((ls) => ls.filter((x) => x.guid !== l.guid), { guid: l.guid, delete: true });
    });
  };
  const addToList = (l: ContactList, people: string[]) => {
    const fresh = people.filter((p) => !l.members.some((m) => m.toUpperCase() === p.toUpperCase()));
    if (fresh.length === 0) return;
    void changeList(
      (ls) => ls.map((x) => (x.guid === l.guid ? { ...x, members: [...x.members, ...fresh] } : x)),
      { guid: l.guid, add: fresh }
    );
  };
  const removeFromList = (l: ContactList, people: string[]) => {
    const gone = new Set(people.map((p) => p.toUpperCase()));
    void changeList(
      (ls) => ls.map((x) => (x.guid === l.guid ? { ...x, members: x.members.filter((m) => !gone.has(m.toUpperCase())) } : x)),
      { guid: l.guid, remove: people }
    );
  };
  const openList = lists.find((l) => l.guid === list) ?? null;
  /** Accounts other than iCloud whose contacts show here. */
  const showing = accounts.filter((a) => a.cardHome && books.some((b) => b.account === a.id));
  const accountAdded = (a: DavAccount) => {
    setAddingAccount(null);
    toast(t("calendar.addedCalendar", { title: a.title }));
    Promise.all([read(), readLists()]).catch((e) => setError(messageOf(e)));
  };
  /** An account's cards leave this computer; nothing is deleted on its server. */
  const stopShowing = (a: DavAccount) => {
    void confirm({
      title: t("contacts.stopShowingTitle", { title: a.title }),
      body: t("contacts.stopShowingBody"),
      action: t("contacts.stopShowing"),
      danger: true,
    }).then((sure) => {
      if (!sure) return;
      if (list.startsWith(`${DAV_PREFIX}${a.id}:`)) setList(ALL);
      setContacts((all) => all.filter((c) => !c.guid.startsWith(`${DAV_PREFIX}${a.id}:`)));
      setBooks((bs) => bs.filter((b) => b.account !== a.id));
      davApi.hideContacts(a.id).then(() => Promise.all([read(), readLists()]), (e: unknown) => setError(messageOf(e)));
    });
  };
  /** The address book open, where one of another account's is. */
  const openBook = books.find((b) => b.guid === list) ?? null;

  /** What a contact's menu offers — the same whether opened by right-click or the card. */
  const contactEntries = (c: Contact, choosingList: boolean): MenuEntry[] => {
    if (choosingList) {
      const into = lists.filter((l) => !l.guid.startsWith("pending-") && !l.members.some((m) => m.toUpperCase() === c.guid.toUpperCase()));
      return [
        ...into.map((l) => ({ label: l.name, run: () => addToList(l, [c.guid]) })),
        ...(into.length ? [null] : []),
        { label: t("contacts.newList"), run: () => void createList(t("contacts.untitledList"), [c.guid]) },
      ];
    }
    const own = isICloud(c.guid);
    return [
      // A submenu of the lists, beside the line, as Contacts on the Mac has it.
      ...(own ? [{ label: t("contacts.addToList"), submenu: contactEntries(c, true) }] : []),
      ...(openList ? [{ label: t("contacts.removeFromNamedList", { name: openList.name }), run: () => removeFromList(openList, [c.guid]) }] : []),
      ...(own ? [null] : []),
      { label: t("contacts.editContact"), run: () => { setOpenGuid(c.guid); edit(c); } },
      ...(me === c.guid || !own ? [] : [{ label: t("contacts.makeMine"), run: () => void makeMine(c) }]),
      { label: t("contacts.exportVcard"), run: () => void exportCards([c]) },
      { label: t("contacts.deleteContact"), danger: true, run: () => {
        askDelete(c);
      } },
    ];
  };

  /** After a write lands in the library: the book and the lists as it now holds them — a
   * deleted card leaves every list it was in — and who looks like whom. */
  const settleWrite = useCallback(() => {
    Promise.all([read(), readLists()]).catch((e) => setError(messageOf(e)));
    readDupes().catch(() => {});
  }, [read, readLists, readDupes]);

  const saveDraft = async () => {
    if (!draft) return;
    // A birthday added and left empty is none.
    const saving = { ...draft, birthday: draft.birthday || null };
    // Addresses are written part by part on their own; the rest of the card only if it changed.
    // A new card's go as additions, queued behind the card itself.
    const base = addressBase.current;
    const edits = addressEdits(base, draftAddresses);
    const after = predicted(base, draftAddresses);
    const cardChanged = !saving.guid || JSON.stringify(saving) !== JSON.stringify(draftBase.current);
    if (!cardChanged) {
      setDraft(null);
      if (edits.length) sendAddresses(saving.guid, base, edits, after);
      return;
    }
    // Shown at once as saved — the form put away, the card in the list and open — as every
    // write here is: the library takes it behind (it can wait out a pass storing, seconds on a
    // first sync of Photos), and Apple after that. Turned down, the card goes back to what it
    // was and the form comes back as it was being written, so nothing typed is lost.
    const was = draftBase.current;
    const stand: Contact = saving.guid ? saving : { ...saving, guid: `pending-card-${Date.now()}` };
    const predict = (all: Contact[]) =>
      saving.guid ? all.map((c) => (c.guid === saving.guid ? stand : c)) : all.some((c) => c.guid === stand.guid) ? all : [...all, stand];
    setContacts(predict);
    // Kept over any read until the library has it; let go just before the read that confirms it.
    const release = hold(predict);
    setDraft(null);
    setPicked([]);
    setShowDupes(false);
    setOpenGuid(stand.guid);
    setError(null);
    if (edits.length && saving.guid) setAddresses({ guid: saving.guid, list: after });
    // A new card made with another account's book open goes into that book.
    const book = !saving.guid && list.startsWith(DAV_PREFIX) ? list : null;
    const saved = await api.contactSave(saving, saving.guid ? was : null, book).then(
      (id) => ({ id }),
      (e: unknown) => ({ failed: e }),
    );
    if ("failed" in saved) {
      release();
      setContacts((all) =>
        saving.guid && was ? all.map((c) => (c.guid === saving.guid ? was : c)) : all.filter((c) => c.guid !== stand.guid),
      );
      if (edits.length && saving.guid) setAddresses({ guid: saving.guid, list: base });
      draftBase.current = was;
      setDraft(saving);
      setOpenGuid((cur) => (cur === stand.guid ? saving.guid || null : cur));
      setError(messageOf(saved.failed));
      return;
    }
    const guid = saved.id;
    // The stand-in takes the id the card will keep, so the row and the selection stay put.
    if (!saving.guid) {
      setContacts((all) => all.map((c) => (c.guid === stand.guid ? { ...stand, guid } : c)));
      setOpenGuid((cur) => (cur === stand.guid ? guid : cur));
    }
    release();
    settleWrite();
    if (edits.length) sendAddresses(guid, base, edits, after);
  };
  // An existing card being edited is kept when Skykeep quits, signs out or the window really
  // closes (lib/flush.ts), as Contacts on a Mac keeps it: what was typed is saved as Done saves
  // it. A new card not yet saved stays unsaved: nothing is made that wasn't asked for.
  const saveDraftNow = useRef<(() => Promise<void>) | null>(null);
  const editingCard = useRef(false);
  useEffect(() => {
    saveDraftNow.current = saveDraft;
    editingCard.current = Boolean(draft?.guid);
  });
  useEffect(
    () =>
      onFlush(() => {
        if (editingCard.current) return saveDraftNow.current?.();
      }),
    [],
  );

  /**
   * Cards made here (put back by Undo) that Apple does not have yet, each with what waits on
   * it: a list can only name a card Apple already holds. Asked of the outbox when the card is
   * saved (it may have gone already) and after every pass of sending.
   */
  const reaching = useRef(new Map<string, () => void>());
  const checkReached = useCallback(() => {
    if (reaching.current.size === 0) return;
    api.outboxStatus().then(
      (s) => {
        const held = new Set([...(s?.waiting ?? []), ...(s?.refused ?? [])].filter((w) => w.service === "contacts").map((w) => w.record));
        for (const [guid, done] of reaching.current) {
          if (held.has(guid)) continue;
          reaching.current.delete(guid);
          done();
        }
      },
      () => {},
    );
  }, []);
  useEffect(checkReached, [outbox.tick, checkReached]);
  const reached = (guid: string) => {
    const at = new Promise<void>((done) => reaching.current.set(guid, done));
    checkReached();
    return at;
  };

  /**
   * Undo of a delete. iCloud keeps no Recently Deleted for cards, so each is made again, as
   * it was (its picture aside, which only Apple holds whole), and comes back at once, open, in
   * the lists it was in, with its addresses part by part. A new card has a new id: the stand-in
   * shown meanwhile takes it, and the selection with it.
   */
  const restoreContacts = async (u: ContactsDeleted) => {
    // A delete still on its way into the library is let finish first, so the card made again
    // never sits beside the one going.
    await u.done;
    if (u.went.length === 0) return;
    setError(null);
    const made = Date.now();
    const stands = u.went.map((x, i): Contact => ({ ...x.card, guid: `pending-card-${made}-${i}`, etag: null, photoUrl: null, photoSignature: null, photoCrop: null }));
    const ids = new Set(stands.map((c) => c.guid));
    const predict = (all: Contact[]) => [...all.filter((c) => !ids.has(c.guid)), ...stands];
    setContacts(predict);
    const release = hold(predict);
    setDraft(null);
    setPicked(stands.length > 1 ? stands.map((c) => c.guid) : []);
    setOpenGuid(stands[0].guid);
    showRow(stands[0].guid, true);
    let why: unknown = null;
    for (const [i, x] of u.went.entries()) {
      const stand = stands[i];
      // Made again in the book it was deleted from: another account's card back into that
      // account's book, never into iCloud.
      const book = isICloud(x.card.guid) ? null : (booksNow.current.find((b) => inBook(x.card.guid, b.guid))?.guid ?? null);
      const guid = await api.contactSave({ ...stand, guid: "" }, null, book).catch((e: unknown) => {
        why = e;
        return null;
      });
      if (guid === null) {
        setContacts((all) => all.filter((c) => c.guid !== stand.guid));
        continue;
      }
      setContacts((all) => all.map((c) => (c.guid === stand.guid ? { ...stand, guid } : c)));
      setOpenGuid((cur) => (cur === stand.guid ? guid : cur));
      setPicked((was) => was.map((g) => (g === stand.guid ? guid : g)));
      if (x.addresses?.length) sendAddresses(guid, [], x.addresses.map((address) => ({ op: "add", address })), x.addresses);
      if (x.lists.length) {
        const there = reached(guid);
        for (const l of x.lists) {
          void changeList(
            (ls) => ls.map((y) => (y.guid === l && !y.members.includes(guid) ? { ...y, members: [...y.members, guid] } : y)),
            { guid: l, add: [guid] },
            there,
          );
        }
      }
    }
    release();
    if (why) setError(messageOf(why));
    settleWrite();
  };
  const undo = useUndoDelete(restoreContacts, { editing: () => draft !== null });
  const listsNow = useRef(lists);
  useLayoutEffect(() => {
    listsNow.current = lists;
  });

  /**
   * Deleting a person is not something to discover by accident. Inside a list, icloud.com
   * asks whether the card goes or only its place in the list — the same here.
   */
  const askDelete = (c: Contact) => {
    if (openList) setDeleting(c);
    else
      void confirm({ title: t("contacts.deleteOneTitle", { name: displayName(c) }), body: t("contacts.deleteOneBody"), action: t("contacts.delete"), danger: true, symbol: "trash" }).then(
        (sure) => sure && void removeContact(c.guid),
      );
  };

  /**
   * Cards deleted: gone from the list at once, then from the library and Apple behind. Any the
   * library turns down come back where they were, and say why.
   */
  const removeContacts = useCallback(
    async (guids: string[]) => {
      const going = new Set(guids);
      const gone = shownBook.current.filter((c) => going.has(c.guid));
      const predict = (all: Contact[]) => all.filter((c) => !going.has(c.guid));
      setContacts(predict);
      // Kept gone over any read until the library has let them go.
      const release = hold(predict);
      setDraft((d) => (d && going.has(d.guid) ? null : d));
      setError(null);
      // Undo, from the moment they leave: each card as it was and the lists it was in. Its
      // addresses part by part are read just before it goes, since the card alone holds only
      // their lines.
      let finished = () => {};
      const step: ContactsDeleted = {
        went: gone.map((card) => ({
          card,
          lists: listsNow.current.filter((l) => l.members.some((m) => m.toUpperCase() === card.guid.toUpperCase())).map((l) => l.guid),
          addresses: null,
        })),
        done: new Promise((done) => (finished = done)),
      };
      // Offered only where the card can come back whole: Apple alone keeps a card's full
      // picture (Skykeep holds only the cropped face), and My Card is Apple's to assign. Undone,
      // either would come back short of what was deleted, so those keep the confirmation alone.
      const whole = gone.every((c) => !c.photoUrl && c.guid.toUpperCase() !== meNow.current?.toUpperCase());
      if (gone.length && whole) {
        undo.offer(
          step,
          gone.length === 1 ? t("contacts.deletedNamed", { name: displayName(gone[0]) }) : t(`contacts.deleted${plural(gone.length)}`, { count: gone.length }),
        );
      }
      const kept: string[] = [];
      let why: unknown = null;
      for (const guid of guids) {
        const keeping = step.went.find((x) => x.card.guid === guid);
        if (keeping?.card.methods.some((m) => m.kind === "address")) {
          keeping.addresses = await contactsApi.addresses(guid).catch(() => null);
        }
        await api.contactDelete(guid).catch((e: unknown) => {
          kept.push(guid);
          why = e;
        });
      }
      release();
      step.went = step.went.filter((x) => !kept.includes(x.card.guid));
      if (step.went.length === 0) undo.forget(step);
      finished();
      if (kept.length) {
        const back = gone.filter((c) => kept.includes(c.guid));
        setContacts((all) => [...all.filter((c) => !kept.includes(c.guid)), ...back]);
        setError(messageOf(why));
      }
      settleWrite();
    },
    [settleWrite, hold, undo, plural, t]
  );
  const removeContact = useCallback((guid: string) => removeContacts([guid]), [removeContacts]);

  /** Editing a method in the draft, by position. */
  const editMethod = (index: number, patch: Partial<ContactMethod>) =>
    setDraft((d) =>
      d
        ? {
            ...d,
            methods: d.methods.map((m, i) => (i === index ? { ...m, ...patch } : m)),
          }
        : d
    );

  const open = useMemo(
    () => contacts.find((c) => c.guid === openGuid) ?? null,
    [contacts, openGuid]
  );
  /** The open card's addresses part by part, once read; until then the lines Apple formatted. */
  const structured = open && addresses?.guid === open.guid ? addresses.list : null;
  // Who is still here of those picked — a search or a list change narrows them.
  const pickedPeople = useMemo(() => {
    const chosen = new Set(picked);
    return sortedContacts(shown.filter((c) => chosen.has(c.guid)), sortOrder);
  }, [shown, picked, sortOrder]);
  const multi = pickedPeople.length > 1;
  /** Who is selected — everyone picked, or the open card — told to the list's rows one by one. */
  const chosen = useChosen(multi ? picked : openGuid ? [openGuid] : []);
  /** How many of each list's people are here, counted once per change rather than per render. */
  const listCounts = useMemo(() => {
    const here = new Set(searchBook(contacts, query).map((c) => c.guid.toUpperCase()));
    return new Map(lists.map((l) => [l.guid, l.members.filter((m) => here.has(m.toUpperCase())).length]));
  }, [contacts, lists, query]);
  const removeMany = async (people: Contact[]) => {
    const sure = await confirm({
      title: t("contacts.deleteManyTitle", { count: people.length }),
      body: t("contacts.deleteManyBody"),
      action: t("contacts.delete"),
      danger: true,
      symbol: "trash",
    });
    if (!sure) return;
    setPicked([]);
    await removeContacts(people.map((c) => c.guid));
  };

  /**
   * Sorted once per change to who is shown, not on every render: typing in the card's form
   * re-sorted the whole address book with each key, and redrew every row with it.
   */
  const sorted = useMemo(() => sortedContacts(shown, sortOrder), [shown, sortOrder]);
  /** Each person's letter, worked out once per list rather than twice per row per render. */
  const lettered = useMemo(() => {
    const letters = sorted.map((c) => letterOf(c, sortOrder));
    return sorted.map((c, i) => ({ contact: c, letter: letters[i], starts: i === 0 || letters[i] !== letters[i - 1] }));
  }, [sorted, sortOrder]);
  useLayoutEffect(() => {
    drawnLists.current = { inList, sorted };
  });
  /** The row a drag began on, drawn wherever the list scrolls so its drag ends where it began. */
  const [dragFrom, setDragFrom] = useState<string | null>(null);
  // Only the rows in view are drawn (lib/windowed). A row under its letter is one line with it,
  // a line of its own height; the open card's row and the dragged one are drawn wherever the
  // list is, for the arrows and the drag.
  const lines = useMemo(() => {
    const kinds = new Uint8Array(lettered.length);
    const heads: number[] = [];
    const at = new Map<string, number>();
    lettered.forEach((r, i) => {
      if (r.starts) (kinds[i] = 1), heads.push(i);
      at.set(r.contact.guid, i);
    });
    return { kinds, heads, at };
  }, [lettered]);
  const openLine = openGuid ? lines.at.get(openGuid) ?? -1 : -1;
  const dragLine = dragFrom ? lines.at.get(dragFrom) ?? -1 : -1;
  const keepLines = useMemo(() => [openLine, dragLine], [openLine, dragLine]);
  const { parts, scrollToLine } = useWindowed(rowsRef, {
    count: lettered.length,
    kinds: lines.kinds,
    heads: lines.heads,
    estimate: [38, 70],
    keep: keepLines,
  });
  // A card made on the phone, landing in the list on screen, fades in (lib/arrival).
  const contactIds = useMemo(() => contacts.map((c) => c.guid), [contacts]);
  useArrivals(rowsRef, contactIds, `${list}\u0000${query.trim()}`, outbox.waiting.size > 0);
  const [listFocused, setListFocused] = useState(false);
  const searchRef = useRef<HTMLInputElement | null>(null);

  /**
   * What a row does, as one object that never changes, so a row is redrawn only when what it
   * shows changes — with a long address book, a click redrew every row in it. The handlers
   * read the selection as it is at the moment they run.
   */
  const latest = useRef<{ picked: string[]; openGuid: string | null; sorted: Contact[] }>({ picked: [], openGuid: null, sorted: [] });
  useLayoutEffect(() => {
    latest.current = { picked, openGuid, sorted };
  });
  const rowActions = useMemo<RowActions>(
    () => ({
      click: (contact, e) => {
        const { picked, openGuid, sorted } = latest.current;
        if (e.metaKey || e.ctrlKey) {
          // Command/Ctrl-click adds or takes away one, keeping the rest.
          const base = picked.length ? picked : openGuid ? [openGuid] : [];
          const next = base.includes(contact.guid) ? base.filter((g) => g !== contact.guid) : [...base, contact.guid];
          setPicked(next.length > 1 ? next : []);
          if (next.length === 1) setOpenGuid(next[0]);
          return;
        }
        if (e.shiftKey && openGuid) {
          // Shift-click takes everyone between the last picked and this one.
          const order = sorted.map((c) => c.guid);
          const [a, z] = [order.indexOf(openGuid), order.indexOf(contact.guid)].sort((x, y) => x - y);
          if (a >= 0) {
            const range = order.slice(a, z + 1);
            setPicked(range.length > 1 ? range : []);
            return;
          }
        }
        setPicked((was) => (was.length ? [] : was));
        setShowDupes(false);
        setOpenGuid(contact.guid);
        setDetail(true);
      },
      dragStart: (contact, e) => {
        const { picked } = latest.current;
        e.dataTransfer.effectAllowed = "copy";
        e.dataTransfer.setData("text/plain", displayName(contact));
        const carried = picked.includes(contact.guid) ? picked : [contact.guid];
        carryLabel(e, displayName(contact), carried.length);
        setDragging(carried);
        setDragFrom(contact.guid);
      },
      dragEnd: () => {
        setDragging(null);
        setDragFrom(null);
        setDropOn(null);
      },
      menu: (contact, e) => {
        e.preventDefault();
        setOpenGuid(contact.guid);
        setContactMenu({ x: e.clientX, y: e.clientY, alignRight: false, contact, lists: false });
      },
    }),
    // Setters, which never change: listed because the React Compiler checks this memo against
    // what it reads, and cannot tell these two are setters.
    [setPicked, setContactMenu],
  );

  /** The letters the shown names begin with, for the index down the list's edge. */
  const letters = useMemo(() => lettered.filter((r) => r.starts).map((r) => r.letter), [lettered]);
  /** The index earns its column only when the list is longer than the window shows. */
  const [overflowing, setOverflowing] = useState(false);
  useEffect(() => {
    const list = rowsRef.current;
    if (!list || typeof ResizeObserver === "undefined") return undefined;
    const measure = () => setOverflowing(list.scrollHeight > list.clientHeight + 1);
    measure();
    const watch = new ResizeObserver(measure);
    watch.observe(list);
    return () => watch.disconnect();
  }, [sorted]);
  const jumpTo = (letter: string) => {
    const line = lettered.findIndex((r) => r.starts && r.letter === letter);
    if (line >= 0) scrollToLine(line);
  };

  // The keys Contacts on the Mac answers (Ctrl in place of Command here): ⌘N a new card, ⇧⌘N
  // a new list, ⌘F the search, ⌘L edits the card, the arrows walk the list — Shift with them
  // widens the selection — Return edits the card, Delete deletes it, and Escape leaves a card
  // being written unsaved.
  const listsColumn = useRef<HTMLElement | null>(null);
  const keys = useEffectEvent((e: KeyboardEvent) => {
    // Keys an input method is still composing with are its own: Return confirming a candidate
    // in the search opened the first match, Escape cancelling one left the card being written.
    if (e.defaultPrevented || composing(e)) return;
    // A menu, a picker's list or a sheet open over the screen has the keys to itself.
    if (overlayOpen()) return;
    const target = e.target as HTMLElement | null;
    const inSearch = target === searchRef.current;
    const typing = !inSearch && !!target?.closest?.("input, textarea, select, [contenteditable]");
    const command = (e.metaKey || e.ctrlKey) && !e.altKey;
    const k = e.key.toLowerCase();
    if (command && !e.shiftKey && k === "n") {
      e.preventDefault();
      if (!busy) {
        setPicked([]);
        startNew();
      }
      return;
    }
    if (command && e.shiftKey && k === "n") {
      e.preventDefault();
      if (draft) return;
      // Named in place in the lists column; where that has folded away, made as Untitled List.
      if (listsColumn.current?.offsetParent) setNaming("new");
      else void createList(t("contacts.untitledList"));
      return;
    }
    if (command && !e.shiftKey && k === "l") {
      e.preventDefault();
      if (!draft && open && !multi && !busy) edit(open);
      return;
    }
    if (command && !e.shiftKey && k === "f") {
      e.preventDefault();
      if (draft) return;
      setDetail(false);
      searchRef.current?.focus();
      searchRef.current?.select();
      return;
    }
    if (draft) {
      // Escape, from a field or not, leaves the card being written, as Cancel does.
      if (e.key === "Escape") {
        e.preventDefault();
        setDraft(null);
      }
      return;
    }
    if (typing || e.altKey || command) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      if (sorted.length === 0) return;
      e.preventDefault();
      const order = sorted.map((c) => c.guid);
      const at = openGuid ? order.indexOf(openGuid) : -1;
      const nextAt = Math.min(order.length - 1, Math.max(0, at + (e.key === "ArrowDown" ? 1 : -1)));
      const next = order[at < 0 ? 0 : nextAt];
      if (e.shiftKey && openGuid && at >= 0) {
        // Shift and an arrow: the run from where it began to here, as in Finder.
        const base = picked.length ? picked : [openGuid];
        const anchor = base[0];
        const [a, z] = [order.indexOf(anchor), order.indexOf(next)].sort((x, y) => x - y);
        const range = order.slice(a, z + 1);
        setPicked(range.length > 1 ? (anchor === range[0] ? range : [anchor, ...range.filter((g) => g !== anchor)]) : []);
        setOpenGuid(next);
      } else {
        // Left as it was when nothing is picked: a new empty list each step had who is picked
        // worked out again across the whole address book.
        setPicked((was) => (was.length ? [] : was));
        setOpenGuid(next);
      }
      showRow(next, !inSearch);
      return;
    }
    if (inSearch) {
      // Return in the search field goes to the first match, as Contacts does.
      // Pressed before the search caught up with the last key, it goes to the first of what
      // was typed, not of what the list still shows.
      const first = query === search ? sorted[0] : firstContact(searchBook(inList, search), sortOrder);
      if (e.key === "Enter" && first) {
        e.preventDefault();
        setQuery(search);
        setOpenGuid(first.guid);
        setDetail(true);
        showRow(first.guid, true);
      }
      return;
    }
    if (e.key === "Enter" && open && !multi && !busy) {
      // A button with the focus would press itself; Return on the list means "edit".
      if (target?.closest?.("button") && !target.closest(".contact-row")) return;
      e.preventDefault();
      edit(open);
    } else if ((e.key === "Delete" || e.key === "Backspace") && !busy) {
      if (target?.closest?.(".contact-detail button")) return;
      e.preventDefault();
      if (multi) void removeMany(pickedPeople);
      else if (open) askDelete(open);
    }
  });
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => keys(e);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    // A contact being written is always what shows; it has its own Cancel.
    <div className={`contacts${detail || draft ? " is-detail" : ""}`}>
      <aside className="contacts-lists" aria-label={t("ui.contactLists")} ref={listsColumn}>
        <ListRow
          name={t("contacts.allContacts")}
          count={contacts.length}
          current={list === ALL}
          everyone
          onOpen={() => setList(ALL)}
        />
        {/* With another account's books below, iCloud's cards and lists are headed by their
            account too, with All iCloud, as Contacts on the Mac lists them. */}
        {showing.length > 0 && (
          <>
            <p className="side-heading contacts-side-heading">iCloud</p>
            <ListRow
              name={t("contacts.allICloud")}
              count={contacts.filter((c) => isICloud(c.guid)).length}
              current={list === ICLOUD}
              everyone
              onOpen={() => setList(ICLOUD)}
            />
          </>
        )}
        {lists.map((l) =>
          naming === l.guid ? (
            <NameField key={l.guid} initial={l.name} label={t("contacts.renameList", { name: l.name })} onDone={(name) => renameList(l, name)} onCancel={() => setNaming(null)} />
          ) : (
            <ListRow
              key={l.guid}
              name={l.name}
              count={listCounts.get(l.guid) ?? 0}
              current={list === l.guid}
              menuOpen={listMenu?.list.guid === l.guid}
              dropping={dropOn === l.guid}
              onOpen={() => setList(l.guid)}
              onMenu={l.guid.startsWith("pending-") ? undefined : (at) => setListMenu({ ...at, list: l })}
              onDragOver={(e) => {
                if (!dragging || l.guid.startsWith("pending-")) return;
                e.preventDefault();
                e.dataTransfer.dropEffect = "copy";
                if (dropOn !== l.guid) setDropOn(l.guid);
              }}
              onDragLeave={() => setDropOn((d) => (d === l.guid ? null : d))}
              onDrop={(e) => {
                e.preventDefault();
                const people = dragging?.filter(isICloud);
                setDragging(null);
                setDropOn(null);
                if (people?.length) addToList(l, people);
              }}
            />
          )
        )}
        {naming === "new" && (
          <NameField initial={t("contacts.untitledList")} label={t("contacts.newListName")} onDone={(name) => { setNaming(null); void createList(name); }} onCancel={() => setNaming(null)} />
        )}
        {showing.map((a) => (
          <Fragment key={a.id}>
            <div
              className="contacts-side-heading contacts-account-heading"
              role="group"
              aria-label={a.title}
              title={a.problem ?? undefined}
              onContextMenu={(e) => {
                e.preventDefault();
                setAccountMenu({ x: e.clientX, y: e.clientY, alignRight: false, account: a });
              }}
            >
              <span className="side-heading">{a.title}</span>
              {a.problem && <span className="contacts-account-problem" aria-label={a.problem}>!</span>}
              <button
                className="icon-button small round row-more"
                aria-label={t("ui.actionsFor", { name: a.title })}
                aria-haspopup="menu"
                onClick={(e) => {
                  const r = e.currentTarget.getBoundingClientRect();
                  setAccountMenu({ x: r.right, y: r.bottom + 4, alignRight: true, account: a });
                }}
              >
                <span aria-hidden="true">•••</span>
              </button>
            </div>
            {books.filter((b) => b.account === a.id).map((b) => (
              <ListRow
                key={b.guid}
                name={b.title}
                count={contacts.filter((c) => inBook(c.guid, b.guid)).length}
                current={list === b.guid}
                everyone
                onOpen={() => setList(b.guid)}
              />
            ))}
          </Fragment>
        ))}
        {addingAccount === "nextcloud" && (
          <NextcloudForm
            contacts
            leaving={t("calendar.back")}
            onDone={accountAdded}
            onCancel={() => setAddingAccount("carddav")}
          />
        )}
        {addingAccount === "carddav" && (
          <DavServerForm
            contacts
            known={accounts.filter((a) => !a.cardHome && !a.needsSignIn)}
            onNextcloud={() => setAddingAccount("nextcloud")}
            onDone={accountAdded}
            onCancel={() => setAddingAccount(null)}
          />
        )}
        <button className="side-add" onClick={() => setNaming("new")}>
          <Plus size={15} strokeWidth={2} aria-hidden="true" />
          {t("contacts.newList")}
        </button>
        {accountMenu && (
          <RowMenu
            at={accountMenu}
            onClose={() => setAccountMenu(null)}
            entries={[
              ...(accountMenu.account.needsSignIn ? [] : [{
                label: t("calendar.refreshNow"),
                run: () => {
                  davApi.refresh(accountMenu.account.id).then(() => readLists(), (e: unknown) => setError(messageOf(e)));
                },
              }]),
              null,
              { label: t("contacts.stopShowing"), danger: true, run: () => stopShowing(accountMenu.account) },
            ]}
          />
        )}
        {listMenu && (
          <RowMenu
            at={listMenu}
            onClose={() => setListMenu(null)}
            entries={[
              { label: t("contacts.renameListMenu"), run: () => setNaming(listMenu.list.guid) },
              null,
              { label: t("contacts.deleteList"), danger: true, run: () => deleteList(listMenu.list) },
            ]}
          />
        )}
        <AppFoot />
      </aside>

      <section className="contacts-list" aria-label={t("contacts.title")}>
        <header className="pane-head contacts-head">
          <PaneTitle count={t(`contacts.count${plural(shown.length)}`, { count: shown.length })}>{openList?.name ?? openBook?.title ?? (list === ICLOUD ? t("contacts.allICloud") : t("contacts.title"))}</PaneTitle>
          <div className="contacts-head-actions">
            <button className="icon-button" aria-label={t("contacts.newContactAria")} title={t("contacts.newContactTitle")} disabled={busy} onClick={startNew}>
              <UserPlus size={18} strokeWidth={2} aria-hidden="true" />
            </button>
            <button
              className="icon-button"
              aria-label={t("contacts.more")}
              aria-haspopup="menu"
              title={t("contacts.more")}
              disabled={busy}
              onClick={(e) => {
                const r = e.currentTarget.getBoundingClientRect();
                setMoreMenu({ x: r.left, y: r.bottom + 4, alignRight: false });
              }}
            >
              •••
            </button>
          </div>
        </header>

        <SearchField
          ref={searchRef}
          className="contacts-search"
          value={search}
          onChange={setSearch}
          placeholder={t("contacts.search")}
          aria-label={t("contacts.searchAria")}
        />

        {/* Shown only when the lists column has folded away. */}
        <div className="contacts-list-picker">
          <Picker
            label={t("contacts.list")}
            value={list}
            onChange={setList}
            options={[
              { value: ALL, label: t("contacts.allContacts") },
              ...(books.length ? [{ value: ICLOUD, label: t("contacts.allICloud") }] : []),
              ...lists.map((l) => ({ value: l.guid, label: l.name })),
              ...books.map((b) => ({ value: b.guid, label: b.title })),
            ]}
          />
        </div>

        <Unsent refused={outbox.refused} what="a change to a contact" onResend={(r) => void outbox.resend(r)} onDiscard={(r) => void outbox.discard(r)} />
        {moreMenu && (
          <RowMenu
            at={moreMenu}
            onClose={() => setMoreMenu(null)}
            entries={[
              // Import writes to iCloud: with another account's book open it would land
              // somewhere other than the book on screen, so it is offered only outside one.
              ...(list.startsWith(DAV_PREFIX) ? [] : [{ label: t("contacts.importMenu"), run: () => void importCards() }]),
              { label: t("contacts.addAccount"), run: () => setAddingAccount("carddav") },
              { label: openList ? t("contacts.exportList", { name: openList.name }) : t("contacts.exportAll"), run: () => void exportWhole() },
            ]}
          />
        )}

        {dupes.length > 0 && list === ALL && !query && !showDupes && (
          <DuplicatesBanner
            count={dupes.length}
            onOpen={() => {
              setPicked([]);
              setDraft(null);
              setShowDupes(true);
              setDetail(true);
            }}
          />
        )}
        <div className="contact-rows-wrap">
        <ul
          className={`contact-rows${listFocused ? " is-focused" : ""}${letters.length > 1 && overflowing ? " has-index" : ""}`}
          ref={rowsRef}
          // A list box of people: the open card is the selected option, or every picked one.
          role="listbox"
          aria-label={t("contacts.title")}
          aria-multiselectable="true"
          data-rows=""
          // Whether the focus is in the list, for the selection's colour — a class rather than
          // :focus-within, which made WebKit restyle every row at each arrow press.
          onFocus={() => setListFocused(true)}
          onBlur={(e) => {
            if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setListFocused(false);
          }}
          onKeyDown={(e) => {
            // Command/Ctrl-A: everyone shown.
            if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "a") {
              e.preventDefault();
              const everyone = shown.map((c) => c.guid);
              setPicked(everyone.length > 1 ? everyone : []);
            } else if (e.key === "Escape" && picked.length) {
              setPicked([]);
            }
          }}
        >
          <ContactRows
            lettered={lettered}
            parts={parts}
            byFirst={byFirst}
            chosen={chosen}
            me={me}
            draggable={lists.length > 0}
            waiting={outbox.waiting}
            actions={rowActions}
          />
        </ul>
        {/* The letters down the edge, as icloud.com and the phone index a long list: a press,
            or a drag along them, goes straight to that letter. */}
        {letters.length > 1 && overflowing && (
          <nav
            className="contact-index"
            aria-label={t("contacts.jumpToLetter")}
            onPointerDown={(e) => {
              if (e.button !== 0) return;
              const letter = (e.target as HTMLElement).closest?.<HTMLElement>(".contact-index button")?.dataset.letter;
              if (letter) jumpTo(letter);
              e.currentTarget.setPointerCapture?.(e.pointerId);
            }}
            onPointerMove={(e) => {
              if (!e.currentTarget.hasPointerCapture?.(e.pointerId)) return;
              const under = document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null;
              const letter = under?.closest?.<HTMLElement>(".contact-index button")?.dataset.letter;
              if (letter) jumpTo(letter);
            }}
          >
            {letters.map((l) => (
              <button key={l} type="button" tabIndex={-1} data-letter={l} aria-label={t("contacts.under", { letter: l })} onClick={() => jumpTo(l)}>
                {l}
              </button>
            ))}
          </nav>
        )}
        </div>

        {shown.length === 0 && !query && <Arriving service="contacts" text={t("contacts.arriving")} />}
        {loaded && shown.length === 0 && !error && !(arriving && !query) && (
          <EmptyState className="contact-empty" title={query ? t("empty.noResults") : t("empty.noContacts")}>{!query && openList ? t("contacts.noneInList") : null}</EmptyState>
        )}
        {deleting && openList && (
          <ConfirmSheet<"list" | "card">
            title={t("contacts.deleteOneTitle", { name: displayName(deleting) })}
            label={t("contacts.deleteContactAria")}
            body={<>Remove this contact from &ldquo;{openList.name}&rdquo;, or delete the card from Contacts on every device.</>}
            choices={[
              { label: t("contacts.removeFromList"), value: "list", primary: true, focus: true },
              { label: t("contacts.deleteCard"), value: "card", danger: true },
            ]}
            onAnswer={(how) => {
              const c = deleting;
              setDeleting(null);
              if (how === "list") removeFromList(openList, [c.guid]);
              else void removeContact(c.guid);
            }}
            onCancel={() => setDeleting(null)}
          />
        )}
        {confirmSheet}
        {contactMenu && (
          <RowMenu
            at={contactMenu}
            onClose={() => setContactMenu(null)}
            entries={contactEntries(contactMenu.contact, contactMenu.lists)}
          />
        )}
      </section>

      <article className="contact-detail" aria-label={t("ui.contact")}>
        {!draft && (
          <button className="compact-back" onClick={() => { setDetail(false); setShowDupes(false); }}>
            <ChevronLeft size={18} strokeWidth={2.25} aria-hidden="true" />
            <span>{t("contacts.title")}</span>
          </button>
        )}
        {draft ? (
          <form
            className="contact-form"
            aria-label={draft.guid ? t("contacts.editHeading") : t("contacts.newHeading")}
            onSubmit={(e) => {
              e.preventDefault();
              void saveDraft();
            }}
            onKeyDown={(e) => {
              // Escape puts the card back as it was, as Cancel does. A menu or sheet opened from
              // here (drawn elsewhere in the page) keeps its own Escape.
              if (e.key === "Escape" && !composing(e) && !e.defaultPrevented && e.currentTarget.contains(e.target as Node)) {
                e.preventDefault();
                setDraft(null);
              }
            }}
          >
            {/* The card's own head, its name now fields where the name was, as Contacts on
                the Mac edits a card in place. */}
            <div className="contact-head contact-form-head">
              <button
                type="button"
                className="contact-photo-edit"
                aria-label={draft.photoUrl ? t("contacts.editPhoto") : t("contacts.addPhoto")}
                // Another account's card keeps its picture as its server has it.
                disabled={draft.guid ? !isICloud(draft.guid) : list.startsWith(DAV_PREFIX)}
                onClick={() => setPhotoSheet(true)}
              >
                <Avatar contact={draft} large preview={draftPreview} />
                <span className="contact-photo-badge" aria-hidden="true">
                  <Camera size={13} strokeWidth={2} />
                </span>
              </button>
              {(() => {
                const shown = (key: NameKey) => shownFields.has(key) || !!draft[key];
                // A name's part as a field where it shows on the card, its name the placeholder.
                const field = (key: NameKey | "firstName" | "lastName" | "company", label: string, first?: boolean) => (
                  <input
                    key={key}
                    className="contact-name-field"
                    value={draft[key] ?? ""}
                    placeholder={label}
                    aria-label={label}
                    autoFocus={first || focusName === key}
                    onChange={(e) => setDraft({ ...draft, [key]: e.target.value || null })}
                  />
                );
                // The name as Contacts orders it, each phonetic spelling under its part; then
                // the work, on lines of its own.
                return (
                  <div className="contact-head-names contact-name-fields">
                    {(shown("phoneticFirstName") || shown("phoneticLastName")) && (
                      <div className="contact-name-line is-small">
                        {shown("phoneticFirstName") && field("phoneticFirstName", t("contacts.phoneticFirst"))}
                        {shown("phoneticLastName") && field("phoneticLastName", t("contacts.phoneticLast"))}
                      </div>
                    )}
                    <div className="contact-name-line is-name">
                      {shown("prefix") && field("prefix", t("contacts.nameField.prefix"))}
                      {field("firstName", t("contacts.first"), true)}
                      {shown("middleName") && field("middleName", t("contacts.middle"))}
                      {field("lastName", t("contacts.last"))}
                      {shown("suffix") && field("suffix", t("contacts.nameField.suffix"))}
                    </div>
                    {shown("nickname") && <div className="contact-name-line">{field("nickname", t("contacts.nameField.nickname"))}</div>}
                    {(shown("jobTitle") || shown("department")) && (
                      <div className="contact-name-line">
                        {shown("jobTitle") && field("jobTitle", t("contacts.nameField.jobTitle"))}
                        {shown("department") && field("department", t("contacts.nameField.department"))}
                      </div>
                    )}
                    <div className="contact-name-line">
                      {field("company", t("contacts.company"))}
                      {shown("phoneticCompany") && field("phoneticCompany", t("contacts.phoneticCompanyShort"))}
                    </div>
                  </div>
                );
              })()}
            </div>
            {photoSheet && (
              <PhotoSheet
                hasPhoto={!!draft.photoUrl}
                onCancel={() => setPhotoSheet(false)}
                onRemove={() => {
                  setPhotoSheet(false);
                  setDraftPreview(null);
                  setDraft({ ...draft, photoUrl: null, photoSignature: null, photoCrop: null });
                }}
                onDone={(photo) => {
                  setPhotoSheet(false);
                  setDraftPreview(photo.preview);
                  setDraft({ ...draft, photoUrl: photo.url, photoSignature: null, photoCrop: photo.crop });
                }}
              />
            )}

            <ul className="contact-method-rows">
              {draft.methods.map((m, index) =>
                // An existing card's addresses are written part by part, below.
                m.kind === "address" && draft.guid ? null : !EDITABLE_KINDS.has(m.kind) ? (
                  // A new card's address lines, from a vCard: kept as they came.
                  <li key={index} className="contact-method-fixed">
                    <span aria-hidden="true" />
                    <span className="contact-edit-label">{kindWord(words, m.kind)}</span>
                    <span className="contact-address">{m.value}</span>
                  </li>
                ) : (
                <li key={index}>
                  <RemoveField
                    label={t("contacts.detailRemove", { n: index + 1 })}
                    onRemove={() => {
                      setDraft({
                        ...draft,
                        methods: draft.methods.filter((_, i) => i !== index),
                      });
                      // Places shift up by one; which were being typed is worked out again.
                      setCustomAt(new Set());
                      setFocusAt(null);
                    }}
                  />
                  {(() => {
                    const standard = OFFERED[m.kind] ?? [];
                    // Apple's names match in either spelling, so "mobile" is the phone's own.
                    const match = offeredMatch(m.kind, m.label);
                    // A service is chosen from Apple's list alone, as icloud.com offers it.
                    const fixedList = m.kind === "im";
                    const custom = !fixedList && (customAt.has(index) || (m.label !== null && !match));
                    // One quiet pop-up for the label, as on the Mac; a phone, email or link
                    // can still become one of the others, at the foot of the same menu.
                    const kinds = SWITCHABLE.has(m.kind)
                      ? KINDS.filter((k) => k.value !== m.kind).map((k, i) => ({ value: KIND_PICK + k.value, label: t(k.label as Key), divider: i === 0 }))
                      : [];
                    return (
                      <span className="contact-label-cell">
                        <Picker
                          label={m.kind === "im" ? t("contacts.detailService", { n: index + 1 }) : t("contacts.detailLabel", { n: index + 1 })}
                          className="contact-label-pick"
                          value={custom ? CUSTOM : (match ?? "")}
                          onChange={(v) => {
                            if (v.startsWith(KIND_PICK)) {
                              editMethod(index, { kind: v.slice(KIND_PICK.length) });
                              return;
                            }
                            if (v === CUSTOM) {
                              setCustomAt((was) => new Set(was).add(index));
                              return;
                            }
                            setCustomAt((was) => { const next = new Set(was); next.delete(index); return next; });
                            // The label already on the card, in whichever spelling it came, when
                            // it is the one picked again.
                            editMethod(index, { label: v ? (match === v ? m.label : v) : null });
                          }}
                          options={[
                            // No label reads as the card reads it: the kind's own word.
                            ...(m.label === null && !custom ? [{ value: "", label: kindWord(words, m.kind) }] : []),
                            ...standard.map((v) => ({ value: v, label: labelText(words, v) })),
                            ...(fixedList ? [] : [{ value: CUSTOM, label: t("contacts.custom") }]),
                            ...kinds,
                          ]}
                        />
                        {custom && (
                          <input
                            className="contact-method-label"
                            value={m.label ?? ""}
                            placeholder={t("contacts.customLabelPlaceholder")}
                            aria-label={t("contacts.detailCustomLabel", { n: index + 1 })}
                            onChange={(e) => editMethod(index, { label: e.target.value || null })}
                          />
                        )}
                      </span>
                    );
                  })()}
                  {m.kind === "date" ? (
                    <DateField
                      compact
                      label={t("contacts.dateN", { n: index + 1 })}
                      value={m.value || null}
                      autoFocus={focusAt === index}
                      onChange={(v) => editMethod(index, { value: v ?? "" })}
                    />
                  ) : (
                    <input
                      className="contact-method-value"
                      value={m.value}
                      placeholder={PLACEHOLDER[m.kind]?.startsWith("contacts.") ? t(PLACEHOLDER[m.kind] as Key) : (PLACEHOLDER[m.kind] ?? "")}
                      aria-label={t("contacts.detailValue", { n: index + 1 })}
                      autoFocus={focusAt === index}
                      onChange={(e) => editMethod(index, { value: e.target.value })}
                    />
                  )}
                </li>
                ),
              )}
              {draftAddresses.map((d, i) => (
                <AddressEditor
                  key={d.key}
                  n={i + 1}
                  address={d.address}
                  custom={addressCustom.has(d.key)}
                  autoFocus={addedKey === d.key}
                  onChange={(patch) =>
                    setDraftAddresses((all) => all.map((x) => (x.key === d.key ? { ...x, address: { ...x.address, ...patch } } : x)))
                  }
                  onCustom={(on) =>
                    setAddressCustom((was) => {
                      const next = new Set(was);
                      if (on) next.add(d.key);
                      else next.delete(d.key);
                      return next;
                    })
                  }
                  onRemove={() => setDraftAddresses((all) => all.filter((x) => x.key !== d.key))}
                />
              ))}
              {draft.birthday !== null && (
                <li className="contact-birthday-field">
                  <RemoveField label={t("contacts.removeBirthday")} onRemove={() => setDraft({ ...draft, birthday: null })} />
                  <span className="contact-edit-label">{t("contacts.label.birthday")}</span>
                  <DateField
                    label={t("contacts.birthday")}
                    value={draft.birthday || null}
                    autoFocus={focusName === "birthday"}
                    onChange={(v) => setDraft({ ...draft, birthday: v ?? "" })}
                  />
                </li>
              )}
              <li className="contact-add-row">
                <button
                  type="button"
                  className="contact-add-field"
                  aria-haspopup="menu"
                  onClick={(e) => {
                    const r = e.currentTarget.getBoundingClientRect();
                    setAddMenu({ x: r.left, y: r.bottom + 4, alignRight: false });
                  }}
                >
                  <span className="contact-add-mark" aria-hidden="true">
                    <Plus size={11} strokeWidth={3} />
                  </span>
                  {t("contacts.addField")}
                </button>
              </li>
              <li className="contact-note-row">
                <span aria-hidden="true" />
                <span className="contact-edit-label">{t("contacts.notes")}</span>
                <textarea
                  className="contact-method-value contact-notes-value"
                  rows={1}
                  value={draft.notes ?? ""}
                  aria-label={t("contacts.notes")}
                  // As tall as what is written, in an engine without `field-sizing` too.
                  ref={(el) => {
                    if (!el) return;
                    el.style.height = "auto";
                    el.style.height = `${el.scrollHeight}px`;
                  }}
                  onChange={(e) => setDraft({ ...draft, notes: e.target.value || null })}
                />
              </li>
            </ul>
            {addMenu && (
              <RowMenu
                at={addMenu}
                onClose={() => setAddMenu(null)}
                entries={[
                  ...ADDABLE.map((a) => ({
                    label: t(a.label),
                    run: () => {
                      setFocusAt(draft.methods.length);
                      setDraft({ ...draft, methods: [...draft.methods, { kind: a.kind, label: FIRST_LABEL[a.kind] ?? null, value: "" }] });
                    },
                  })),
                  {
                    label: t("contacts.address"),
                    run: () => {
                      const key = ++addressKey.current;
                      setDraftAddresses((all) => [...all, { key, from: null, address: blankAddress() }]);
                      setAddedKey(key);
                    },
                  },
                  ...(draft.birthday === null
                    ? [{ label: t("contacts.birthday"), run: () => { setFocusName("birthday"); setDraft({ ...draft, birthday: "" }); } }]
                    : []),
                  ...(() => {
                    const hidden = NAME_FIELDS.filter((f) => !shownFields.has(f.key) && !draft[f.key]);
                    return hidden.length
                      ? [null, ...hidden.map((f) => ({
                          label: t(f.label),
                          run: () => {
                            setFocusName(f.key);
                            setShownFields((was) => new Set(was).add(f.key));
                          },
                        }))]
                      : [];
                  })(),
                ]}
              />
            )}

            <div className="cal-form-actions contact-form-actions">
              <button type="button" className="quiet" onClick={() => setDraft(null)}>
                {t("contacts.cancel")}
              </button>
              <button
                type="submit"
                className="primary"
                disabled={
                  busy || !(draft.firstName || draft.lastName || draft.company)
                }
              >
                {busy ? t("contacts.saving") : t("common.done")}
              </button>
            </div>
          </form>
        ) : showDupes ? (
          <DuplicatesView
            groups={dupes}
            book={byGuid}
            Face={Avatar}
            busy={busy}
            onMerge={(g) => void mergeGroups([g])}
            onMergeAll={() => void mergeGroups(dupes)}
            onShow={(guid) => {
              setShowDupes(false);
              setOpenGuid(guid);
              showRow(guid, false);
            }}
          />
        ) : multi ? (
          <div className="contact-many">
            <div className="contact-many-faces" aria-hidden="true">
              {pickedPeople.slice(0, 3).map((c) => <Avatar key={c.guid} contact={c} large />)}
            </div>
            <h2>{t(`contacts.selected${plural(pickedPeople.length)}`, { count: pickedPeople.length })}</h2>
            <div className="cal-form-actions">
              {pickedPeople.every((c) => isICloud(c.guid)) && (
                <button
                  className="quiet"
                  aria-haspopup="menu"
                  onClick={(e) => {
                    const r = e.currentTarget.getBoundingClientRect();
                    setPickMenu({ x: r.left, y: r.bottom + 4, alignRight: false });
                  }}
                >
                  {t("contacts.addToList")}
                </button>
              )}
              {openList && (
                <button className="quiet" onClick={() => { removeFromList(openList, pickedPeople.map((c) => c.guid)); setPicked([]); }}>
                  {t("contacts.removeFromList")}
                </button>
              )}
              <button className="quiet" onClick={() => void exportCards(pickedPeople)}>{t("ui.exportVCards")}</button>
              {/* Card › Merge Selected Cards, as Contacts on the Mac: the cards chosen made one,
                  as Duplicates merges them (contacts_merge, My Card kept), with Undo after; the
                  card they became is opened. */}
              <button
                className="quiet"
                disabled={busy || pickedPeople.some((c) => c.guid.startsWith("pending-") || !isICloud(c.guid))}
                onClick={() => {
                  const guids = pickedPeople.map((c) => c.guid);
                  void mergeGroups([{ guids, reasons: [] }]).then((kept) => {
                    if (kept.length === 0) return;
                    setPicked([]);
                    setOpenGuid(kept[0]);
                  });
                }}
              >
                {t("contacts.mergeSelected")}
              </button>
              <button className="quiet danger" disabled={busy} onClick={() => void removeMany(pickedPeople)}>{t("contacts.delete")}</button>
            </div>
            {pickMenu && (
              <RowMenu
                at={pickMenu}
                onClose={() => setPickMenu(null)}
                entries={[
                  ...lists.filter((l) => !l.guid.startsWith("pending-")).map((l) => ({ label: l.name, run: () => addToList(l, pickedPeople.map((c) => c.guid)) })),
                  ...(lists.length ? [null] : []),
                  { label: t("contacts.newList"), run: () => void createList(t("contacts.untitledList"), pickedPeople.map((c) => c.guid)) },
                ]}
              />
            )}
          </div>
        ) : open ? (
          <>
            {/* Photo and name together at the top of the card, as Contacts arranges them.
                The avatar used to be pinned to the pane's left edge while the name was
                centred somewhere else entirely, so they read as two unrelated things. */}
            <div className="contact-head">
              <Avatar contact={open} large />
              <div className="contact-head-names">
                {(open.phoneticFirstName || open.phoneticLastName) && (
                  <p className="contact-phonetic">{[open.phoneticFirstName, open.phoneticLastName].filter(Boolean).join(" ")}</p>
                )}
                <h2>{fullName(open)}</h2>
                {open.nickname && <p className="contact-nickname">{`\u201c${open.nickname}\u201d`}</p>}
                {(open.jobTitle || open.department) && (
                  <p className="contact-company">{[open.jobTitle, open.department].filter(Boolean).join(", ")}</p>
                )}
                {open.company && !open.isCompany && (
                  <p className="contact-company">{open.company}</p>
                )}
                {/* A company's card is headed by the company; the person on it comes under. */}
                {open.isCompany && open.company?.trim() && personName(open) && (
                  <p className="contact-company">{personName(open)}</p>
                )}
                {me === open.guid && <p className="contact-company">{t("contacts.myCard")}</p>}
              </div>
            </div>

            <dl className="contact-methods">
              {(structured ? open.methods.filter((m) => m.kind !== "address") : open.methods).map((m, i) => {
                const key = `${m.kind}-${i}`;
                const label = (m.label && labelText(words, m.label)) || kindWord(words, m.kind);
                return (
                <div key={key}>
                  {/* The label copies what is beside it, as a click on one does in Contacts. */}
                  <dt>
                    <button
                      type="button"
                      className="contact-copy"
                      title={t("contacts.copy", { label })}
                      aria-label={t("contacts.copy", { label })}
                      onClick={() => void copyText(m.value).then((ok) => ok && setCopied(key))}
                    >
                      <span className={copied === key ? "is-hidden" : undefined}>{label}</span>
                      <span className={copied === key ? undefined : "is-hidden"} aria-hidden={copied !== key}>{t("contacts.copiedLower")}</span>
                    </button>
                  </dt>
                  <dd>
                    {m.kind === "email" ? (
                      <a href={`mailto:${m.value}`}>{m.value}</a>
                    ) : m.kind === "phone" ? (
                      <a href={`tel:${m.value.replace(/[^\d+#*,;]/g, "")}`}>{m.value}</a>
                    ) : m.kind === "url" ? (
                      webHref(m.value) ? <a href={webHref(m.value)!}>{m.value}</a> : <span title={refusedLink(words)}>{m.value}</span>
                    ) : m.kind === "date" ? (
                      dateWords(words, m.value)
                    ) : m.kind === "profile" && profileHref(m.label, m.value) ? (
                      <a href={profileHref(m.label, m.value)!}>{m.label?.toUpperCase() === "TWITTER" ? `@${m.value.replace(/^@+/, "")}` : m.value}</a>
                    ) : m.kind === "address" ? (
                      // A postal address is several lines and stays that way.
                      <>
                        <span className="contact-address">{m.value}</span>
                        <a className="contact-maps" href={mapsHref(m.value)}>{t("contacts.showInMaps")}</a>
                      </>
                    ) : (
                      m.value
                    )}
                  </dd>
                </div>
                );
              })}
              {structured?.map((a, i) => {
                const key = `postal-${i}`;
                const label = (a.label && labelText(words, a.label)) || "address";
                const text = formatAddress(a);
                return (
                  <div key={key} className="contact-postal">
                    <dt>
                      <button
                        type="button"
                        className="contact-copy"
                        title={t("contacts.copyAddress", { label })}
                        aria-label={t("contacts.copyAddress", { label })}
                        onClick={() => void copyText(text).then((ok) => ok && setCopied(key))}
                      >
                        <span className={copied === key ? "is-hidden" : undefined}>{label}</span>
                        <span className={copied === key ? undefined : "is-hidden"} aria-hidden={copied !== key}>{t("contacts.copiedLower")}</span>
                      </button>
                    </dt>
                    <dd>
                      <span className="contact-address">{text}</span>
                      <a className="contact-maps" href={mapsHref(text)}>{t("contacts.showInMaps")}</a>
                    </dd>
                  </div>
                );
              })}
              {open.birthday && (
                <div>
                  <dt>{t("contacts.label.birthday")}</dt>
                  <dd>{dateWords(words, open.birthday)}</dd>
                </div>
              )}
            </dl>

            {open.methods.length === 0 && !structured?.length && !open.birthday && (
              <p className="contact-none">{t("ui.noPhoneNumbersOrAddressesSaved")}</p>
            )}
            {open.notes && <p className="contact-notes">{open.notes}</p>}

            <div className="cal-form-actions">
              <button className="quiet" disabled={busy} onClick={() => edit(open)}>
                {t("contacts.edit")}
              </button>
              {lastMerge.includes(open.guid) && outbox.waiting.has(open.guid) && (
                <button className="quiet" onClick={() => void undoMerge(lastMerge)}>
                  {t("contacts.undoMerge")}
                </button>
              )}
              {isICloud(open.guid) && (
                <button
                  className="quiet"
                  aria-haspopup="menu"
                  onClick={(e) => {
                    const r = e.currentTarget.getBoundingClientRect();
                    setContactMenu({ x: r.left, y: r.bottom + 4, alignRight: false, contact: open, lists: true });
                  }}
                >
                  {t("contacts.addToList")}
                </button>
              )}
              {openList && (
                <button className="quiet" onClick={() => removeFromList(openList, [open.guid])}>
                  {t("contacts.removeFromList")}
                </button>
              )}
              <button
                className="quiet danger"
                disabled={busy}
                onClick={() => askDelete(open)}
              >
                {t("contacts.delete")}
              </button>
            </div>
          </>
        ) : (
          loaded && <EmptyState className="contact-pick" title={t("empty.noContactSelected")} />
        )}
      </article>
    </div>
  );
}

type RowActions = {
  click: (contact: Contact, e: React.MouseEvent) => void;
  dragStart: (contact: Contact, e: React.DragEvent) => void;
  dragEnd: () => void;
  menu: (contact: Contact, e: React.MouseEvent) => void;
};

/**
 * Everyone in the list, under their letters. Drawn again only when who is in it changes — not
 * when the selection moves: the selection reaches each row through `chosen` (lib/chosen), so an
 * arrow press in an address book of thousands draws the two rows it moved between, without
 * making every row anew to find them.
 */
const ContactRows = memo(function ContactRows({ lettered, parts, chosen, me, draggable, waiting, actions, byFirst }: {
  lettered: { contact: Contact; letter: string; starts: boolean }[];
  /** The lines drawn and the space held for those not (lib/windowed). */
  parts: Part[];
  /** Sort By First Name: each name bolds its first name. */
  byFirst: boolean;
  chosen: Chosen;
  me: string | null;
  draggable: boolean;
  waiting: Set<string>;
  actions: RowActions;
}) {
  const drawn: React.ReactNode[] = [];
  for (const part of parts) {
    if ("skip" in part) {
      drawn.push(<li key={part.key} className="list-skip" role="presentation" aria-hidden="true" style={{ height: part.skip }} />);
      continue;
    }
    for (let i = part.from; i < part.to; i++) {
      const { contact, letter, starts } = lettered[i];
      // The line's first element carries its index: the letter, or the row with none.
      if (starts) drawn.push(<li key={`letter${contact.guid}`} className="contact-letter" data-letter={letter} data-line={i} role="presentation" aria-hidden="true">{letter}</li>);
      drawn.push(
        <ContactRow
          key={contact.guid}
          contact={contact}
          line={starts ? undefined : i}
          place={i + 1}
          of={lettered.length}
          chosen={chosen}
          mine={me === contact.guid}
          draggable={draggable}
          waiting={waiting.has(contact.guid)}
          actions={actions}
          byFirst={byFirst}
        />,
      );
    }
  }
  return <>{drawn}</>;
});

/**
 * One person in the list. Drawn again only when what it shows changes — its name, its picture,
 * whether it is selected — so a click or a key in a long address book touches two rows, not
 * every one. Rows off screen are not drawn at all (lib/windowed).
 */
const ContactRow = memo(function ContactRow({ contact, line, place, of, chosen, mine, draggable, waiting, actions, byFirst }: {
  contact: Contact;
  /** Its line's index, when no letter heads it (lib/windowed measures from it). */
  line?: number;
  /** Where it is in the list, and of how many: the rows not drawn still count (ARIA). */
  place: number;
  of: number;
  byFirst: boolean;
  chosen: Chosen;
  mine: boolean;
  draggable: boolean;
  /** Saved here, not yet at Apple. */
  waiting: boolean;
  actions: RowActions;
}) {
  const { t } = useI18n();
  const current = useIsChosen(chosen, contact.guid);
  return (
    <li
      role="presentation"
      data-line={line}
      // Dragged onto a list, a person joins it — as in Contacts on the Mac.
      draggable={draggable}
      onDragStart={(e) => actions.dragStart(contact, e)}
      onDragEnd={actions.dragEnd}
      onContextMenu={(e) => actions.menu(contact, e)}
    >
      <button
        className="contact-row"
        role="option"
        data-guid={contact.guid}
        aria-selected={current}
        aria-posinset={place}
        aria-setsize={of}
        onClick={(e) => actions.click(contact, e)}
      >
        <Avatar contact={contact} />
        <span className="contact-row-name"><RowName contact={contact} byFirst={byFirst} /></span>
        {mine && <span className="contact-me" title={t("contacts.myCard")}>{t("contacts.me")}</span>}
        <Waiting shown={waiting} />
      </button>
    </li>
  );
});

/**
 * A name in the list as Contacts on the Mac sets it: the part it is sorted by in bold — the
 * last name (the first name under Sort By First Name), or a company's name — the rest of it
 * plain, so the order reads at a glance.
 */
function RowName({ contact: c, byFirst }: { contact: Contact; byFirst: boolean }) {
  const company = c.company?.trim();
  const last = c.lastName?.trim();
  if (!(c.isCompany && company) && last) {
    // 王小明: the family name first and in bold, nothing between, as Chinese, Japanese and
    // Korean write it (lib/names).
    if (familyFirst(c.firstName, c.middleName, c.lastName)) {
      const given = [c.middleName, c.firstName].map((p) => p?.trim() ?? "").join("");
      return byFirst && given ? (
        <>
          {last}
          <b>{given}</b>
        </>
      ) : (
        <>
          <b>{last}</b>
          {given}
        </>
      );
    }
    const first = c.firstName?.trim();
    if (byFirst && first) {
      const rest = [c.middleName, c.lastName].filter((p) => p?.trim()).join(" ");
      return (
        <>
          <b>{first}</b>
          {rest && ` ${rest}`}
        </>
      );
    }
    const lead = [c.firstName, c.middleName].filter((p) => p?.trim()).join(" ");
    return (
      <>
        {lead && `${lead} `}
        <b>{last}</b>
      </>
    );
  }
  const name = displayName(c);
  // A card with only a number has nothing it is sorted by: plain.
  const named = (c.isCompany && company) || c.firstName?.trim() || c.middleName?.trim() || company;
  return named ? <b>{name}</b> : <>{name}</>;
}

/** A link a person typed without its scheme still opens: "example.com" is the web. One of a
 * kind Skykeep does not open (lib/links.ts) is no link: null, and it shows as its text. */
const webHref = (value: string) => {
  const href = /^[a-z][a-z0-9+.-]*:/i.test(value.trim()) ? value.trim() : `https://${value.trim()}`;
  return outsideHref(href) ? href : null;
};

/** A row in the lists column: All Contacts, or one list, with its count and ⋯. */
function ListRow({
  name,
  count,
  current,
  everyone,
  menuOpen,
  dropping,
  onOpen,
  onMenu,
  onDragOver,
  onDragLeave,
  onDrop,
}: {
  name: string;
  count: number;
  current: boolean;
  everyone?: boolean;
  menuOpen?: boolean;
  dropping?: boolean;
  onOpen: () => void;
  onMenu?: (at: MenuAt) => void;
  onDragOver?: React.DragEventHandler;
  onDragLeave?: React.DragEventHandler;
  onDrop?: React.DragEventHandler;
}) {
  const { t } = useI18n();
  const Glyph = everyone ? UsersRound : UserRound;
  return (
    <div
      className={`notes-folder-row${menuOpen ? " is-menu" : ""}${dropping ? " is-drop" : ""}`}
      onContextMenu={(e) => {
        e.preventDefault();
        onMenu?.({ x: e.clientX, y: e.clientY, alignRight: false });
      }}
      onDragOver={onDragOver}
      onDragLeave={onDragLeave}
      onDrop={onDrop}
    >
      <button className="source-row notes-folder" aria-current={current} onClick={onOpen}>
        <Glyph className="contacts-list-glyph" size={16} strokeWidth={2} aria-hidden="true" />
        <span className="source-name notes-folder-name">{name}</span>
        <span className="count notes-folder-count">{count || ""}</span>
      </button>
      {onMenu && (
        <button
          className="icon-button small round row-more notes-folder-more"
          aria-label={t("ui.actionsFor", { name })}
          aria-haspopup="menu"
          onClick={(e) => {
            const r = e.currentTarget.getBoundingClientRect();
            onMenu({ x: r.right, y: r.bottom + 4, alignRight: true });
          }}
        >
          <span aria-hidden="true">•••</span>
        </button>
      )}
    </div>
  );
}

/** A list's name being typed, in place: Return keeps it, Escape leaves it as it was. */
function NameField({ initial, label, onDone, onCancel }: {
  initial: string;
  label: string;
  onDone: (name: string) => void;
  onCancel: () => void;
}) {
  const settled = useRef(false);
  return (
    <input
      className="field notes-folder-rename"
      defaultValue={initial}
      aria-label={label}
      autoFocus
      onFocus={(e) => e.currentTarget.select()}
      onBlur={(e) => {
        if (settled.current) return;
        settled.current = true;
        onDone(e.currentTarget.value);
      }}
      onKeyDown={(e) => {
        // Return confirming an input method's candidate is not Return finishing the name.
        if (composing(e)) return;
        if (e.key === "Enter") e.currentTarget.blur();
        if (e.key === "Escape") {
          settled.current = true;
          onCancel();
        }
      }}
    />
  );
}

/* ── Postal addresses ─────────────────────────────────────────────────────────────────── */

/**
 * The lines of an address in the order its country writes them — the backend's
 * `PostalAddress::formatted`, line for line, so an address just edited here reads exactly as
 * it will once the card is read back from Apple.
 */
type AddressLine = [AddressPart, string][];
const LAYOUTS: Record<string, AddressLine[]> = {
  us: [[["street", ""]], [["subLocality", ""]], [["city", ""], ["state", ", "], ["postalCode", " "]], [["country", ""]]],
  gb: [[["street", ""]], [["subLocality", ""]], [["city", ""]], [["subAdministrativeArea", ""]], [["postalCode", ""]], [["country", ""]]],
  in: [[["street", ""]], [["subLocality", ""]], [["city", ""], ["postalCode", " "]], [["state", ""]], [["country", ""]]],
  de: [[["street", ""]], [["postalCode", ""], ["city", " "]], [["country", ""]]],
  jp: [[["postalCode", ""]], [["state", ""], ["city", " "], ["subLocality", " "]], [["street", ""]], [["country", ""]]],
  other: [[["street", ""]], [["subLocality", ""]], [["city", ""], ["state", " "], ["postalCode", " "]], [["country", ""]]],
};
LAYOUTS.fr = LAYOUTS.de;
const CODES: Record<string, string> = { us: "us", gb: "gb", uk: "gb", in: "in", de: "de", fr: "fr", jp: "jp" };
const NAMES: Record<string, string> = Object.fromEntries(
  ([
    ["us", ["united states", "united states of america", "usa", "us", "u.s.a", "u.s", "america"]],
    ["gb", ["united kingdom", "uk", "u.k", "great britain", "britain", "england", "scotland", "wales", "northern ireland", "gb"]],
    ["in", ["india", "bharat", "in"]],
    ["de", ["germany", "deutschland", "de"]],
    ["fr", ["france", "fr"]],
    ["jp", ["japan", "nippon", "日本", "jp"]],
  ] as const).flatMap(([code, names]) => names.map((n) => [n, code])),
);
/** Apple's code for a country typed by name, for the countries laid out by their own rules. */
function countryCodeFor(name: string): string | null {
  const folded = name.trim().normalize("NFD").replace(/\p{M}/gu, "").toLowerCase().replace(/\.+$/, "");
  return NAMES[folded] ?? null;
}
function formatAddress(a: PostalAddress): string {
  const key = (a.countryCode && CODES[a.countryCode.trim().toLowerCase()]) || (a.country && countryCodeFor(a.country)) || "other";
  const lines: string[] = [];
  for (const line of LAYOUTS[key]) {
    let text = "";
    for (const [part, separator] of line) {
      const value = a[part];
      if (!value) continue;
      if (text) text += separator;
      text += value;
    }
    lines.push(...text.split("\n").map((l) => l.trim()).filter(Boolean));
  }
  return lines.join("\n");
}

/** The parts the editor shows, in the order Tab walks them. */
const ADDRESS_PARTS = ["street", "city", "state", "postalCode", "country"] as const;
const PART_NAME: Record<(typeof ADDRESS_PARTS)[number], Key> = {
  street: "contacts.street",
  city: "contacts.city",
  state: "contacts.state",
  postalCode: "contacts.postcode",
  country: "contacts.country",
};
const ADDRESS_LABELS = OFFERED.address;
const ALL_PARTS: AddressPart[] = ["street", "subLocality", "city", "subAdministrativeArea", "state", "postalCode", "country", "countryCode"];

const blankAddress = (): PostalAddress => ({
  label: "HOME", street: null, subLocality: null, city: null, subAdministrativeArea: null,
  state: null, postalCode: null, country: null, countryCode: null,
});
/** A part as stored: trimmed, and nothing rather than an empty string. */
const tidy = (v: string | null | undefined) => (v && v.trim() ? v.trim() : null);
const isEmptyAddress = (a: PostalAddress) => ALL_PARTS.every((p) => !tidy(a[p]));

/** An address in the editor: where it sat in the list the form opened (null for a new one). */
type DraftAddress = { key: number; from: number | null; address: PostalAddress };

/**
 * What the editor's addresses change from the list it opened with, as the backend's edits:
 * parts and labels first (by their places in that list), then removals from the end back,
 * then additions — so every index names the address it meant.
 */
function addressEdits(base: PostalAddress[], draft: DraftAddress[]): AddressEdit[] {
  const edits: AddressEdit[] = [];
  for (const d of draft) {
    if (d.from === null) continue;
    const was = base[d.from];
    for (const part of ADDRESS_PARTS) {
      const value = tidy(d.address[part]);
      if (value !== tidy(was[part])) edits.push({ op: "setField", index: d.from, field: part, value });
    }
    const label = tidy(d.address.label);
    if (label !== tidy(was.label)) edits.push({ op: "setLabel", index: d.from, label });
  }
  const kept = new Set(draft.map((d) => d.from));
  for (let i = base.length - 1; i >= 0; i--) if (!kept.has(i)) edits.push({ op: "remove", index: i });
  for (const d of draft) {
    if (d.from === null && !isEmptyAddress(d.address)) edits.push({ op: "add", address: settled(d.address, null) });
  }
  return edits;
}

/** An address as the backend will store it: trimmed, and its country's code kept in step. */
function settled(a: PostalAddress, was: PostalAddress | null): PostalAddress {
  const out = { ...a, label: tidy(a.label) };
  for (const p of ALL_PARTS) out[p] = tidy(a[p]);
  if (!was ? !out.countryCode : tidy(was.country) !== out.country) out.countryCode = out.country ? countryCodeFor(out.country) : null;
  return out;
}
/** The list the edits will leave, drawn before Apple has it. */
const predicted = (base: PostalAddress[], draft: DraftAddress[]) =>
  draft.map((d) => settled(d.address, d.from === null ? null : base[d.from])).filter((a) => !isEmptyAddress(a));

/** The red ⊖ at a field's leading edge, as Contacts on the Mac removes one while editing. */
function RemoveField({ label, onRemove }: { label: string; onRemove: () => void }) {
  return (
    <button type="button" className="contact-remove" aria-label={label} title={label} onClick={onRemove}>
      <Minus size={11} strokeWidth={3} aria-hidden="true" />
    </button>
  );
}

/**
 * One address being written, laid out as Contacts on the Mac lays one out: the street over
 * as many lines as it takes, then town, region and postcode on one line, then the country.
 */
function AddressEditor({ n, address, custom, autoFocus, onChange, onCustom, onRemove }: {
  n: number;
  address: PostalAddress;
  custom: boolean;
  autoFocus: boolean;
  onChange: (patch: Partial<PostalAddress>) => void;
  onCustom: (custom: boolean) => void;
  onRemove: () => void;
}) {
  const words = useI18n();
  const { t } = words;
  const match = ADDRESS_LABELS.find((v) => v === address.label?.toUpperCase());
  const typing = custom || (address.label !== null && !match);
  const field = (part: (typeof ADDRESS_PARTS)[number], extra?: { autoFocus?: boolean }) => (
    <input
      className={`contact-address-${part}`}
      value={address[part] ?? ""}
      placeholder={t(PART_NAME[part])}
      aria-label={t("contacts.addressPart", { part: t(PART_NAME[part]), n })}
      autoComplete="off"
      autoFocus={extra?.autoFocus}
      onChange={(e) => onChange({ [part]: e.target.value || null })}
    />
  );
  const street = address.street ?? "";
  return (
    <li className="contact-address-edit">
      <RemoveField label={t("contacts.addressRemove", { n })} onRemove={onRemove} />
      <span className="contact-label-cell">
      <Picker
        label={t("contacts.addressLabel", { n })}
        className="contact-label-pick"
        value={typing ? CUSTOM : (match ?? "")}
        onChange={(v) => {
          onCustom(v === CUSTOM);
          if (v !== CUSTOM) onChange({ label: v || null });
        }}
        options={[
          ...(address.label === null && !typing ? [{ value: "", label: t("contacts.kindLower.address") }] : []),
          ...ADDRESS_LABELS.map((v) => ({ value: v, label: labelText(words, v) })),
          { value: CUSTOM, label: t("contacts.custom") },
        ]}
      />
      {typing && (
        <input
          className="contact-method-label contact-address-custom"
          value={address.label ?? ""}
          placeholder={t("contacts.customLabelPlaceholder")}
          aria-label={t("contacts.addressCustomLabel", { n })}
          onChange={(e) => onChange({ label: e.target.value || null })}
        />
      )}
      </span>
      <div className="contact-address-fields">
        <textarea
          className="contact-address-street"
          value={street}
          rows={street.split("\n").length}
          placeholder={t("contacts.street")}
          aria-label={t("contacts.addressPart", { part: t("contacts.street"), n })}
          autoFocus={autoFocus}
          onChange={(e) => onChange({ street: e.target.value || null })}
          onKeyDown={(e) => {
            // Return saves, as in every other field; Shift-Return starts another line.
            if (e.key === "Enter" && !e.shiftKey && !composing(e)) {
              e.preventDefault();
              e.currentTarget.form?.requestSubmit();
            }
          }}
        />
        <div className="contact-address-line">
          {field("city")}
          {field("state")}
          {field("postalCode")}
        </div>
        {field("country")}
      </div>
    </li>
  );
}
