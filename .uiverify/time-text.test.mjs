// A time field, typed or pasted into freely: what the field itself shows, in every language
// Skykeep speaks, is read back as the same time. One that isn't read is dropped without a word.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readTime } from "../src/components/timeText.ts";

const EN = { am: "AM", pm: "PM" };
const periods = (lang) => {
  const word = (h) =>
    new Intl.DateTimeFormat(lang, { hour: "numeric", hourCycle: "h12" }).formatToParts(new Date(2000, 0, 1, h)).find((p) => p.type === "dayPeriod")?.value ?? "";
  return { am: word(9), pm: word(21) };
};

test("what a field shows is read back, in each language and on either clock", () => {
  for (const lang of ["en-US", "es", "de", "fr", "id", "zh-CN", "zh-TW"])
    for (const hourCycle of ["h12", "h23"])
      for (const [h, m, s] of [[0, 0, 0], [0, 5, 9], [9, 30, 0], [11, 59, 59], [12, 0, 0], [15, 30, 45], [23, 59, 1]])
        for (const seconds of [false, true]) {
          const text = new Intl.DateTimeFormat(lang, { hour: "numeric", minute: "2-digit", ...(seconds ? { second: "2-digit" } : {}), hourCycle }).format(new Date(2000, 0, 1, h, m, s));
          // On a 24-hour clock, 1:00 to 7:59 is what it says.
          assert.deepEqual(readTime(text, hourCycle === "h12", periods(lang)), [h, m, seconds ? s : null], `${lang} ${text}`);
        }
});

test("times as people write them are read as before", () => {
  const read = (t, twelve = true) => readTime(t, twelve, EN);
  assert.deepEqual(read("9"), [9, 0, null]);
  assert.deepEqual(read("3"), [15, 0, null]);
  assert.deepEqual(read("3", false), [3, 0, null]);
  assert.deepEqual(read("930"), [9, 30, null]);
  assert.deepEqual(read("1530"), [15, 30, null]);
  assert.deepEqual(read("9.30pm"), [21, 30, null]);
  assert.deepEqual(read("930p"), [21, 30, null]);
  assert.deepEqual(read("9 a.m."), [9, 0, null]);
  assert.deepEqual(read("3:30 p. m."), [15, 30, null]);
  assert.deepEqual(read("12am"), [0, 0, null]);
  assert.deepEqual(read("noon"), [12, 0, null]);
  assert.deepEqual(read("midnight"), [0, 0, null]);
  // English is understood whatever the clock's own words are.
  assert.deepEqual(readTime("3:30 pm", true, periods("zh-TW")), [15, 30, null]);
});

test("what is not a time is not one", () => {
  for (const t of ["", "25", "9:60", "9:30:60", "13pm", "0am", "下午", "hello", "9:3", "12345"]) assert.equal(readTime(t, true, periods("zh-TW")), null, t);
});
