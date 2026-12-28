// Clear, in Reminders: "Older Than a Month" on the last days of a long month takes in only what
// is older than a month, not what was ticked off earlier in this one.
import { test } from "node:test";
import assert from "node:assert/strict";
import { monthsBefore } from "../src/lib/monthsBefore.ts";

const noon = (y, m, d) => new Date(y, m - 1, d, 12);
const back = (from, months) => monthsBefore(from, months).getTime();

test("a month before the 31st is the last day of a shorter month", () => {
  assert.equal(back(noon(2026, 3, 31), 1), noon(2026, 2, 28).getTime());
  assert.equal(back(noon(2024, 3, 31), 1), noon(2024, 2, 29).getTime());
  assert.equal(back(noon(2026, 5, 31), 1), noon(2026, 4, 30).getTime());
});

test("six months and a year are kept inside their month too", () => {
  assert.equal(back(noon(2026, 8, 31), 6), noon(2026, 2, 28).getTime());
  assert.equal(back(noon(2024, 2, 29), 12), noon(2023, 2, 28).getTime());
});

test("any other day is the same day and time, across a year's end as well", () => {
  assert.equal(back(noon(2026, 3, 15), 1), noon(2026, 2, 15).getTime());
  assert.equal(back(noon(2026, 1, 31), 1), noon(2025, 12, 31).getTime());
  const now = new Date(2026, 6, 9, 17, 45, 12, 345);
  assert.equal(back(now, 1), new Date(2026, 5, 9, 17, 45, 12, 345).getTime());
  assert.equal(now.getMonth(), 6, "the date given is left as it was");
});
