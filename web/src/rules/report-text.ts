/* The Markdown subset of a report, as plain data. Whatever is not of the subset stays text with every
   character shown. Any string gives a result, in time that grows with its length: nothing recurses,
   nothing searches the rest of the text again for each mark, and what could multiply is limited. */

export type Inline = {
  bold: boolean;
  italic: boolean;
} & (
  | { kind: "text" | "code"; text: string }
  /* `address` is the one that opens, as `URL` writes it; for a bare address `text` equals it. */
  | { kind: "link"; text: string; address: string }
);

/* `first` is the number of a numbered list's first item, and null for a bullet list. */
export type SubList = { first: number | null; items: Inline[][] };
export type ListItem = { content: Inline[]; below: SubList[] };

export type Block =
  | { kind: "paragraph"; content: Inline[] }
  | { kind: "heading"; size: 1 | 2; content: Inline[] }
  | { kind: "list"; first: number | null; items: ListItem[] }
  | { kind: "code"; text: string }
  /* Every row has as many cells as `head`. */
  | { kind: "table"; head: Inline[][]; rows: Inline[][][] };

/* Longer addresses stay text, so that no address is read more than a bounded number of times. */
const MAX_ADDRESS = 2000;
/* Wider tables stay text, since every row is filled up to the width of the heading. */
const MAX_COLUMNS = 20;

const FENCE = /^([ \t]*)(`{3,}(?=[^`]*$)|~{3,})/;
const HEADING = /^ {0,3}(#{1,6})[ \t]+(?=\S)/;
const LIST_MARKER = /^([ \t]*)(?:[-*+]|(\d{1,9})[.)])[ \t]+(?=\S)/;
const DIVIDER_CELL = /^:?-+:?$/;

/* A list while its lines are read: the text of an item is parsed once all of it is there. */
type OpenItem = {
  lines: string[];
  below: { first: number | null; items: string[][] }[];
};
type OpenList = { first: number | null; indent: number; items: OpenItem[] };

export function reportBlocks(text: string): Block[] {
  const lines = text.split(/\r\n?|\n/);
  const blocks: Block[] = [];
  let paragraph: string[] = [];
  let list: OpenList | null = null;
  /* The lines of the item read last, which an indented line continues. */
  let itemLines: string[] = [];
  let blankInList = false;

  const endParagraph = () => {
    if (paragraph.length) {
      blocks.push({
        kind: "paragraph",
        content: inlines(paragraph.join("\n")),
      });
      paragraph = [];
    }
  };
  const endList = () => {
    if (list) {
      blocks.push({
        kind: "list",
        first: list.first,
        items: list.items.map((item) => ({
          content: inlines(item.lines.join("\n")),
          below: item.below.map((sub) => ({
            first: sub.first,
            items: sub.items.map((own) => inlines(own.join("\n"))),
          })),
        })),
      });
      list = null;
    }
  };
  const end = () => {
    endParagraph();
    endList();
  };

  for (let at = 0; at < lines.length; at++) {
    const line = lines[at]!;
    const trimmed = line.trim();
    if (trimmed === "") {
      endParagraph();
      blankInList = list !== null;
      continue;
    }

    const fence = FENCE.exec(line);
    if (fence) {
      end();
      const [, indent = "", marks = ""] = fence;
      const content: string[] = [];
      for (at++; at < lines.length && !closesFence(lines[at]!, marks); at++) {
        content.push(withoutIndent(lines[at]!, indent.length));
      }
      blocks.push({ kind: "code", text: content.join("\n") });
      continue;
    }

    const heading = HEADING.exec(line);
    if (heading) {
      end();
      blocks.push({
        kind: "heading",
        size: heading[1]!.length === 1 ? 1 : 2,
        content: inlines(headingText(line.slice(heading[0].length))),
      });
      continue;
    }

    const marker = LIST_MARKER.exec(line);
    if (marker) {
      endParagraph();
      blankInList = false;
      const indent = marker[1]!.length;
      const first = marker[2] === undefined ? null : Number(marker[2]);
      const rest = line.slice(marker[0].length).trimEnd();
      itemLines = [rest];
      if (list && indent >= list.indent + 2) {
        const item: OpenItem = list.items[list.items.length - 1]!;
        const sub = item.below[item.below.length - 1];
        if (sub && (sub.first === null) === (first === null))
          sub.items.push(itemLines);
        else item.below.push({ first, items: [itemLines] });
        continue;
      }
      if (list && (list.first === null) !== (first === null)) endList();
      list ??= { first, indent, items: [] };
      list.indent = Math.min(list.indent, indent);
      list.items.push({ lines: itemLines, below: [] });
      continue;
    }

    if (list && indentOf(line) > list.indent) {
      if (blankInList) itemLines.push("");
      blankInList = false;
      itemLines.push(trimmed);
      continue;
    }
    endList();

    const table = tableAt(lines, at);
    if (table) {
      endParagraph();
      blocks.push(table.block);
      at = table.last;
      continue;
    }
    paragraph.push(trimmed);
  }
  end();
  return blocks;
}

function indentOf(line: string): number {
  return line.length - line.trimStart().length;
}

function withoutIndent(line: string, indent: number): string {
  return line.slice(Math.min(indent, indentOf(line)));
}

function closesFence(line: string, marks: string): boolean {
  const trimmed = line.trim();
  return (
    trimmed.length >= marks.length &&
    trimmed === marks[0]!.repeat(trimmed.length)
  );
}

/* Without the run of `#` that may close a heading. */
function headingText(text: string): string {
  const trimmed = text.trimEnd();
  let end = trimmed.length;
  while (end > 0 && trimmed[end - 1] === "#") end--;
  const closed =
    end < trimmed.length && (end === 0 || /[ \t]/.test(trimmed[end - 1]!));
  return closed ? trimmed.slice(0, end).trimEnd() : trimmed;
}

function tableAt(
  lines: string[],
  at: number,
): { block: Block; last: number } | null {
  const heading = lines[at]!;
  const divider = lines[at + 1];
  if (divider === undefined || !heading.includes("|") || !divider.includes("|"))
    return null;
  const head = cellsOf(heading);
  const columns = head.length;
  if (columns === 0 || columns > MAX_COLUMNS) return null;
  const rule = cellsOf(divider);
  if (rule.length !== columns || !rule.every((cell) => DIVIDER_CELL.test(cell)))
    return null;

  const rows: Inline[][][] = [];
  let last = at + 1;
  for (
    let next = lines[last + 1];
    next !== undefined && next.includes("|");
    next = lines[last + 1]
  ) {
    if (FENCE.test(next) || HEADING.test(next) || LIST_MARKER.test(next)) break;
    const cells = cellsOf(next);
    if (cells.length > columns)
      cells.push(cells.splice(columns - 1).join(" | "));
    while (cells.length < columns) cells.push("");
    rows.push(cells.map(inlines));
    last++;
  }
  return { block: { kind: "table", head: head.map(inlines), rows }, last };
}

/* A `|` divides cells unless a backslash stands before it or it is inside code. */
function cellsOf(line: string): string[] {
  const row = line.trim();
  const code = codeSpans(row);
  const cells: string[] = [];
  let cell = "";
  let dividedLast = false;
  for (let at = 0; at < row.length; at++) {
    const span = code.get(at);
    dividedLast = false;
    if (span !== undefined) {
      cell += row.slice(at, span.end).replaceAll("\\|", "|");
      at = span.end - 1;
    } else if (row[at] === "\\" && at + 1 < row.length) {
      cell += row[at + 1] === "|" ? "|" : row.slice(at, at + 2);
      at++;
    } else if (row[at] === "|") {
      if (at > 0) cells.push(cell.trim());
      cell = "";
      dividedLast = true;
    } else {
      cell += row[at];
    }
  }
  if (!dividedLast) cells.push(cell.trim());
  return cells;
}

type CodeSpan = { content: string; end: number };

/* The code spans of a text, by where their opening backticks start. A span is closed by the next
   run of exactly as many backticks. */
function codeSpans(text: string): Map<number, CodeSpan> {
  const runs = new Map<number, { starts: number[]; next: number }>();
  for (const { 0: run, index } of text.matchAll(/`+/g)) {
    const found = runs.get(run.length);
    if (found) found.starts.push(index);
    else runs.set(run.length, { starts: [index], next: 0 });
  }

  const spans = new Map<number, CodeSpan>();
  for (let at = 0; at < text.length; at++) {
    if (text[at] === "\\") {
      at++;
      continue;
    }
    if (text[at] !== "`") continue;
    const length = runLength(text, at);
    const closers = runs.get(length);
    while (
      closers &&
      closers.next < closers.starts.length &&
      closers.starts[closers.next]! <= at
    ) {
      closers.next++;
    }
    const close = closers?.starts[closers.next];
    if (close === undefined) {
      at += length - 1;
      continue;
    }
    spans.set(at, {
      content: codeContent(text.slice(at + length, close)),
      end: close + length,
    });
    at = close + length - 1;
  }
  return spans;
}

function codeContent(text: string): string {
  const content = text.replaceAll("\n", " ");
  const padded =
    content.startsWith(" ") && content.endsWith(" ") && content.trim() !== "";
  return padded ? content.slice(1, -1) : content;
}

function runLength(text: string, at: number): number {
  let end = at + 1;
  while (text[end] === text[at]) end++;
  return end - at;
}

/* Where each `[` and `(` is closed, by where it opens. */
function closings(
  text: string,
  code: Map<number, CodeSpan>,
): Map<number, number> {
  const closed = new Map<number, number>();
  const square: number[] = [];
  const round: number[] = [];
  for (let at = 0; at < text.length; at++) {
    const span = code.get(at);
    if (span) at = span.end - 1;
    else if (text[at] === "\\") at++;
    else if (text[at] === "[") square.push(at);
    else if (text[at] === "(") round.push(at);
    else if (text[at] === "]" || text[at] === ")") {
      const open = (text[at] === "]" ? square : round).pop();
      if (open !== undefined) closed.set(open, at);
    }
  }
  return closed;
}

type Emphasis = "bold" | "italic";
/* Marks of emphasis are text until another mark pairs with them. */
type Mark = { kind: "mark"; text: string; style: Emphasis; turns: -1 | 0 | 1 };
type Piece =
  | { kind: "text" | "code"; text: string }
  | { kind: "link"; text: string; address: string }
  | Mark;

const ESCAPABLE = /[!-/:-@[-`{-~]/;
const ESCAPED = /\\([!-/:-@[-`{-~])/g;
const LETTER_OR_DIGIT = /[\p{L}\p{N}]/u;
const SPACE = /\s/;
const PUNCTUATION = /[\p{P}\p{S}]/u;
const TAG_START = /<[/!]?[A-Za-z][A-Za-z0-9-]*(?=[\s/>])/y;
const SCHEME = /https?:\/\//iy;
const ADDRESS_CHARACTERS = /[^\s<>"`“”„«»]*/y;
const SENTENCE_END = /[.,;:!?'*_~…’]/;

function inlines(text: string): Inline[] {
  return styled(pieces(text));
}

function pieces(text: string): Piece[] {
  const code = codeSpans(text);
  const closed = closings(text, code);
  const found: Piece[] = [];
  const openers: { mark: Mark; key: string }[] = [];
  const open = new Map<string, number>();
  let tagEnd = -1;
  let at = 0;

  const literal = (end: number) => {
    found.push({ kind: "text", text: text.slice(at, end) });
    at = end;
  };

  /* Where `[…](…)` ends that opens at `bracket`, or undefined where there is none. */
  const target = (bracket: number) => {
    const label = closed.get(bracket);
    if (label === undefined || text[label + 1] !== "(") return undefined;
    const end = closed.get(label + 1);
    return end === undefined ? undefined : { label, end };
  };

  const link = () => {
    const parts = target(at);
    if (!parts) return literal(at + 1);
    const { label, end } = parts;
    const long = end - label - 2 > MAX_ADDRESS;
    const written = long ? "" : text.slice(label + 2, end);
    if (!long && SPACE.test(written)) return literal(at + 1);
    const address = long ? null : httpsAddress(written);
    /* Nothing inside a link to elsewhere is read, so no part of its address becomes a link. */
    if (address === null) return literal(end + 1);
    const name = text.slice(at + 1, label);
    if (name.trim() === "") return literal(at + 1);
    found.push({ kind: "link", text: name.replace(ESCAPED, "$1"), address });
    at = end + 1;
  };

  const bareAddress = () => {
    SCHEME.lastIndex = at;
    const scheme = SCHEME.exec(text)?.[0];
    if (scheme === undefined || LETTER_OR_DIGIT.test(text[at - 1] ?? ""))
      return literal(at + 1);
    ADDRESS_CHARACTERS.lastIndex = at;
    const written = withoutSentenceEnd(ADDRESS_CHARACTERS.exec(text)![0]);
    const address = written.length > MAX_ADDRESS ? null : httpsAddress(written);
    if (address === null) return literal(at + Math.max(written.length, 1));
    found.push({ kind: "link", text: address, address });
    at += written.length;
  };

  const tag = () => {
    TAG_START.lastIndex = at;
    if (!TAG_START.test(text)) return literal(at + 1);
    /* The next `>` is looked for only once the one found before has been passed. */
    if (tagEnd < at) {
      const end = text.indexOf(">", at);
      tagEnd = end === -1 ? text.length : end;
    }
    literal(tagEnd < text.length ? tagEnd + 1 : at + 1);
  };

  const emphasis = () => {
    const sign = text[at]!;
    const length = runLength(text, at);
    const before = text[at - 1] ?? " ";
    const after = text[at + length] ?? " ";
    const inWord = LETTER_OR_DIGIT.test(before) && LETTER_OR_DIGIT.test(after);
    if (length > 3 || inWord) return literal(at + length);
    let opens =
      !SPACE.test(after) &&
      (!PUNCTUATION.test(after) ||
        SPACE.test(before) ||
        PUNCTUATION.test(before));
    let closes =
      !SPACE.test(before) &&
      (!PUNCTUATION.test(before) ||
        SPACE.test(after) ||
        PUNCTUATION.test(after));
    if (sign === "_") {
      opens &&= !LETTER_OR_DIGIT.test(before);
      closes &&= !LETTER_OR_DIGIT.test(after);
    }
    /* Three marks are two for bold around one for italic. */
    const sizes = length === 3 ? [2, 1] : [length];
    if (closes && length === 3) sizes.reverse();
    for (const size of sizes) {
      const key = sign.repeat(size);
      const mark: Mark = {
        kind: "mark",
        text: key,
        style: size === 2 ? "bold" : "italic",
        turns: 0,
      };
      found.push(mark);
      if (closes && open.get(key)) {
        /* The openers after the one that pairs stay text, so that no two pairs cross. */
        let opener;
        do {
          opener = openers.pop()!;
          open.set(opener.key, open.get(opener.key)! - 1);
        } while (opener.key !== key);
        opener.mark.turns = 1;
        mark.turns = -1;
      } else if (opens) {
        openers.push({ mark, key });
        open.set(key, (open.get(key) ?? 0) + 1);
      }
    }
    at += length;
  };

  while (at < text.length) {
    const sign = text[at]!;
    const span = code.get(at);
    if (span) {
      found.push({ kind: "code", text: span.content });
      at = span.end;
    } else if (sign === "\\" && ESCAPABLE.test(text[at + 1] ?? "")) {
      at++;
      literal(at + 1);
    } else if (sign === "`") {
      literal(at + runLength(text, at));
    } else if (sign === "!" && text[at + 1] === "[") {
      const image = target(at + 1);
      literal(image ? image.end + 1 : at + 1);
    } else if (sign === "[") {
      link();
    } else if (sign === "<") {
      tag();
    } else if (sign === "*" || sign === "_") {
      emphasis();
    } else if (sign === "h" || sign === "H") {
      bareAddress();
    } else {
      literal(at + 1);
    }
  }
  return found;
}

function httpsAddress(written: string): string | null {
  if (!/^https:\/\/[^/\\]/i.test(written) || !URL.canParse(written))
    return null;
  const url = new URL(written);
  return url.username || url.password ? null : url.href;
}

/* A closing bracket belongs to the address only where the address opens it. */
function withoutSentenceEnd(written: string): string {
  const unopened = new Map([
    [")", 0],
    ["]", 0],
    ["}", 0],
  ]);
  const closerOf: Record<string, string> = { "(": ")", "[": "]", "{": "}" };
  for (const sign of written) {
    const closer = closerOf[sign];
    if (closer) unopened.set(closer, unopened.get(closer)! - 1);
    else if (unopened.has(sign)) unopened.set(sign, unopened.get(sign)! + 1);
  }
  let end = written.length;
  for (; end > 0; end--) {
    const sign = written[end - 1]!;
    const extra = unopened.get(sign) ?? 0;
    if (extra > 0) unopened.set(sign, extra - 1);
    else if (!SENTENCE_END.test(sign)) break;
  }
  return written.slice(0, end);
}

/* Turns the pairs of marks into the styles of what stands between them. */
function styled(found: Piece[]): Inline[] {
  const depth = { bold: 0, italic: 0 };
  const content: Inline[] = [];
  for (const piece of found) {
    if (piece.kind === "mark" && piece.turns !== 0) {
      depth[piece.style] += piece.turns;
      continue;
    }
    const style = { bold: depth.bold > 0, italic: depth.italic > 0 };
    if (piece.kind === "link") {
      content.push({ ...piece, ...style });
    } else if (piece.kind === "code") {
      content.push({ ...piece, ...style });
    } else {
      const last = content[content.length - 1];
      if (
        last?.kind === "text" &&
        last.bold === style.bold &&
        last.italic === style.italic
      ) {
        last.text += piece.text;
      } else {
        content.push({ kind: "text", text: piece.text, ...style });
      }
    }
  }
  return content;
}
