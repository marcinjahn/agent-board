import assert from "node:assert";
import { describe, test } from "vitest";

import {
  reportBlocks,
  type Block,
  type Inline,
} from "../../src/rules/report-text.ts";

/* A short writing of the result: bold in `<b>`, italic in `<i>`, code in `<c>`, a link as
   `<a address>text</a>`. */
function inline(content: Inline[]): string {
  return content
    .map((part) => {
      let written =
        part.kind === "link"
          ? `<a ${part.address}>${part.text}</a>`
          : part.kind === "code"
            ? `<c>${part.text}</c>`
            : part.text;
      if (part.italic) written = `<i>${written}</i>`;
      return part.bold ? `<b>${written}</b>` : written;
    })
    .join("");
}

function block(found: Block): unknown {
  switch (found.kind) {
    case "paragraph":
      return inline(found.content);
    case "heading":
      return [`h${found.size}`, inline(found.content)];
    case "code":
      return ["code", found.text];
    case "table":
      return [
        "table",
        found.head.map(inline),
        ...found.rows.map((row) => row.map(inline)),
      ];
    case "list":
      return [
        found.first ?? "-",
        ...found.items.map(({ content, below }) =>
          below.length
            ? [
                inline(content),
                ...below.map((sub) => [
                  sub.first ?? "-",
                  ...sub.items.map(inline),
                ]),
              ]
            : inline(content),
        ),
      ];
  }
}

const read = (text: string) => reportBlocks(text).map(block);

type Case = [name: string, text: string, expected: unknown[]];

/* Texts that are one paragraph and show every character as written. */
const plain = (name: string, text: string): Case => [name, text, [text]];

describe("blocks", () => {
  test.each<Case>([
    ["an empty text", "", []],
    ["blank lines only", "\n \n\t\n", []],
    ["paragraphs", "one\ntwo\n\nthree", ["one\ntwo", "three"]],
    [
      "lines ended by a carriage return",
      "one\r\ntwo\r\n\r\n- three\r\n",
      ["one\ntwo", ["-", "three"]],
    ],
    [
      "headings",
      "# One\n## Two\n### Three ###",
      [
        ["h1", "One"],
        ["h2", "Two"],
        ["h2", "Three"],
      ],
    ],
    ["a heading ending in a sign", "# C#", [["h1", "C#"]]],
    plain("a number sign with no space", "#12 is done"),
    plain("a number sign alone", "#"),
    ["a bullet list", "- one\n* two\n+ three", [["-", "one", "two", "three"]]],
    [
      "a numbered list keeping its first number",
      "4. four\n5) five",
      [[4, "four", "five"]],
    ],
    [
      "a list directly after a paragraph",
      "Done:\n- one",
      ["Done:", ["-", "one"]],
    ],
    [
      "a paragraph directly after a list",
      "- one\nafter",
      [["-", "one"], "after"],
    ],
    [
      "a list with blank lines between its items",
      "1. one\n\n2. two",
      [[1, "one", "two"]],
    ],
    [
      "a numbered list after a bullet list",
      "- one\n1. two",
      [
        ["-", "one"],
        [1, "two"],
      ],
    ],
    [
      "two levels, a deeper one counting as the second",
      "- one\n  - two\n      - three\n  7. seven\n- four",
      [["-", ["one", ["-", "two", "three"], [7, "seven"]], "four"]],
    ],
    [
      "an item that goes on",
      "- one\n  more\n\n  further",
      [["-", "one\nmore\n\nfurther"]],
    ],
    plain("a minus before a number", "-1 degrees"),
    [
      "fenced code, kept as it is",
      "```ts\n**a**\n\n  - b <i>\n```\nafter",
      [["code", "**a**\n\n  - b <i>"], "after"],
    ],
    ["a fence that is never closed", "~~~\n# a\n```", [["code", "# a\n```"]]],
    [
      "a fence closed only by as many marks",
      "````\n```\n````",
      [["code", "```"]],
    ],
    ["an indented fence", "  ```\n    a\n  ```", [["code", "  a"]]],
    ["backticks around words on one line", "```a```", ["<c>a</c>"]],
    [
      "a table",
      "| a | **b** |\n|:--|--:|\n| 1 | `x|y` |\n| 2 \\| 3 | |\nafter",
      [
        ["table", ["a", "<b>b</b>"], ["1", "<c>x|y</c>"], ["2 | 3", ""]],
        "after",
      ],
    ],
    [
      "a table without outer pipes",
      "a | b\n--- | ---\n1 | 2",
      [["table", ["a", "b"], ["1", "2"]]],
    ],
    [
      "rows with too few and too many cells",
      "|a|b|\n|-|-|\n|1|\n|1|2|3|4|",
      [["table", ["a", "b"], ["1", ""], ["1", "2 | 3 | 4"]]],
    ],
    plain("pipes with no divider line", "a | b\n1 | 2"),
    plain("a divider of another width", "a | b\n---|"),
  ])("%s", (_, text, expected) => {
    assert.deepStrictEqual(read(text), expected);
  });

  test("a table of very many columns stays text", () => {
    const [found] = reportBlocks(`${"|a".repeat(30)}|\n${"|-".repeat(30)}|`);
    assert.strictEqual(found?.kind, "paragraph");
  });
});

describe("inline parts", () => {
  test.each<Case>([
    [
      "bold and italic",
      "**a** __b__ *c* _d_",
      ["<b>a</b> <b>b</b> <i>c</i> <i>d</i>"],
    ],
    ["both at once", "***a***", ["<b><i>a</i></b>"]],
    [
      "one inside the other",
      "**a *b* c**",
      ["<b>a </b><b><i>b</i></b><b> c</b>"],
    ],
    ["pairs that would cross", "*a **b* c**", ["<i>a **b</i> c**"]],
    ["bold up to a sentence's end", "(**a**).", ["(<b>a</b>)."]],
    plain("a star between spaces", "a * b"),
    plain("products", "2 * 3 * 4 and 2*3*4"),
    plain("a name with underscores", "snake_case_name and __init__s"),
    plain("patterns of files", "*.ts and *.js"),
    plain("marks never closed", "**a and *b and _c and `d and [e](f"),
    plain("a long run of marks", "a **** b"),
    [
      "code, with nothing parsed inside",
      "`**a** [b](https://c.d) \\`",
      ["<c>**a** [b](https://c.d) \\</c>"],
    ],
    ["code holding a backtick", "`` a`b ``", ["<c>a`b</c>"]],
    [
      "backslashes before marks",
      "\\*a\\* \\`b\\` \\[c](d) \\\\",
      ["*a* `b` [c](d) \\"],
    ],
    plain("a backslash before a letter", "C:\\new"),
    [
      "a link",
      "see [the run](https://ci.test/1).",
      ["see <a https://ci.test/1>the run</a>."],
    ],
    [
      "a bold link",
      "**[a](https://b.test/)**",
      ["<b><a https://b.test/>a</a></b>"],
    ],
    [
      "a link whose text looks like another address",
      "[https://bank.test](https://other.test/x)",
      ["<a https://other.test/x>https://bank.test</a>"],
    ],
    [
      "a link's address with brackets",
      "[a](https://b.test/c_(d))",
      ["<a https://b.test/c_(d)>a</a>"],
    ],
    [
      "a host of letters that look alike, in the form that opens",
      "https://\u0430pple.test/",
      ["<a https://xn--pple-43d.test/>https://xn--pple-43d.test/</a>"],
    ],
    [
      "a bare address before the end of a sentence",
      "See https://a.test/b?c=1. Or (https://d.test/e), https://f.test/g!",
      [
        "See <a https://a.test/b?c=1>https://a.test/b?c=1</a>. " +
          "Or (<a https://d.test/e>https://d.test/e</a>), <a https://f.test/g>https://f.test/g</a>!",
      ],
    ],
    [
      "a bare address with brackets and underscores of its own",
      "https://a.test/b_(c)_d",
      ["<a https://a.test/b_(c)_d>https://a.test/b_(c)_d</a>"],
    ],
    [
      "a bare address in bold",
      "**https://a.test/**",
      ["<b><a https://a.test/>https://a.test/</a></b>"],
    ],
    plain("an http link", "[a](http://b.test) http://c.test/?d=https://e.test"),
    plain("a javascript link", "[a](javascript:alert(1))"),
    plain(
      "a javascript link naming an address",
      "[a](javascript:go('https://b.test'))",
    ),
    plain("a data link", "[a](data:text/html,<script>alert(1)</script>)"),
    plain("a link to a path", "[a](/etc/passwd) [b](//c.test)"),
    plain(
      "a link with a user name",
      "[a](https://user@b.test) https://user:pw@c.test/",
    ),
    plain(
      "an address nothing can read",
      "[a](https://[) https:// https:///b https://…",
    ),
    plain("a scheme inside a word", "xhttps://a.test"),
    plain("an image", '![a](https://b.test/c.png) ![d](https://e.test "f")'),
    [
      "an image whose text holds a link",
      "![[a](https://b.test)](c)",
      ["![[a](https://b.test)](c)"],
    ],
    plain("HTML with an event handler", '<img src=x onerror="alert(1)">'),
    plain(
      "HTML holding an address and marks",
      '<a href="https://b.test" title="**c**">',
    ),
    ["bold between two HTML tags", "<div>**a**</div>", ["<div><b>a</b></div>"]],
    plain("a footnote", "a[^1] and [^note]"),
  ])("%s", (_, text, expected) => {
    assert.deepStrictEqual(read(text), expected);
  });

  test("an address too long to be one stays text", () => {
    const address = `https://a.test/${"b".repeat(3000)}`;
    assert.deepStrictEqual(read(address), [address]);
    assert.deepStrictEqual(read(`[c](${address})`), [`[c](${address})`]);
  });
});

describe("any text is read in little time", () => {
  const filled = (unit: string) =>
    unit.repeat(Math.ceil(8000 / unit.length)).slice(0, 8000);

  test.each([
    "*",
    "_",
    "[",
    "]",
    "(",
    "<",
    "\\",
    "`",
    "|",
    "#",
    " ",
    "> ",
    "- ",
    "*a ",
    "a* ",
    "**a *",
    "` `` ",
    "![",
    "[a](",
    "[](https://",
    "[a](https://u@b/",
    "<a ",
    "https://",
    "(https://a.test/",
    "|a\n|-\n",
    "```\n",
  ])(
    "of %j repeated",
    (unit) => {
      reportBlocks(filled(unit));
    },
    1000,
  );

  test.each([
    ["deep indentation", `${" ".repeat(7990)}- a`],
    [
      "ever deeper lists",
      Array.from({ length: 120 }, (_, depth) => `${" ".repeat(depth)}- a`).join(
        "\n",
      ),
    ],
    ["a heading of spaces", `# a${" ".repeat(7990)}#`],
    [
      "a wide table with many rows",
      `${"|a".repeat(20)}|\n${"|-".repeat(20)}|\n${"|\n".repeat(3900)}`,
    ],
    ["an address of closing brackets", `https://a.test/${")".repeat(7980)}`],
  ])(
    "of %s",
    (_, text) => {
      reportBlocks(text);
    },
    1000,
  );
});
