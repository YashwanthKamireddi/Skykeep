import type { Words } from "./i18n.ts";

/**
 * Which links Skykeep opens. Much of what the window shows was written by someone else — a
 * shared note, a shared list, an invitation, a public calendar — so a link's address is theirs
 * to choose, and the computer's opener runs whatever an address names: a `file:` link on a
 * share, a `search-ms:` query, a `.desktop` file. Only the kinds a person means by "a link" go
 * out: a web page, an email, a call, a place on a map. Anything else stays text.
 *
 * The same list is kept in Rust, where the window's navigation is refused (lib.rs, `links`),
 * so a link that slips past this still goes nowhere.
 */

/** The kinds of address handed to the computer: everything else is refused. */
const OUTSIDE_SCHEMES = ["http:", "https:", "mailto:", "tel:", "geo:"] as const;

/** What a link Skykeep will not open says, in the interface's language: drawn with the
 *  window's words (`useI18n`), or `wordsNow()` when clicked. */
export const refusedLink = ({ t }: Words) => t("common.refusedLink");

/** A place or an address on one line, for the map app this computer opens `geo:` links with. */
export const mapsHref = (place: string) => `geo:0,0?q=${encodeURIComponent(place.split("\n").join(", "))}`;

/** A link to a note asked to be followed: the Notes screen (NotesView) opens it, at the
 *  section the link names if it names one. */
export const OPEN_NOTE_EVENT = "quince:open-note";
export type NoteLink = { note: string; section: string | null };

/** The note an Apple Notes link points at, as the library names it: `applenotes:note/<id>?…`
 * carries the note's record name, lower-cased (measured on his "Link feature of notes"). */
export function linkedNote(href: string): string | null {
  const m = /^applenotes:(?:\/\/)?note\/([0-9a-f-]{36})/i.exec(href);
  if (m) return m[1].toUpperCase();
  const shown = /^applenotes:(?:\/\/)?showNote\?([^#]*)(?:#.*)?$/i.exec(href.trim());
  if (!shown) return null;
  const id = [...new URLSearchParams(shown[1])].find(([name]) => name.toLowerCase() === "identifier")?.[1];
  return id && /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(id) ? id.toUpperCase() : null;
}

/** The section of the note a link goes to: the id of its heading's paragraph, as Notes' own
 *  "Link to Section" names it (`…&paragraphID=<id>`); null for a link to the whole note. */
export function linkedSection(href: string): string | null {
  const query = /^applenotes:[^?#]*\?([^#]*)/i.exec(href.trim())?.[1] ?? "";
  const id = [...new URLSearchParams(query)].find(([name]) => name.toLowerCase() === "paragraphid")?.[1];
  return id && /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(id) ? id.toUpperCase() : null;
}

/** The link to a section of a note, as Notes writes it. */
export const sectionHref = (note: string, section: string) =>
  `applenotes://showNote?identifier=${note.toUpperCase()}&paragraphID=${section.toUpperCase()}`;

/**
 * The address to hand to the computer for a link, or null when it is not one Skykeep opens.
 * Read as the engine reads it (WHATWG URL), so tabs, newlines, case and leading spaces cannot
 * dress one scheme up as another.
 */
export function outsideHref(href: string | null | undefined): string | null {
  if (!href) return null;
  let url: URL;
  try {
    url = new URL(href.trim());
  } catch {
    return null;
  }
  if (!(OUTSIDE_SCHEMES as readonly string[]).includes(url.protocol)) return null;
  // A web address names a host; `http:foo` or `https:///x` is not one.
  if ((url.protocol === "http:" || url.protocol === "https:") && !url.hostname) return null;
  return url.href;
}
