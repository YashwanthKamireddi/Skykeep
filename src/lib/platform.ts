// Which system the window runs on, for the few places that differ: WebView2 says "Windows NT"
// in its user agent, WebKitGTK says "Linux".
export const onWindows = typeof navigator !== "undefined" && /Windows/.test(navigator.userAgent);

/** This window's label, to ask the window plugin about it by; undefined when it is not a
 *  Tauri window. Read from the page's own metadata: `@tauri-apps/api/window` for this was a
 *  quarter of the code a window had to read before it could draw anything. */
export function windowLabel(): string | undefined {
  try {
    return (window as { __TAURI_INTERNALS__?: { metadata?: { currentWindow?: { label?: string } } } }).__TAURI_INTERNALS__?.metadata?.currentWindow?.label;
  } catch {
    return undefined;
  }
}
