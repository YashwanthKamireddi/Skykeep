// Adjust Date and Time: a photo whose date was not touched is not a changed one, and a date
// given is the date saved — around the days the clocks move, too. Run in a zone that moves.
process.env.TZ = "America/New_York";
import { test } from "node:test";
import assert from "node:assert/strict";
import { clockOf, momentOf } from "../src/screens/photos/adjusted.ts";

const s = (iso) => Date.parse(iso) / 1000;

test("opened and left alone, a photo keeps its moment", () => {
  for (const iso of [
    // 2:30 on 2 April: skipped in 2000, an hour like any other in 2026.
    "2026-04-02T02:30:00-04:00",
    "2026-04-03T02:30:00-04:00",
    // 1:30 on 1 November 2026, both times it came.
    "2026-11-01T01:30:00-04:00",
    "2026-11-01T01:30:00-05:00",
    "2026-07-09T17:45:12-04:00",
    "2024-02-29T12:00:00-05:00",
  ]) assert.equal(momentOf(clockOf(s(iso)), s(iso)), s(iso), iso);
});

test("a photo from any hour of any day of a year keeps its moment", () => {
  for (let at = s("2026-01-01T00:30:00-05:00"); at < s("2027-01-01T00:00:00-05:00"); at += 3600) assert.equal(momentOf(clockOf(at), at), at);
});

test("a date given is the date saved", () => {
  const july = s("2026-07-09T17:45:12-04:00");
  const to = (day, h, m, sec = 0) => momentOf({ day, h, m, s: sec }, july);
  assert.equal(to("2026-04-02", 2, 30), s("2026-04-02T02:30:00-04:00"));
  assert.equal(to("2026-01-15", 9, 0, 7), s("2026-01-15T09:00:07-05:00"));
  assert.equal(to("2024-02-29", 0, 0), s("2024-02-29T00:00:00-05:00"));
  // An hour the clocks skipped that day: the one after it, as the calendar has it.
  assert.equal(to("2026-03-08", 2, 30), s("2026-03-08T03:30:00-04:00"));
});
