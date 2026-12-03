// An item asked for from another app's window arrives in the new window's address as the
// backend writes it (apps.rs `reveal`): the request's JSON, as UTF-8, in URL-safe base64
// without padding. Read back with atob alone, every character past ASCII came out as its
// bytes: a note found by "Café" or "日記" searched for "CafÃ©" and garbage.
import { test } from "node:test";
import assert from "node:assert/strict";
import { revealInAddress } from "../src/lib/reveal.ts";

/** As apps.rs makes it: URL_SAFE_NO_PAD over the JSON's UTF-8 bytes. */
const address = (r) => Buffer.from(JSON.stringify(r), "utf8").toString("base64url");

test("a request in plain ASCII is read as it was written", () => {
  const r = { screen: "notes", id: "n1", query: "groceries" };
  assert.deepEqual(revealInAddress(address(r)), r);
});

test("accents, other scripts and emoji arrive whole", () => {
  for (const query of ["Café crème", "日記", "Привет", "मराठी", "🎂 birthday", "á"]) {
    const r = { screen: "notes", id: "n1", query, within: "Ordner Ü" };
    assert.deepEqual(revealInAddress(address(r)), r, query);
  }
});

test("an address that is not a request is nothing", () => {
  assert.equal(revealInAddress("%%%"), null);
  assert.equal(revealInAddress(address("just a string")), null);
  assert.equal(revealInAddress(Buffer.from("{not json", "utf8").toString("base64url")), null);
});
