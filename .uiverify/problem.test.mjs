// The engine's problem kinds (quince_core::problem) and the words the window says them with.
//
//   node --test .uiverify/problem.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { problemKey, problemText } from "../src/lib/problem.ts";
import { setLanguage, wordsNow } from "../src/lib/i18n.ts";

await setLanguage("en");

// Every code the engine can send, read from where it is written: a kind added there without
// words here fails below rather than reaching a German reader in English.
const rust = readFileSync(new URL("../crates/quince-core/src/problem.rs", import.meta.url), "utf8");
const codes = [...rust.matchAll(/Kind::\w+ => "([a-z-]+)"/g)].map((m) => m[1]);
const locales = ["en", "de", "es", "fr", "id", "zh-CN", "zh-TW"].map((lang) =>
  JSON.parse(readFileSync(new URL(`../src/locales/${lang}.json`, import.meta.url), "utf8")),
);
const has = (strings, key) => typeof key.split(".").reduce((o, k) => o?.[k], strings) === "string";

test("every kind but unknown has words, in every language", () => {
  assert.ok(codes.length >= 10, `read ${codes.length} codes`);
  for (const code of codes) {
    const said = problemKey(code, { seconds: 5, minutes: 20 });
    if (code === "unknown") {
      assert.equal(said, null);
      continue;
    }
    assert.ok(said, `${code} has no words`);
    for (const strings of locales) assert.ok(has(strings, said.key), `${said.key} missing in a locale`);
  }
});

test("a wait is said with its count; without one, busy is plain busy", () => {
  assert.deepEqual(problemKey("busy", { minutes: 20 }), { key: "problem.busyMinutesMany", count: 20 });
  assert.deepEqual(problemKey("busy", undefined), { key: "problem.busy" });
  assert.deepEqual(problemKey("cooling-down", { seconds: 1 }), { key: "problem.coolingDownOne", count: 1 });
  assert.equal(problemKey("cooling-down", undefined), null);
});

test("a kind the window doesn't know is said as the engine's English", () => {
  const words = wordsNow();
  assert.equal(problemText({ kind: "unknown", detail: "Already signing in." }, words), "Already signing in.");
  assert.equal(problemText({ kind: "from-a-newer-engine", detail: "As it came." }, words), "As it came.");
  assert.equal(problemText({ kind: null, detail: "Bare sentence." }, words), "Bare sentence.");
  assert.equal(
    problemText({ kind: "refused", params: { reason: "Apple's reason." }, detail: "Apple's reason." }, words),
    "Apple's reason.",
  );
});

test("Photos being prepared is said in the reader's language", async () => {
  await setLanguage("de");
  assert.equal(problemText({ kind: "preparing", detail: "Apple is still preparing" }, wordsNow()), locales[1].sync.photosPreparing);
  await setLanguage("en");
});
