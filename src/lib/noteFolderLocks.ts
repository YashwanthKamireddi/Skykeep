import { useEffect, useMemo, useState, useSyncExternalStore } from "react";
import { api, type NoteFolder } from "./ipc";
import { useRevision } from "./sync";

const PREFIX = "skykeep.notes.folderLock.";
const SHARED_KEY = "skykeep.notes.sharedLock";
const SHARED_ITEM = "@shared";
export const SHARED_LOCK_ID = "@skykeep-shared-lock";
const CHANGED = "skykeep:note-folder-locks-changed";
const ITERATIONS = 600_000;

type Verifier = { salt: string; hash: string };
export type FolderLocks = ReadonlyMap<string, string>;
type SharedLock = { verifier: string; items: string[] };

function storedSharedLock(): SharedLock | null {
  const value = localStorage.getItem(SHARED_KEY);
  return value === null ? null : JSON.parse(value) as SharedLock;
}

export function protectionScope(locks: FolderLocks, id: string): string {
  return locks.get(id) === SHARED_ITEM ? SHARED_LOCK_ID : id;
}

export function isProtectionLocked(locks: FolderLocks, opened: FolderLocks | undefined, id: string): boolean {
  if (!locks.has(id)) return false;
  const scope = protectionScope(locks, id);
  return opened?.get(scope) !== locks.get(scope);
}

/** Separate individually protected notes from folder GUIDs without changing existing verifiers. */
export const noteProtectionId = (guid: string) => "note:" + guid;

function snapshot(): string {
  const values: [string, string][] = [];
  for (let i = 0; i < localStorage.length; i++) {
    const key = localStorage.key(i);
    if (!key?.startsWith(PREFIX)) continue;
    const value = localStorage.getItem(key);
    if (value !== null) values.push([key.slice(PREFIX.length), value]);
  }
  const entries = new Map(values);
  const shared = storedSharedLock();
  if (shared) {
    entries.set(SHARED_LOCK_ID, shared.verifier);
    for (const id of shared.items) entries.set(id, SHARED_ITEM);
  }
  return JSON.stringify([...entries].sort());
}

function subscribe(update: () => void) {
  window.addEventListener("storage", update);
  window.addEventListener(CHANGED, update);
  return () => {
    window.removeEventListener("storage", update);
    window.removeEventListener(CHANGED, update);
  };
}

export function useNoteFolderLocks(): FolderLocks {
  const stored = useSyncExternalStore(subscribe, snapshot);
  return useMemo(() => new Map<string, string>(JSON.parse(stored)), [stored]);
}

export function folderLockIndex(folders: NoteFolder[], locks: FolderLocks, opened?: FolderLocks) {
  const parents = new Map(folders.map((folder) => [folder.guid, folder.parentGuid]));
  const checked = new Map<string, string | null>();
  return (folder: string | null): string | null => {
    if (!folder || !locks.size) return null;
    if (checked.has(folder)) return checked.get(folder) ?? null;
    const visited = new Set<string>();
    let blocked: string | null = null;
    for (let id: string | null = folder; id && !visited.has(id); id = parents.get(id) ?? null) {
      if (isProtectionLocked(locks, opened, id)) blocked = id;
      visited.add(id);
    }
    checked.set(folder, blocked);
    return blocked;
  };
}

async function derive(password: string, salt: string): Promise<string> {
  const key = await crypto.subtle.importKey("raw", new TextEncoder().encode(password), "PBKDF2", false, ["deriveBits"]);
  const bits = await crypto.subtle.deriveBits({
    name: "PBKDF2",
    salt: Uint8Array.from(atob(salt), (byte) => byte.charCodeAt(0)),
    iterations: ITERATIONS,
    hash: "SHA-256",
  }, key, 256);
  return btoa(String.fromCharCode(...new Uint8Array(bits)));
}

export async function makeFolderVerifier(password: string): Promise<string> {
  const salt = btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(16))));
  return JSON.stringify({ salt, hash: await derive(password, salt) } satisfies Verifier);
}

export async function matchesFolderPassword(password: string, stored: string): Promise<boolean> {
  const { salt, hash } = JSON.parse(stored) as Verifier;
  return (await derive(password, salt)) === hash;
}

function changeProtection(update: () => boolean): Promise<boolean> {
  const write = () => {
    const changed = update();
    if (changed) window.dispatchEvent(new Event(CHANGED));
    return changed;
  };
  return navigator.locks ? navigator.locks.request(SHARED_KEY, write) : Promise.resolve().then(write);
}

/** Publish the shared verifier and all its item references in one storage write. */
export function addSharedProtection(ids: string[], expectedShared: string | null, verifier: string, legacy: FolderLocks = new Map()): Promise<boolean> {
  return changeProtection(() => {
    const shared = storedSharedLock();
    if ((shared?.verifier ?? null) !== expectedShared) return false;
    for (const [id, value] of legacy) {
      if (localStorage.getItem(PREFIX + id) !== value) return false;
    }
    const items = [...new Set([...(shared?.items ?? []), ...ids])];
    localStorage.setItem(SHARED_KEY, JSON.stringify({ verifier, items } satisfies SharedLock));
    for (const id of legacy.keys()) localStorage.removeItem(PREFIX + id);
    return true;
  });
}

export function removeProtection(id: string, scope: string, verifier: string): Promise<boolean> {
  return changeProtection(() => {
    if (scope === SHARED_LOCK_ID) {
      const shared = storedSharedLock();
      if (!shared || shared.verifier !== verifier || !shared.items.includes(id)) return false;
      const items = shared.items.filter((item) => item !== id);
      if (items.length) localStorage.setItem(SHARED_KEY, JSON.stringify({ ...shared, items }));
      else localStorage.removeItem(SHARED_KEY);
    } else {
      if (localStorage.getItem(PREFIX + id) !== verifier) return false;
      localStorage.removeItem(PREFIX + id);
    }
    return true;
  });
}

/** Find pre-update items that use the password just confirmed. */
export async function matchingLegacyProtections(locks: FolderLocks, password: string, verified?: string): Promise<FolderLocks> {
  const matched = new Map<string, string>();
  const entries = [...locks].filter(([id]) => id !== SHARED_LOCK_ID && protectionScope(locks, id) === id);
  for (let from = 0; from < entries.length; from += 4) {
    await Promise.all(entries.slice(from, from + 4).map(async ([id, verifier]) => {
      if (id === verified || await matchesFolderPassword(password, verifier)) matched.set(id, verifier);
    }));
  }
  return matched;
}

/** For pickers and search outside the folder pane, identify notes whose content can appear in the results. */
export function usePublicNoteIds() {
  const locks = useNoteFolderLocks();
  const version = useRevision("notes");
  const [checked, setChecked] = useState<{ locks: FolderLocks; version: number; ids: Set<string> } | null>(null);
  useEffect(() => {
    if (!locks.size) return;
    let live = true;
    Promise.all([api.noteFolders(), api.notesIn(null)]).then(([folders, notes]) => {
      if (!live || !Array.isArray(folders) || !Array.isArray(notes)) return;
      const protectedFolder = folderLockIndex(folders, locks);
      setChecked({ locks, version, ids: new Set(notes.filter((note) => !protectedFolder(note.folderGuid) && !locks.has(noteProtectionId(note.guid))).map((note) => note.guid)) });
    }, () => {});
    return () => { live = false; };
  }, [locks, version]);
  if (!locks.size) return null;
  return checked?.locks === locks && checked.version === version ? checked.ids : HIDDEN;
}
const HIDDEN = new Set<string>();
