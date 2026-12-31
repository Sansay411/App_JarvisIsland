// Splits the text of a reply into blocks: headings, paragraphs, nested lists,
// tables, quotes, code. Pure, line by line, and patient with what models
// write: any indent of a nested list, a table without its outer bars, a block
// that is still being typed.

export type Align = "left" | "center" | "right" | null;

export interface ListItem {
  /** `null`: an ordinary item, otherwise a task and whether it is done. */
  done: boolean | null;
  blocks: Block[];
}

export type Block =
  | { kind: "heading"; level: 1 | 2 | 3 | 4; text: string }
  | { kind: "para"; lines: string[] }
  | { kind: "list"; ordered: boolean; start: number; items: ListItem[] }
  | { kind: "table"; align: Align[]; head: string[]; rows: string[][] }
  | { kind: "quote"; blocks: Block[] }
  | { kind: "code"; lang: string; text: string }
  | { kind: "rule" };

const FENCE = /^\s*(`{3,}|~{3,})\s*([^\s`]*)[^`]*$/;
const HEADING = /^\s{0,3}(#{1,6})\s+(.+?)\s*#*\s*$/;
const RULE = /^\s*([-*_])(?:\s*\1){2,}\s*$/;
const ITEM = /^(\s*)([-*+•]|\d{1,4}[.)])\s+(.*)$/;
const QUOTE = /^\s*>\s?(.*)$/;
const DELIMITER = /^\s*\|?\s*:?-+:?\s*(?:\|\s*:?-+:?\s*)*\|?\s*$/;
/** A whole line in bold is how models write a heading they were not asked for. */
const BOLD_LINE = /^\*\*([^*]+?):?\*\*:?$/;

const indentOf = (line: string) => line.length - line.trimStart().length;

/** Cells of one row; a bar in `code` or after a backslash does not split. */
export function tableCells(line: string): string[] {
  let row = line.trim();
  if (row.startsWith("|")) row = row.slice(1);
  const cells: string[] = [];
  let cell = "";
  let code = false;
  for (let i = 0; i < row.length; i++) {
    const c = row[i]!;
    if (c === "\\" && row[i + 1] === "|") {
      cell += "|";
      i++;
    } else if (c === "|" && !code) {
      cells.push(cell.trim());
      cell = "";
    } else {
      if (c === "`") code = !code;
      cell += c;
    }
  }
  if (cell.trim()) cells.push(cell.trim());
  return cells;
}

const alignOf = (cell: string): Align => {
  const l = cell.startsWith(":");
  const r = cell.endsWith(":");
  return l && r ? "center" : r ? "right" : l ? "left" : null;
};

const isDelimiter = (line: string | undefined) => line?.includes("-") === true && DELIMITER.test(line);

/** A table starts here: a row over a line of dashes, or, while the reply is
 *  still being written, a barred row with nothing under it yet. */
function tableAt(lines: readonly string[], i: number): boolean {
  const line = lines[i]!;
  if (!line.includes("|")) return false;
  const next = lines[i + 1];
  if (isDelimiter(next) && (next!.includes("|") || line.trim().startsWith("|"))) return true;
  const barred = /^\s*\|.*\S/.test(line);
  const typing = next === undefined || (i + 2 >= lines.length && /^\s*\|?[\s:|-]*$/.test(next));
  return barred && typing;
}

/** Lines of one list item, up to the next item of the same level. */
function takeItem(lines: readonly string[], from: number, base: number): number {
  let i = from + 1;
  let fence = FENCE.test(ITEM.exec(lines[from]!)![3]!);
  while (i < lines.length) {
    const line = lines[i]!;
    const inside = indentOf(line) >= base + 2;
    if (FENCE.test(line) && (inside || fence)) {
      fence = !fence;
    } else if (!fence && line.trim() === "") {
      const next = lines.slice(i).find((l) => l.trim() !== "");
      if (next === undefined || indentOf(next) < base + 2) break;
    } else if (!fence && !inside) break;
    i++;
  }
  return i;
}

export function parseBlocks(text: string): Block[] {
  return blocksOf(text.replace(/\r/g, "").replace(/\t/g, "    ").split("\n"));
}

function blocksOf(lines: readonly string[]): Block[] {
  const out: Block[] = [];
  let para: string[] = [];
  const flush = () => {
    if (para.length === 0) return;
    const bold = para.length === 1 ? BOLD_LINE.exec(para[0]!.trim()) : null;
    out.push(bold ? { kind: "heading", level: 3, text: bold[1]!.trim() } : { kind: "para", lines: para });
    para = [];
  };
  let i = 0;
  while (i < lines.length) {
    const line = lines[i]!.trimEnd();
    if (line.trim() === "") {
      flush();
      i++;
      continue;
    }
    const fence = FENCE.exec(line);
    if (fence) {
      flush();
      const pad = indentOf(line);
      const body: string[] = [];
      i++;
      while (i < lines.length && !lines[i]!.trim().startsWith(fence[1]!)) {
        body.push(lines[i]!.slice(Math.min(pad, indentOf(lines[i]!))));
        i++;
      }
      i++;
      out.push({ kind: "code", lang: fence[2]!, text: body.join("\n") });
      continue;
    }
    const heading = HEADING.exec(line);
    if (heading) {
      flush();
      out.push({ kind: "heading", level: Math.min(4, heading[1]!.length) as 1 | 2 | 3 | 4, text: heading[2]! });
      i++;
      continue;
    }
    if (RULE.test(line)) {
      flush();
      out.push({ kind: "rule" });
      i++;
      continue;
    }
    if (tableAt(lines, i)) {
      flush();
      const head = tableCells(line);
      const ready = isDelimiter(lines[i + 1]);
      const align = ready ? tableCells(lines[i + 1]!).map(alignOf) : [];
      const rows: string[][] = [];
      i += ready ? 2 : 1;
      while (ready && i < lines.length && lines[i]!.includes("|") && lines[i]!.trim() !== "") {
        const cells = tableCells(lines[i]!);
        rows.push(head.map((_, c) => cells[c] ?? ""));
        i++;
      }
      if (!ready) i = lines.length;
      out.push({ kind: "table", align: head.map((_, c) => align[c] ?? null), head, rows });
      continue;
    }
    if (QUOTE.test(line)) {
      flush();
      const body: string[] = [];
      while (i < lines.length && QUOTE.test(lines[i]!)) body.push(QUOTE.exec(lines[i++]!)![1]!);
      out.push({ kind: "quote", blocks: blocksOf(body) });
      continue;
    }
    const item = ITEM.exec(line);
    if (item) {
      flush();
      i = takeList(lines, i, out);
      continue;
    }
    para.push(line.trim());
    i++;
  }
  flush();
  return out;
}

function takeList(lines: readonly string[], from: number, out: Block[]): number {
  const first = ITEM.exec(lines[from]!)!;
  const base = first[1]!.length;
  const ordered = /\d/.test(first[2]!);
  const items: ListItem[] = [];
  let i = from;
  while (i < lines.length) {
    // Items with an empty line between them are still one list.
    let at = i;
    while (at < lines.length && lines[at]!.trim() === "") at++;
    const m = at < lines.length && !RULE.test(lines[at]!) ? ITEM.exec(lines[at]!) : null;
    if (!m || /\d/.test(m[2]!) !== ordered || m[1]!.length >= base + 2) break;
    const end = takeItem(lines, at, m[1]!.length);
    const offset = m[1]!.length + m[2]!.length + 1;
    const task = /^\[([ xXхХ])\]\s+(.*)$/.exec(m[3]!);
    const body = [
      task ? task[2]! : m[3]!,
      ...lines.slice(at + 1, end).map((l) => l.slice(Math.min(offset, indentOf(l)))),
    ];
    items.push({ done: task ? task[1] !== " " : null, blocks: blocksOf(body) });
    i = end;
  }
  out.push({ kind: "list", ordered, start: ordered ? Number.parseInt(first[2]!, 10) : 1, items });
  return i;
}
