import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import { promisify } from "node:util";
import { fileURLToPath } from "node:url";
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { StdioServerTransport } from "@modelcontextprotocol/sdk/server/stdio.js";
import { z } from "zod";

const execute = promisify(execFile);
const here = (path) => fileURLToPath(new URL(path, import.meta.url));
const bridgeName = process.platform === "win32" ? "skykeep-mcp-bridge.exe" : "skykeep-mcp-bridge";
const bridge = [
  process.env.SKYKEEP_MCP_BRIDGE,
  here("./bin/" + bridgeName),
  here("../target/debug/" + bridgeName),
  here("../target/release/" + bridgeName),
].find((path) => path && existsSync(path));
const server = new McpServer({ name: "skykeep-notes", version: "0.2.0" });

// Tools that talk to iCloud themselves, and so take longer than a read of the library.
const ONLINE = new Set([
  "attach_file", "create_table", "add_divider", "add_tag", "refresh_tags", "save_attachment", "delete_folder", "list_attachments",
]);

/** One call of the bridge: its answer, or an error carrying what it said. */
async function bridgeCall(name, args) {
  if (!bridge) throw new Error("Skykeep MCP bridge not found. Run cargo build --locked -p skykeep-mcp-bridge or set SKYKEEP_MCP_BRIDGE.");
  const execution = execute(bridge, [name], {
    windowsHide: true,
    timeout: ONLINE.has(name) ? 300_000 : 60_000,
    maxBuffer: 64 * 1024 * 1024,
  });
  execution.child.stdin.on("error", () => {});
  execution.child.stdin.end(JSON.stringify(args));
  try {
    const { stdout } = await execution;
    return JSON.parse(stdout);
  } catch (error) {
    throw new Error(error.stderr?.trim() || error.message);
  }
}

function tool(name, description, inputSchema, readOnlyHint, handler) {
  server.registerTool(name, { description, inputSchema, annotations: { readOnlyHint } }, async (args) => {
    try {
      return { content: [{ type: "text", text: JSON.stringify(await handler(args)) }] };
    } catch (error) {
      return { isError: true, content: [{ type: "text", text: error.message }] };
    }
  });
}

function register(name, description, inputSchema, readOnlyHint = true) {
  tool(name, description, inputSchema, readOnlyHint, (args) => bridgeCall(name, args));
}

// --- Markdown, as Notes itself imports it (iOS 26): `#` the title, `##` a heading, `###` a
// subheading; lists, checklists, quotes, fenced code as monospaced text, tables as tables.

/** A line's text as runs: **bold**, *italic*, ~~strike~~, [text](url); `code` as it reads. */
function inline(text, attrs = {}) {
  const token = /(\*\*|__)(?=\S)(.+?)(?<=\S)\1|(?<![\w*])([*_])(?=\S)(.+?)(?<=\S)\3(?![\w*])|~~(.+?)~~|\[([^\]]+)\]\(([^)\s]+)\)|`([^`]+)`|\\([\\`*_{}[\]()#+.!|~>-])/;
  const out = [];
  let rest = text;
  for (let m; (m = token.exec(rest)); rest = rest.slice(m.index + m[0].length)) {
    if (m.index) out.push({ text: rest.slice(0, m.index), ...attrs });
    if (m[2] !== undefined) out.push(...inline(m[2], { ...attrs, bold: true }));
    else if (m[4] !== undefined) out.push(...inline(m[4], { ...attrs, italic: true }));
    else if (m[5] !== undefined) out.push(...inline(m[5], { ...attrs, strike: true }));
    else if (m[6] !== undefined) out.push(...inline(m[6], { ...attrs, link: m[7] }));
    else out.push({ text: m[8] ?? m[9], ...attrs });
  }
  if (rest) out.push({ text: rest, ...attrs });
  return out;
}

const plain = (text) => inline(text).map((s) => s.text).join("");

/** Markdown as a note: its body, its runs, and the tables and files to add after it is made. */
function fromMarkdown(markdown) {
  const blocks = []; // { para, segs } | { table } | { file }
  const lines = markdown.replace(/\r\n?/g, "\n").split("\n");
  let fence = false, widths = [], numbered = false;
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (/^\s*(```|~~~)/.test(line)) { fence = !fence; continue; }
    if (fence) { blocks.push({ para: { style: 4 }, segs: line ? [{ text: line }] : [] }); continue; }
    if (!line.trim()) { widths = []; numbered = false; continue; }
    let m;
    if (/^\s*\|.*\|\s*$/.test(line) && /^\s*\|?\s*:?-{2,}/.test(lines[i + 1] ?? "")) {
      const row = (l) => l.trim().replace(/^\||\|$/g, "").split(/(?<!\\)\|/).map((c) => plain(c.trim().replace(/<br\s*\/?>/gi, " / ")));
      const rows = [row(line)];
      for (i += 2; i < lines.length && /^\s*\|.*\|\s*$/.test(lines[i]); i++) rows.push(row(lines[i]));
      i--;
      const width = Math.max(...rows.map((r) => r.length));
      blocks.push({ table: rows.map((r) => [...r, ...Array(width - r.length).fill("")]) });
    } else if ((m = /^!\[[^\]]*\]\((.+?)\)\s*$/.exec(line.trim())) && existsSync(m[1])) {
      blocks.push({ file: m[1] });
    } else if ((m = /^(#{1,6})\s+(.*?)\s*#*$/.exec(line))) {
      const level = m[1].length;
      blocks.push(level <= 3
        ? { para: { style: level === 3 ? 2 : 1 }, segs: [{ text: plain(m[2]) }], h1: level === 1 }
        : { para: {}, segs: inline(m[2], { bold: true }) });
    } else if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) {
      blocks.push({ para: {}, segs: [{ text: "———" }] });
    } else if ((m = /^(\s*)([-*+]|(\d+)[.)])\s+(.*)$/.exec(line))) {
      const width = m[1].replace(/\t/g, "    ").length;
      while (widths.length && widths.at(-1) > width) widths.pop();
      if (widths.at(-1) !== width) widths.push(width);
      const para = { indent: widths.length - 1 };
      const box = /^\[([ xX])\]\s+(.*)$/.exec(m[4]);
      if (box) Object.assign(para, { style: 103, checked: box[1] !== " " });
      else if (m[3]) {
        para.style = 102;
        if (!numbered && Number(m[3]) !== 1) para.start = Number(m[3]);
        numbered = true;
      } else para.style = m[2] === "*" || m[2] === "-" || m[2] === "+" ? 100 : 101;
      blocks.push({ para, segs: inline(box ? box[2] : m[4]) });
    } else if ((m = /^\s*>\s?(.*)$/.exec(line))) {
      if (m[1].trim()) blocks.push({ para: { quote: true }, segs: inline(m[1]) });
    } else {
      blocks.push({ para: {}, segs: inline(line.trim()) });
    }
  }
  const first = blocks.findIndex((b) => b.segs?.length);
  if (first < 0) throw new Error("The Markdown has no text to make a note of.");
  // The first line of text is the note's title, as Notes sets it.
  const [head] = blocks.splice(first, 1);
  blocks.unshift({ para: { style: 0 }, segs: [{ text: head.segs.map((s) => s.text).join("") }] });

  let body = "";
  const runs = [], extras = [];
  const paras = blocks.filter((b) => b.segs);
  for (const block of blocks) {
    if (!block.segs) { extras.push({ ...block, offset: body.length }); continue; }
    const last = block === paras.at(-1);
    for (const { text, ...attrs } of block.segs) {
      if (!text) continue;
      runs.push({ length: text.length, ...block.para, ...attrs });
      body += text;
    }
    if (!last) { runs.push({ length: 1, ...block.para }); body += "\n"; }
  }
  return { body, runs, extras };
}

const id = z.string().min(1);
const folder_id = id.optional();
const body = z.string().min(1);
const max = z.number().int().min(1).max(1000).optional();
const attachment_id = id.describe("An attachment's id, as list_attachments or a run of get_note gives it");

// Apple's attribute runs: together they must cover the whole body, measured in UTF-16 units.
// A paragraph's style is the one given to the run that holds its newline.
// Every field but the length may be left out or null, so the runs get_note answers can be
// handed back as they are.
const run = z.object({
  length: z.number().int().min(1),
  style: z.number().int().nullish()
    .describe("Paragraph: 0 title, 1 heading, 2 subheading, 4 monospaced, 100 bulleted, 101 dashed, 102 numbered, 103 checklist; omit for body"),
  indent: z.number().int().min(0).nullish(),
  checked: z.boolean().nullish().describe("Checklist item ticked"),
  start: z.number().int().min(1).nullish().describe("Number a numbered list starts at"),
  bold: z.boolean().nullish(),
  italic: z.boolean().nullish(),
  underline: z.boolean().nullish(),
  strike: z.boolean().nullish(),
  link: z.string().nullish(),
  emphasis: z.number().int().min(1).max(5).nullish()
    .describe("Text colour: 1 purple, 2 pink, 3 orange, 4 mint, 5 blue"),
  quote: z.boolean().nullish().describe("Block quote line"),
  attachment: z.string().nullish()
    .describe("Read only: the attachment a run stands for, as get_note gives it. Kept on edit_note, never made; use attach_file to add one"),
});
const runs = z.array(run).optional()
  .describe("Formatting, as runs over the whole body (UTF-16 units). The first line is the title");

// --- Reading

register("list_folders", "List folders in the local Skykeep Notes library.", {});
register("list_notes", "List note titles and IDs: of one folder, or of every folder but Recently Deleted.", { folder_id, max });
register("search_notes", "Search the notes' titles and text for every word of a query.", { query: z.string().min(1), max });
register("get_note", "Read a note by ID: its body and its formatting as runs. With markdown true, also as Markdown.", {
  id,
  markdown: z.boolean().optional(),
});
register("remote_note", "Read a note as iCloud holds it now (body, formatting runs, folder, dates), to check a write arrived. With raw true, also each run's fields as Apple wrote them.", {
  id,
  raw: z.boolean().optional(),
});
register("sync_status", "Check whether a note's changes are pending or refused by Skykeep.", { id });
register("queue_status", "How many Notes changes still wait to reach iCloud, and those Apple refused.", {});

// --- Notes

register("create_note", "Create a note and queue it for Skykeep to send to iCloud. Plain text, or formatted when runs are given.", {
  folder_id,
  body,
  runs,
}, false);
tool("create_note_markdown", "Create a note from Markdown, as Notes imports it: the first line (or `# …`) is the title, `##` a heading, `###` a subheading; bulleted, numbered and nested lists, `- [ ]` checklists, `>` quotes, fenced code, **bold**, *italic*, ~~strike~~, [links](url), `---`, tables (made as real tables) and `![](absolute path)` of a local file (attached in place).", {
  folder_id,
  markdown: z.string().min(1),
}, false, async ({ folder_id, markdown }) => {
  const { body, runs, extras } = fromMarkdown(markdown);
  const { id } = await bridgeCall("create_note", { ...(folder_id ? { folder_id } : {}), body, runs });
  // From the last to the first, so each offset still means what it meant; what follows the
  // text goes at the end, in order.
  const inside = extras.filter((e) => e.offset < body.length).reverse();
  const after = extras.filter((e) => e.offset >= body.length);
  const failed = [];
  for (const [list, at] of [[inside, true], [after, false]]) {
    for (const extra of list) {
      const where = at ? { at_offset: extra.offset } : {};
      try {
        if (extra.table) await bridgeCall("create_table", { id, cells: extra.table, ...where });
        else await bridgeCall("attach_file", { id, path: extra.file, ...where });
      } catch (error) {
        failed.push(`${extra.table ? "table" : extra.file}: ${error.message}`);
      }
    }
  }
  return {
    id,
    tables: extras.filter((e) => e.table).length,
    files: extras.filter((e) => e.file).length,
    ...(failed.length ? { failed } : {}),
  };
});
register("edit_note", "Edit a note and queue it for sync. Pass the current body from get_note as expected_body. Give runs to set its formatting.", {
  id,
  expected_body: z.string(),
  body,
  runs,
}, false);
register("move_note", "Move a note to a folder (to Apple's own Notes folder when folder_id is left out). Moving one out of Recently Deleted recovers it.", {
  id,
  folder_id,
}, false);
register("pin_note", "Pin a note to the top of its folder, or unpin it.", { id, pinned: z.boolean() }, false);
register("delete_note", "Delete a note: to Recently Deleted, where it waits thirty days. One already there is deleted for good, and only with permanent true.", {
  id,
  permanent: z.boolean().optional(),
}, false);

// --- Folders

register("create_folder", "Create a Notes folder in iCloud, inside another when parent_id is given. Answers the existing one when a folder with that name is already there.", {
  title: z.string().min(1),
  parent_id: folder_id,
}, false);
register("rename_folder", "Rename a Notes folder. Apple's own two keep their names.", { id, title: z.string().min(1) }, false);
register("delete_folder", "Delete a Notes folder and the folders inside it; every note in them goes to Recently Deleted. confirm_title must be the folder's exact title.", {
  id,
  confirm_title: z.string().min(1),
}, false);

// --- Attachments and tables

register("attach_file", "Add a picture or file to a note already in iCloud (sync_status pending 0), at a UTF-16 offset of its body or at its end.", {
  id,
  path: z.string().min(1),
  at_offset: z.number().int().min(0).optional(),
}, false);
register("list_attachments", "What a note holds besides text: each attachment's id, kind (image, document, table, drawing, audio, video, file), name, size and where it sits.", { id });
register("save_attachment", "Download an attachment's file from iCloud to a path on this computer.", {
  attachment_id,
  path: z.string().min(1),
  overwrite: z.boolean().optional(),
}, false);
register("create_table", "Add a table to a note already in iCloud (sync_status pending 0), at a UTF-16 offset of its body or at its end. cells are its rows, each a list of the cells' text, every row as long as the first.", {
  id,
  cells: z.array(z.array(z.string())).min(1),
  at_offset: z.number().int().min(0).optional(),
}, false);
register("add_divider", "Add a divider line (iOS 27) to a note already in iCloud, at a UTF-16 offset of its body or at its end.", {
  id,
  at_offset: z.number().int().min(0).optional(),
}, false);
register("add_tag", "Add a #tag to a note already in iCloud, on a line of its own, at a UTF-16 offset of its body or at its end.", {
  id,
  tag: z.string().min(1).describe("One word, with or without its #"),
  at_offset: z.number().int().min(0).optional(),
}, false);
register("refresh_tags", "Read every #tag in the account's notes from iCloud and keep it where Skykeep lists the tags.", {}, false);
register("note_link","The address of a link to a note, or to one of its sections when heading is its heading's or subheading's text (iOS 27). Set it as a run's link in create_note or edit_note.", {
  id,
  heading: z.string().optional(),
});
register("get_table", "Read a table's cells, row by row, as iCloud holds them.", { attachment_id });
register("set_table_cell", "Change one cell of an existing table (row and column from 0). Rows and columns cannot be added to a table once made.", {
  attachment_id,
  row: z.number().int().min(0),
  column: z.number().int().min(0),
  text: z.string(),
}, false);

await server.connect(new StdioServerTransport());
