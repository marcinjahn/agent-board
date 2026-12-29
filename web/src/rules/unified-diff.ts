/* The lines of a unified diff as git writes it. Nothing in it is an error: a line that is not
   understood is a plain one. */

export type DiffLine = {
  kind: "added" | "removed" | "context" | "hunk" | "note" | "plain";
  /** Its number in the file before and after, where it is a line of it. */
  before: number | null;
  after: number | null;
  /** Without the sign that git puts in front of it. */
  text: string;
};

const HUNK = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/;

/* What a header says that stands in the file's row already, or that only git needs. */
const SAID_ELSEWHERE =
  /^(diff --git |index [\da-f]|--- |\+\+\+ |new file mode |deleted file mode |(dis)?similarity index |(rename|copy) (from|to) )/;

const MODE = /^(old|new) mode /;

const SIGNS = { added: "+", removed: "−" };

/* How much of a hunk is still to come. A line within it that looks like a header is content. */
type Hunk = {
  before: number;
  after: number;
  linesBefore: number;
  linesAfter: number;
};

export function diffLines(text: string): DiffLine[] {
  const written = text.split("\n");
  if (written[written.length - 1] === "") written.pop();
  const lines: DiffLine[] = [];
  let hunk: Hunk | null = null;
  for (const line of written) {
    const start = HUNK.exec(line);
    const content: DiffLine | null = hunk && lineWithin(hunk, line);
    if (content) {
      lines.push(content);
    } else if (start) {
      hunk = {
        before: Number(start[1]),
        after: Number(start[3]),
        linesBefore: Number(start[2] ?? 1),
        linesAfter: Number(start[4] ?? 1),
      };
      lines.push(unnumbered("hunk", line));
    } else if (line.startsWith("\\")) {
      lines.push(unnumbered("note", "No newline at end of file"));
    } else {
      hunk = null;
      if (MODE.test(line)) lines.push(unnumbered("note", line));
      else if (!SAID_ELSEWHERE.test(line))
        lines.push(unnumbered("plain", line));
    }
  }
  return lines;
}

/* Null for a line that is none of the hunk's. */
function lineWithin(hunk: Hunk, line: string): DiffLine | null {
  const sign = line.charAt(0);
  const text = line.slice(1);
  if (sign === "+" && hunk.linesAfter > 0) {
    hunk.linesAfter--;
    return { kind: "added", before: null, after: hunk.after++, text };
  }
  if (sign === "-" && hunk.linesBefore > 0) {
    hunk.linesBefore--;
    return { kind: "removed", before: hunk.before++, after: null, text };
  }
  /* The space before an empty line gets lost on some ways. */
  const isContext = sign === " " || sign === "";
  if (isContext && hunk.linesBefore > 0 && hunk.linesAfter > 0) {
    hunk.linesBefore--;
    hunk.linesAfter--;
    return {
      kind: "context",
      before: hunk.before++,
      after: hunk.after++,
      text,
    };
  }
  return null;
}

function unnumbered(kind: "hunk" | "note" | "plain", text: string): DiffLine {
  return { kind, before: null, after: null, text };
}

/* What stands before each of the lines: both numbers and the sign, all equally wide. */
export function gutters(lines: DiffLine[]): string[] {
  const digits = lines.reduce(
    (most, { before, after }) => Math.max(most, before ?? 0, after ?? 0),
    0,
  );
  const width = String(digits).length;
  const padded = (number: number | null) =>
    String(number ?? "").padStart(width);
  return lines.map(({ kind, before, after }) => {
    const sign = kind === "added" || kind === "removed" ? SIGNS[kind] : " ";
    return padded(before) + " " + padded(after) + " " + sign;
  });
}
