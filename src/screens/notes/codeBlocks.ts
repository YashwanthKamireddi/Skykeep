import type { Node } from "prosemirror-model";
import { Plugin, Selection } from "prosemirror-state";
import { Decoration, DecorationSet } from "prosemirror-view";
import { toast } from "../../components/Toast";
import { t } from "../../lib/i18n";
import { schema, STYLE } from "./rich";

export async function copyCode(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    toast(t("notes.codeCopied"));
  } catch {
    toast(t("notes.codeCopyFailed"));
  }
}

function isCodeLine(node: Node) {
  if (node.attrs.style !== STYLE.mono) return false;
  for (let i = 0; i < node.childCount; i++) {
    if (node.child(i).type === schema.nodes.attachment) return false;
  }
  return true;
}

function codeLines(doc: Node, start: number) {
  const lines: Node[] = [];
  for (let pos = start; pos < doc.content.size;) {
    const line = doc.nodeAt(pos);
    if (!line || !isCodeLine(line)) break;
    lines.push(line);
    pos += line.nodeSize;
  }
  return lines;
}

function decorations(doc: Node, folded: ReadonlySet<number>): DecorationSet {
  const marks: Decoration[] = [];
  let end = 0;
  doc.forEach((node, start) => {
    if (start < end || !isCodeLine(node)) return;
    const lines = codeLines(doc, start);
    const closed = folded.has(start);
    end = start;
    lines.forEach((line, index) => {
      const next = end + line.nodeSize;
      const className = closed ? "nf-code-hidden"
        : `nf-code-line${index === lines.length - 1 ? " is-last" : ""}`;
      marks.push(Decoration.node(end, next, { class: className }));
      end = next;
    });
    marks.push(Decoration.widget(start, (view, getPos) => {
      const toolbar = document.createElement("div");
      toolbar.className = `nf-code-toolbar${closed ? " is-collapsed" : ""}`;
      toolbar.contentEditable = "false";

      const fold = document.createElement("button");
      fold.type = "button";
      fold.className = "nf-code-toggle";
      fold.textContent = t("notes.codeBlock");
      fold.setAttribute("aria-expanded", String(!closed));
      fold.addEventListener("click", () => {
        const pos = getPos();
        if (pos === undefined) return;
        const tr = view.state.tr.setMeta(codeBlocks, pos);
        const finish = codeLines(tr.doc, pos).reduce((at, line) => at + line.nodeSize, pos);
        if (!closed && tr.selection.from < finish && tr.selection.to > pos) {
          const after = finish < tr.doc.content.size;
          const boundary = after ? finish : pos;
          if (after || pos > 0) tr.setSelection(Selection.near(tr.doc.resolve(boundary), after ? 1 : -1));
        }
        const hadFocus = toolbar.contains(document.activeElement);
        const sibling = toolbar.nextElementSibling;
        view.dispatch(tr);
        if (hadFocus) sibling?.previousElementSibling?.querySelector<HTMLButtonElement>(".nf-code-toggle")?.focus({ preventScroll: true });
      });

      const copy = document.createElement("button");
      copy.type = "button";
      copy.className = "nf-code-copy";
      copy.textContent = t("notes.copyCode");
      copy.setAttribute("aria-label", t("notes.copyCode"));
      copy.addEventListener("click", () => {
        const pos = getPos();
        if (pos === undefined) return;
        const text = codeLines(view.state.doc, pos)
          .map((line) => line.textBetween(0, line.content.size, "", (node) =>
            node.type === schema.nodes.line_break ? "\n" : ""))
          .join("\n");
        void copyCode(text);
      });
      toolbar.append(fold, copy);
      return toolbar;
    }, { side: -1, key: `code-toolbar-${closed}`, ignoreSelection: true, stopEvent: () => true }));
  });
  return DecorationSet.create(doc, marks);
}

type CodeState = { folded: ReadonlySet<number>; marks: DecorationSet };
export const codeBlocks: Plugin<CodeState> = new Plugin<CodeState>({
  state: {
    init: (_, { doc }) => ({ folded: new Set(), marks: decorations(doc, new Set()) }),
    apply(tr, previous) {
      const toggle = tr.getMeta(codeBlocks) as number | undefined;
      if (!tr.docChanged && toggle === undefined) return previous;
      const folded = new Set<number>();
      for (const pos of previous.folded) {
        const mapped = tr.mapping.mapResult(pos, 1);
        const line = tr.doc.nodeAt(mapped.pos);
        if (!mapped.deleted && line && isCodeLine(line)) folded.add(mapped.pos);
      }
      if (toggle !== undefined && !folded.delete(toggle)) folded.add(toggle);
      return { folded, marks: decorations(tr.doc, folded) };
    },
  },
  props: { decorations: (state) => codeBlocks.getState(state)?.marks },
});
