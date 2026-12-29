import type { Words } from "./i18n";

/**
 * A failed update in a few words, for a line that has room for only that: the Home tiles and an
 * app's own sidebar foot. The whole sentence goes in the line's tooltip and in what it says to a
 * screen reader. The sentence as the line itself ("iCloud is busy right now. Nothing was
 * changed — try again in a minute.") was cut off mid-word wherever it stood.
 *
 * Told by the failure's kind (quince_core::problem); a failure that came without one (a
 * command's bare sentence) is told by its English words, as before kinds.
 */
export function shortFailure({ t }: Words, kind: string | null | undefined, detail: string | null | undefined): string {
  if (kind === "busy") return t("launcher.busyRetrying");
  if (kind === "offline") return t("launcher.offlineRetrying");
  if (kind === "sign-in-again") return t("ui.signInAgain");
  if (kind && kind !== "unknown") return t("launcher.didntUpdate");
  const d = (detail ?? "").toLowerCase();
  if (d.includes("busy")) return t("launcher.busyRetrying");
  if (d.includes("connection") || d.includes("offline") || d.includes("reach") || d.includes("took too long")) return t("launcher.offlineRetrying");
  return t("launcher.didntUpdate");
}
