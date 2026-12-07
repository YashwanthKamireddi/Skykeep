import type { Key } from "../../lib/i18n";

const EDIT_SHORTCUTS = {
  title: ["notes.styleTitle", "Ctrl+1"],
  heading: ["notes.styleHeading", "Ctrl+2"],
  subheading: ["notes.styleSubheading", "Ctrl+3"],
  body: ["notes.styleBody", "Ctrl+4"],
  mono: ["notes.styleMono", "Ctrl+5"],
  bulleted: ["notes.styleBulleted", "Ctrl+6"],
  dashed: ["notes.styleDashed", "Ctrl+7"],
  numbered: ["notes.styleNumbered", "Ctrl+8"],
  quote: ["notes.styleQuote", "Ctrl+9"],
  bold: ["notes.bold", "Ctrl+B"],
  italic: ["notes.italic", "Ctrl+I"],
  underline: ["notes.underline", "Ctrl+U"],
  strike: ["notes.strikethrough", "Ctrl+Shift+X"],
  checklist: ["notes.makeChecklist", "Ctrl+Shift+L"],
  tick: ["settings.shortcutTick", "Ctrl+Shift+U"],
  link: ["notes.addLink", "Ctrl+K"],
  indent: ["notes.increaseIndent", "Ctrl+]"],
  outdent: ["notes.decreaseIndent", "Ctrl+["],
  up: ["notes.moveLineUp", "Ctrl+Alt+ArrowUp"],
  down: ["notes.moveLineDown", "Ctrl+Alt+ArrowDown"],
  noColour: ["notes.noColour", "Ctrl+Shift+F1"],
  purple: ["notes.purple", "Ctrl+Shift+F2"],
  pink: ["notes.pink", "Ctrl+Shift+F3"],
  orange: ["notes.orange", "Ctrl+Shift+F4"],
  mint: ["notes.mint", "Ctrl+Shift+F5"],
  blue: ["notes.blue", "Ctrl+Shift+F6"],
  undo: ["settings.shortcutUndo", "Ctrl+Z"],
  redo: ["settings.shortcutRedo", "Ctrl+Shift+Z"],
  attach: ["notes.addAttachment", "Ctrl+Shift+F7"],
  divider: ["settings.shortcutDivider", "Ctrl+Shift+F8"],
} satisfies Record<string, [Key, string]>;

export type EditorAction = keyof typeof EDIT_SHORTCUTS;
export const NOTE_SHORTCUTS = {
  newNote: ["shortcuts.actions.newNote", "Ctrl+N"],
  newFolder: ["shortcuts.actions.newFolder", "Ctrl+Shift+N"],
  searchFolder: ["shortcuts.actions.searchThisFolder", "Ctrl+F"],
  searchAll: ["shortcuts.actions.searchAllNotes", "Ctrl+Shift+F"],
  previous: ["shortcuts.actions.previousNote", "ArrowUp"],
  next: ["shortcuts.actions.nextNote", "ArrowDown"],
  deleteNote: ["shortcuts.actions.deleteNote", "Ctrl+Delete"],
  finish: ["shortcuts.actions.finishEditing", "Ctrl+S"],
  ...EDIT_SHORTCUTS,
} satisfies Record<string, [Key, string]>;
export function isEditorAction(action: NoteAction): action is EditorAction {
  return action in EDIT_SHORTCUTS;
}

export type NoteAction = keyof typeof NOTE_SHORTCUTS;
export type NoteBindings = Partial<Record<NoteAction, string>>;
export const NOTE_ACTIONS = Object.keys(NOTE_SHORTCUTS) as NoteAction[];
const STORAGE_KEY = "skykeep.notes.shortcuts";
const RESERVED = new Set(["Ctrl+A", "Ctrl+C", "Ctrl+V", "Ctrl+Shift+V", "Ctrl+X"]);

let cachedRaw: string | null | undefined;
let cachedBindings: NoteBindings = {};

export function readNoteBindings(): NoteBindings {
  const raw = localStorage.getItem(STORAGE_KEY);
  if (raw === cachedRaw) return cachedBindings;
  cachedRaw = raw;
  try {
    const parsed: NoteBindings | null = JSON.parse(raw ?? "null");
    cachedBindings = Object.fromEntries(NOTE_ACTIONS.flatMap((action) =>
      typeof parsed?.[action] === "string" ? [[action, parsed[action]]] : []));
  } catch {
    cachedBindings = {};
  }
  return cachedBindings;
}

export function saveNoteBindings(bindings: NoteBindings) {
  localStorage.setItem(STORAGE_KEY, JSON.stringify(bindings));
}

export function noteBinding(action: NoteAction, bindings: NoteBindings) {
  return bindings[action] ?? NOTE_SHORTCUTS[action][1];
}

export function noteChord(event: KeyboardEvent) {
  if (event.isComposing || event.getModifierState("AltGraph")) return "";
  const key = event.key.length === 1 ? event.key.toUpperCase() : event.key;
  if (!event.ctrlKey && !event.metaKey) return !event.altKey && !event.shiftKey && /^Arrow(Up|Down)$/.test(key) ? key : "";
  if (!/^(?:Delete|Backspace|[A-Z0-9]|\[|\]|Arrow(?:Up|Down|Left|Right)|F(?:[1-9]|1[0-2]))$/.test(key)) return "";
  return `Ctrl+${event.altKey ? "Alt+" : ""}${event.shiftKey ? "Shift+" : ""}${key}`;
}

export function noteAction(chord: string) {
  if (!chord) return undefined;
  const bindings = readNoteBindings();
  return NOTE_ACTIONS.find((action) => noteBinding(action, bindings) === chord)
    ?? (chord === "Ctrl+Backspace" && bindings.deleteNote === undefined ? "deleteNote" : undefined)
    ?? (chord === "Ctrl+Y" && bindings.redo === undefined ? "redo" : undefined);
}

export function unavailableChord(chord: string, action: NoteAction, bindings: NoteBindings) {
  return RESERVED.has(chord) || (chord === "Ctrl+Y" && action !== "redo" && bindings.redo === undefined)
    || NOTE_ACTIONS.some((other) => other !== action && noteBinding(other, bindings) === chord);
}
