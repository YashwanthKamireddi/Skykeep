// Connections' sample data for the browser suites, as the stub reads it (stub.mjs, `connRows`):
// a page script, so it is passed to addInitScript and reads only its one argument. Times are
// counted from now, in the page.
//
//   apps:    "three" — Claude in use with Notes and Reminders, Cursor paused for being unused,
//            LM Studio added and never used; "limit" — Claude paused over its limit; "none".
//   lines:   a few days of Activity, one line in every state a line can be in, each in parts
//            beside its English as the broker keeps it (quince-connect words.rs).
//   waiting: changes waiting for the person, each an ApprovalView in part, `expiresIn` seconds
//            from now (180 by default, as the broker waits).
export function seedConnections({ apps = "three", lines = true, waiting = [], removedTrying = false } = {}) {
  const now = Math.floor(Date.now() / 1000);
  const DAY = 86400;
  window.__connections =
    apps === "none"
      ? []
      : apps === "limit"
        ? [{ id: "c1", name: "Claude", createdAt: now - 4 * DAY, lastUsedAt: now - 120, pausedAt: now - 60, pausedWhy: "limit", access: [["reminders", "full"]] }]
        : [
            { id: "c1", name: "Claude", createdAt: now - 4 * DAY, lastUsedAt: now - 240, access: [["notes", "add"], ["reminders", "full"]] },
            { id: "c2", name: "Cursor", createdAt: now - 120 * DAY, lastUsedAt: now - 95 * DAY, pausedAt: now - 5 * DAY, pausedWhy: "unused", access: [["reminders", "read"]] },
            { id: "c3", name: "LM Studio", createdAt: now - 3600, access: [] },
          ];
  // An app removed while its old setup is still being tried: said, with Add Again.
  if (removedTrying) window.__connections.push({ id: "c9", name: "Old Claude", createdAt: now - 30 * DAY, removedAt: now - 2 * DAY, oldKeyAt: now - 3600, access: [] });
  const change = (id, n, state, outboxId = null) => ({ id: id * 10 + n, activityId: id, outboxId, service: "reminders", record: `r${id}${n}`, kind: "create", state });
  window.__activity = !lines || apps === "none" ? [] : [
    { id: 1, clientId: "c1", at: now - 3 * DAY, service: "notes", tool: "notes_search", what: "read", sentence: "read 3 notes", count: 3,
      words: { key: "read", noun: "note", count: 3 },
      items: JSON.stringify([{ id: "n1", title: "Trip plan" }, { id: "n2", title: "Groceries" }, { id: "n3", title: "Books to read" }]) },
    { id: 2, clientId: "c2", at: now - DAY - 3600, service: "reminders", tool: "reminders_complete", what: "write", sentence: "completed “Call the bank”",
      words: { key: "did", act: "reminderComplete", service: "reminders", verb: "complete", count: 1, title: "Call the bank" },
      items: JSON.stringify([{ id: "r21", title: "Call the bank" }]), changes: [change(2, 1, "synced")] },
    { id: 3, clientId: "c1", at: now - 900, service: "notes", tool: "notes_create", what: "write", sentence: "added the note “Packing list” to Notes",
      words: { key: "did", act: "noteAdd", service: "notes", verb: "create", count: 1, title: "Packing list", place: "Notes" },
      items: JSON.stringify([{ id: "n9", title: "Packing list" }]), changes: [{ ...change(3, 1, "refused", 77), service: "notes" }] },
    { id: 4, clientId: "c1", at: now - 600, service: "reminders", tool: "reminders_create", what: "denied", sentence: "wanted to add 3 reminders to Groceries",
      words: { key: "wanted", act: "reminderAdd", service: "reminders", verb: "create", count: 3, place: "Groceries" },
      reason: "The person didn't allow this change in Skykeep (or didn't answer within 3 minutes). Nothing was changed." },
    { id: 5, clientId: "c1", at: now - 300, service: "reminders", tool: "reminders_create", what: "write", sentence: "added “Buy milk” to Groceries",
      words: { key: "did", act: "reminderAdd", service: "reminders", verb: "create", count: 1, title: "Buy milk", place: "Groceries" },
      items: JSON.stringify([{ id: "r51", title: "Buy milk" }]), changes: [change(5, 1, "waiting", 55)] },
    { id: 6, clientId: "c1", at: now - 120, service: "reminders", tool: "reminders_create", what: "write", sentence: "added 2 reminders to Groceries",
      words: { key: "did", act: "reminderAdd", service: "reminders", verb: "create", count: 2, place: "Groceries" },
      items: JSON.stringify([{ id: "r61", title: "Eggs" }, { id: "r62", title: "Bread" }]), changes: [change(6, 1, "synced"), change(6, 2, "synced")] },
  ];
  // Apple's reason for the refused note, as the outbox keeps it.
  window.__outbox = { waiting: [], refused: [{ id: 77, service: "notes", record: "n9", kind: "create", reason: "iCloud refused this note.", madeAt: now - 900, content: "Packing list" }] };
  window.__approvals = waiting.map(({ expiresIn = 180, ...a }) => ({ createdAt: now, expiresAt: now + expiresIn, ...a }));
}
