import { plural as pluralNow, t as translate, type Key, type Params, type Words } from "./i18n.ts";

/**
 * What went wrong, as the engine names it (quince_core::problem): a kind, what its sentence
 * fills in, and the English sentence as the detail. The window says the kind in the reader's
 * language; the detail goes to Report a Problem, and is what a kind this window doesn't know
 * is said as — English, as every error was before kinds.
 */
export type Problem = {
  kind: string;
  params?: Params;
  detail: string;
};

/** Each kind's sentence. `unknown` has none: its detail is the only words there are. */
const SAYS: Record<string, Key> = {
  offline: "problem.offline",
  busy: "problem.busy",
  "sign-in-again": "problem.signInAgain",
  refused: "problem.refused",
  "quota-full": "problem.quotaFull",
  "not-found": "problem.notFound",
  "read-only": "drive.sharedReadOnly",
  "disk-full": "problem.diskFull",
  preparing: "sync.photosPreparing",
  paused: "problem.paused",
  conflict: "problem.conflict",
  held: "problem.held",
  "bad-credentials": "signin.accountOrPasswordIncorrect",
  "account-locked": "problem.accountLocked",
  "bad-code": "problem.badCode",
  "sign-in-down": "problem.signInDown",
  "sign-in-wait": "problem.signInWait",
  keyring: "problem.keyring",
  "account-step": "problem.accountStep",
};

/**
 * Kinds said with a count when the engine sent one: the key of their One/Many pair, without its
 * ending, and the param counted. Busy without a wait is plain busy; a cool-down without its
 * seconds has no sentence of its own, and is its detail.
 */
const COUNTED: Record<string, { key: string; count: string }> = {
  busy: { key: "problem.busyMinutes", count: "minutes" },
  "cooling-down": { key: "problem.coolingDown", count: "seconds" },
};

/**
 * The key a kind is said with, and the count it is said for, or null for a kind with no
 * words of its own (unknown, or one a newer engine sent).
 */
export function problemKey(
  kind: string | null | undefined,
  params: Params | undefined,
  plural: (n: number) => "One" | "Many" = pluralNow,
): { key: Key; count?: number } | null {
  if (!kind) return null;
  const counted = COUNTED[kind];
  const n = counted ? Number(params?.[counted.count]) : NaN;
  if (counted && Number.isFinite(n)) return { key: `${counted.key}${plural(n)}` as Key, count: n };
  return Object.prototype.hasOwnProperty.call(SAYS, kind) ? { key: SAYS[kind] } : null;
}

/**
 * A problem in the reader's language: its kind's sentence, filled in, or — for a kind without
 * one — the English detail. `words` while drawing (`useI18n`); left out, the window's words now.
 */
export function problemText(
  p: { kind?: string | null; params?: Params; detail?: string | null },
  words?: Pick<Words, "t" | "plural">,
): string {
  const t = words?.t ?? translate;
  const said = problemKey(p.kind, p.params, words?.plural);
  if (!said) return p.detail ?? "";
  return t(said.key, { ...p.params, ...(said.count === undefined ? {} : { count: said.count }) });
}

/** Whether a command's failure is a problem with a kind, rather than a bare sentence. */
export function isProblem(e: unknown): e is Problem {
  return (
    typeof e === "object" &&
    e !== null &&
    typeof (e as Problem).kind === "string" &&
    typeof (e as Problem).detail === "string"
  );
}
