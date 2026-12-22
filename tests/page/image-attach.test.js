"use strict";

const test = require("node:test");
const assert = require("node:assert");
const path = require("node:path");

const { Terminal } = require(
  path.join(__dirname, "..", "..", "vendor", "xterm", "xterm.js"),
);
const { readPrompt, labelShown, labelHolds } = require(
  path.join(__dirname, "..", "..", "image-attach.js"),
);
const screens = require(
  path.join(__dirname, "fixtures", "prompt-screens.json"),
);

/* The emulator's buffer showing `screen`, whose characters are all one cell wide. */
function bufferOf(screen) {
  return {
    baseY: 0,
    cursorX: screen.cursor[0],
    cursorY: screen.cursor[1],
    getLine: function (y) {
      if (y < 0 || y >= screen.rows.length) return undefined;
      const text = screen.rows[y].padEnd(screen.cols);
      return {
        translateToString: function (trimRight, start, end) {
          const part = text.slice(start, end);
          return trimRight ? part.trimEnd() : part;
        },
        getCell: function (x) {
          if (x < 0 || x >= screen.cols) return undefined;
          return {
            isBgDefault: function () {
              return !screen.shaded.includes(y);
            },
          };
        },
      };
    },
  };
}

function read(screen) {
  return readPrompt(bufferOf(screen));
}

/* The reading of a real emulator that was given `data`. */
async function readTerminal(data, options) {
  const term = new Terminal({ allowProposedApi: true, cols: 40, rows: 5, ...options });
  await new Promise(function (resolve) {
    term.write(data, resolve);
  });
  return readPrompt(term.buffer.active);
}

test("the fixtures hold every case", function () {
  assert.strictEqual(screens.label.length, 26);
  assert.strictEqual(screens.secondLook.length, 6);
});

for (const screen of screens.label) {
  test("label: " + screen.name, function () {
    const before = read(screen.before);
    assert.strictEqual(!before.blank, screen.expect.prompt);
    assert.strictEqual(
      labelShown(before, read(screen.after)),
      screen.expect.shown,
    );
  });
}

for (const screen of screens.secondLook) {
  test("second look: " + screen.name, function () {
    assert.strictEqual(
      labelHolds(read(screen.label), read(screen.now)),
      screen.holds,
    );
  });
}

test("a label is not new when the prompt no longer starts with what it held", function () {
  const before = read({ cols: 80, cursor: [6, 0], rows: ["❯ look"], shaded: [] });
  const now = read({ cols: 80, cursor: [17, 0], rows: ["❯ read [Image #1]"], shaded: [] });
  assert.strictEqual(labelShown(before, now), false);
});

test("a label above an empty row with the cursor in it has not shown at the cursor", function () {
  const before = read({ cols: 80, cursor: [2, 0], rows: ["❯ "], shaded: [] });
  const now = read({ cols: 80, cursor: [2, 1], rows: ["❯ [Image #1]", "  "], shaded: [] });
  assert.strictEqual(labelShown(before, now), false);
});

test("with the cursor at column 0 there is no prompt", function () {
  const reading = read({
    cols: 80,
    cursor: [0, 0],
    rows: ["❯ [Image #1]"],
    shaded: [],
  });
  assert.deepStrictEqual(reading, {
    text: "",
    blank: true,
    plain: false,
    underEcho: false,
  });
});

test("an empty buffer holds no prompt", function () {
  const reading = read({ cols: 80, cursor: [2, 1], rows: [], shaded: [] });
  assert.deepStrictEqual(reading, {
    text: "",
    blank: true,
    plain: false,
    underEcho: false,
  });
});

test("wide characters before the cursor are read up to the cursor and no further", async function () {
  const before = await readTerminal("❯ 日本");
  assert.deepStrictEqual(before, {
    text: "❯日本",
    blank: false,
    plain: true,
    underEcho: false,
  });

  const now = await readTerminal("❯ 日本 [Image #1]");
  assert.strictEqual(now.text, "❯日本[Image#1]");
  assert.strictEqual(labelShown(before, now), true);

  const behind = await readTerminal("❯ 日本 [Image #1] and\x1b[4D");
  assert.strictEqual(behind.text, "❯日本[Image#1]");
});

test("a prompt below the scrollback is read at the cursor's own row", async function () {
  const reading = await readTerminal("line\r\n".repeat(12) + "❯ [Image #2]");
  assert.strictEqual(reading.text, "❯[Image#2]");
});

test("a background of its own left of the cursor is seen in the emulator", async function () {
  const before = await readTerminal("❯ ");
  const echo = await readTerminal("\x1b[48;5;237m❯ [Image #4]");
  assert.strictEqual(echo.plain, false);
  assert.strictEqual(labelShown(before, echo), false);
});
