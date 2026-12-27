// What a window loads before it can draw, read from the built bundle (dist/, `npm run build`).
//
// Every window is the same page: the entry chunk, then the one screen it shows, fetched when it
// is asked for (Library.tsx). Whatever a chunk imports statically comes with it, so one stray
// import moves a whole screen's code into every window that opens another one: Settings, the
// window everyone sees first, imported Photos' unlock sheet from PhotosView and so loaded all of
// Photos (134 kB) to show its own pane. These checks keep each screen's code to its own window
// and hold the bytes parsed before a first paint under a ceiling, so growth there is a choice.
//
// Ceilings are the measured size plus room for ordinary work; one that fails is either a stray
// import to undo or a size to raise here on purpose, with the reason in the commit.
//
//   npm run build && node --test .uiverify/bundle.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";

const dist = new URL("../dist/", import.meta.url);
const assets = new URL("assets/", dist);
const built = existsSync(new URL("index.html", dist));

/** Kilobytes on disk, before compression: what the engine parses. */
const KB = (files) => Math.round([...files].reduce((n, f) => n + statSync(new URL(f, assets)).size, 0) / 1024);

/** The chunks `file` imports statically, and theirs, and so on: what loads with it. */
function closure(file, seen = new Set()) {
  if (seen.has(file)) return seen;
  seen.add(file);
  const code = readFileSync(new URL(file, assets), "utf8");
  for (const m of code.matchAll(/(?:\bfrom|\bimport)\s*"\.\/([\w.-]+\.js)"/g)) closure(m[1], seen);
  return seen;
}

const SCREENS = ["NotesView", "RemindersView", "CalendarView", "ContactsView", "PhotosView", "DriveView", "SettingsView"];

// Measured 2 Dec 2026, in KiB as built (minified, uncompressed): the entry and its imports 599,
// then 286 once each window read only its own language (#415) and Settings stopped loading Photos (#410);
// each screen with what it alone imports: Notes 374, Photos 219, Reminders 195, Calendar 175,
// Drive 146, Settings 137 (294 while it pulled in Photos), Contacts 127.
// 13 Dec 2026, React 19 and the React Compiler: the entry 385 (React 19's own code is larger),
// and each screen larger by the compiler's memo caches, which are what let a screen redraw only
// what changed: Notes 439, Photos 288, Reminders 266, Calendar 257, Settings 220, Drive 205,
// Contacts 199 (each with the 73 kB they all share outside the entry).
// 13 Dec 2026, English read as every other language is (a file of its own, not in the page): the
// entry 307, React 19 included.
// 24 Dec 2026, one date field and one time field for every app (DateField, TimeField, with the
// Mac's segments and a month to pick from), and Reminders' details as an Info popover: Reminders
// 297, Calendar 291, Photos 320 (Adjust Date and Time takes the two fields).
// 27 Dec 2026, the password field with its Caps Lock mark (Add CalDAV Account): Calendar 296, from 294.
const ENTRY_CEILING = 330;
const SCREEN_CEILING = { NotesView: 480, PhotosView: 330, RemindersView: 305, CalendarView: 300, DriveView: 230, SettingsView: 245, ContactsView: 220 };

test("the bundle is built", { skip: !built && "no dist/: run npm run build first" }, () => {
  assert.ok(readdirSync(assets).some((f) => f.endsWith(".js")));
});

test("no screen's code loads another screen's", { skip: !built && "no dist/" }, () => {
  const files = readdirSync(assets);
  for (const screen of SCREENS) {
    const own = files.find((f) => f.startsWith(`${screen}-`) && f.endsWith(".js"));
    assert.ok(own, `${screen}'s chunk is missing from dist/assets: is it still loaded lazily (Library.tsx)?`);
    const others = [...closure(own)].filter((f) => f !== own && SCREENS.some((s) => f.startsWith(`${s}-`)));
    assert.deepEqual(others, [], `${screen} imports ${others.join(", ")} statically, so its window loads that screen too`);
  }
});

test("what every window parses before its first paint stays under its ceiling", { skip: !built && "no dist/" }, () => {
  const html = readFileSync(new URL("index.html", dist), "utf8");
  const entry = html.match(/src="\/assets\/([\w.-]+\.js)"/)?.[1];
  assert.ok(entry, "no entry script in dist/index.html");
  const size = KB(closure(entry));
  assert.ok(size <= ENTRY_CEILING, `the entry and its imports are ${size} kB, over ${ENTRY_CEILING} kB`);
});

test("each screen's own code stays under its ceiling", { skip: !built && "no dist/" }, () => {
  const html = readFileSync(new URL("index.html", dist), "utf8");
  const shared = closure(html.match(/src="\/assets\/([\w.-]+\.js)"/)[1]);
  const files = readdirSync(assets);
  for (const screen of SCREENS) {
    const own = files.find((f) => f.startsWith(`${screen}-`) && f.endsWith(".js"));
    const size = KB([...closure(own)].filter((f) => !shared.has(f)));
    assert.ok(size <= SCREEN_CEILING[screen], `${screen} loads ${size} kB of its own, over ${SCREEN_CEILING[screen]} kB`);
  }
});
