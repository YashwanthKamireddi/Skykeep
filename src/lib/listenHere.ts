/**
 * Listening for an event the backend addresses to ONE window (`emit_to(label, …)`): a reveal,
 * a flush, a capture, a file arriving, Calendar's New Event.
 *
 * Tauri's `listen` hears an event sent to ANY window. Skykeep's own window heard a note's reveal
 * meant for the Notes window, took it for a request to show Notes, and asked the backend to
 * reveal it again, which showed the Notes window and sent the reveal again: the two windows
 * passed it back and forth for good, and a closed Notes window kept coming back (2 Dec 2026).
 * This hears only what is sent to this window, and what is sent to every window.
 */
import { listen, type EventCallback, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";

export function listenHere<T>(event: string, handler: EventCallback<T>): Promise<UnlistenFn> {
  let label: string;
  try {
    label = getCurrentWebviewWindow().label;
  } catch {
    // Outside a Tauri window (the test harness): nothing to tell apart.
    return listen<T>(event, handler);
  }
  return listen<T>(event, handler, { target: { kind: "AnyLabel", label } });
}
