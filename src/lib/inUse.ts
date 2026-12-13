/**
 * Who is using what now, for the line every window shows while an app connected through
 * Skykeep is at work ("Claude is using Notes"), as a phone shows its microphone dot while an app
 * listens. The broker says so on each request (connections.rs USING); a line goes 30 seconds
 * after an app's last request. Kept small: it is part of every window.
 */
import { useEffect, useState, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

/** An app used a service just now: `{ clientId, name, service, at }`. */
const USING = "quince://connections-using";

/** How long a line stays after an app's last request. */
const KEPT_MS = 30_000;

/** An app at work: its name as the person gave it, and the services it used lately. */
type AtWork = { clientId: string; name: string; services: string[] };

/** The services in the order Settings lists them, so a line never reorders as requests come. */
const ORDER = ["notes", "reminders", "calendar", "contacts"];
const rank = (s: string) => (ORDER.includes(s) ? ORDER.indexOf(s) : ORDER.length);

/** Each app's name and its services' last use (ms). */
const seen = new Map<string, { name: string; services: Map<string, number> }>();
let now: AtWork[] = [];
const watchers = new Set<() => void>();
let timer = 0;
let listening = false;

function settle() {
  const cut = Date.now() - KEPT_MS;
  for (const [id, app] of seen) {
    for (const [service, at] of app.services) if (at <= cut) app.services.delete(service);
    if (app.services.size === 0) seen.delete(id);
  }
  const next = [...seen].map(([clientId, app]) => ({ clientId, name: app.name, services: [...app.services.keys()].sort((a, b) => rank(a) - rank(b)) }));
  // Told only when what the line says changes: an app reading in a loop draws nothing again.
  if (JSON.stringify(next) !== JSON.stringify(now)) {
    now = next;
    watchers.forEach((w) => w());
  }
  window.clearTimeout(timer);
  const oldest = Math.min(...[...seen.values()].flatMap((a) => [...a.services.values()]));
  if (Number.isFinite(oldest)) timer = window.setTimeout(settle, Math.max(0, oldest + KEPT_MS - Date.now()) + 50);
}

function listenOnce() {
  if (listening) return;
  listening = true;
  void listen<{ clientId?: string; name?: string; service?: string }>(USING, (e) => {
    const { clientId, name, service } = e.payload ?? {};
    if (!clientId || !service) return;
    const app = seen.get(clientId) ?? { name: name ?? "", services: new Map() };
    app.name = name ?? app.name;
    app.services.set(service, Date.now());
    seen.set(clientId, app);
    settle();
  }).catch(() => {});
}

const subscribe = (w: () => void) => {
  listenOnce();
  watchers.add(w);
  return () => watchers.delete(w);
};

/** The apps at work now, in the order each began; empty once 30 seconds have passed since each one's last request. */
export function useInUse(): AtWork[] {
  return useSyncExternalStore(subscribe, () => now, () => now);
}

/** Where a window leaves Skykeep's window a word to open Connections on Activity. */
export const ASKED = "skykeep.connections.open";

/** From an app's own window: Skykeep's window, on Settings › Connections › Activity. */
export function openActivityElsewhere() {
  try {
    window.localStorage.setItem(ASKED, JSON.stringify({ at: Date.now() }));
  } catch {
    /* Skykeep's window opens on what it showed last */
  }
  void invoke("settings_open").catch(() => {});
}

/** The time, moved on every `ms` while the window is seen, for times said as "4 min ago": a
 *  component that writes them reads it, so they are written again as it moves. */
export function useTick(ms: number): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const redraw = () => {
      if (!document.hidden) setNow(Date.now());
    };
    const id = window.setInterval(redraw, ms);
    document.addEventListener("visibilitychange", redraw);
    return () => {
      window.clearInterval(id);
      document.removeEventListener("visibilitychange", redraw);
    };
  }, [ms]);
  return now;
}
