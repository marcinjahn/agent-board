"use strict";

const test = require("node:test");
const assert = require("node:assert");
const path = require("node:path");

const PageLayout = require(path.join(__dirname, "..", "..", "page-layout.js"));
const TerminalSize = require(
  path.join(__dirname, "..", "..", "terminal-size.js"),
);
const { SIDE_BY_SIDE_COLUMNS, sideBySideWidth, wide, views, leavesTerminal } =
  PageLayout;

const DESKTOP = {
  padLeft: 16,
  padRight: 16,
  column: 560,
  gap: 24,
  frameBorders: 2,
  cellWidth: 7.8,
  scrollbar: 15,
};

function measures(changes) {
  return Object.assign({}, DESKTOP, changes);
}

function without(name) {
  const copy = measures({});
  delete copy[name];
  return copy;
}

test("the side-by-side layout is for a terminal of at least 80 columns", function () {
  assert.strictEqual(SIDE_BY_SIDE_COLUMNS, 80);
});

test("the width for the side-by-side layout on the desktop measures is 1257 pixels", function () {
  assert.strictEqual(sideBySideWidth(DESKTOP), 1257);
});

test("the width for the side-by-side layout is 15 pixels less with overlay scrollbars", function () {
  assert.strictEqual(sideBySideWidth(measures({ scrollbar: 0 })), 1242);
});

test("a cell of 7.83 pixels with a 15 pixel scrollbar needs 1259 pixels", function () {
  assert.strictEqual(sideBySideWidth(measures({ cellWidth: 7.83 })), 1259);
});

test("the 80 columns of the terminal are rounded up when the cell makes them end on a half pixel or more", function () {
  // 80 * 7.8125 = 625 and 80 * 7.81 = 624.8, which round to 625
  assert.strictEqual(sideBySideWidth(measures({ cellWidth: 7.81 })), 1258);
  assert.strictEqual(sideBySideWidth(measures({ cellWidth: 7.8125 })), 1258);
});

test("the 80 columns of the terminal are rounded down when the cell makes them end below a half pixel", function () {
  // 80 * 7.804 = 624.32, which rounds to 624
  assert.strictEqual(sideBySideWidth(measures({ cellWidth: 7.804 })), 1257);
});

test("the width for the side-by-side layout is unknown when a measure is missing", function () {
  for (const name of Object.keys(DESKTOP)) {
    assert.strictEqual(sideBySideWidth(without(name)), null, name);
  }
  assert.strictEqual(sideBySideWidth(undefined), null);
  assert.strictEqual(sideBySideWidth(null), null);
});

test("the width for the side-by-side layout is unknown when a measure is not a finite number", function () {
  for (const name of Object.keys(DESKTOP)) {
    assert.strictEqual(
      sideBySideWidth(measures({ [name]: NaN })),
      null,
      name + " NaN",
    );
    assert.strictEqual(
      sideBySideWidth(measures({ [name]: Infinity })),
      null,
      name + " Infinity",
    );
    assert.strictEqual(
      sideBySideWidth(measures({ [name]: "7.8" })),
      null,
      name + " string",
    );
  }
});

test("the width for the side-by-side layout is unknown when a measure is negative", function () {
  for (const name of Object.keys(DESKTOP)) {
    assert.strictEqual(sideBySideWidth(measures({ [name]: -1 })), null, name);
  }
});

test("the width for the side-by-side layout is unknown when the cell has no width", function () {
  assert.strictEqual(sideBySideWidth(measures({ cellWidth: 0 })), null);
  assert.strictEqual(sideBySideWidth(measures({ cellWidth: -7.8 })), null);
  assert.strictEqual(sideBySideWidth(measures({ cellWidth: NaN })), null);
  assert.strictEqual(sideBySideWidth(without("cellWidth")), null);
});

test("zero paddings, gap, borders and scrollbar are valid measures", function () {
  const bare = {
    padLeft: 0,
    padRight: 0,
    column: 0,
    gap: 0,
    frameBorders: 0,
    cellWidth: 8,
    scrollbar: 0,
  };
  assert.strictEqual(sideBySideWidth(bare), 640);
});

test("the width for the side-by-side layout leaves the terminal room for exactly 80 columns", function () {
  const cells = [7.8, 7.81, 7.804, 7.83, 8.4, 9.6015];
  for (const cellWidth of cells) {
    for (const scrollbar of [0, 15]) {
      const m = measures({ cellWidth: cellWidth, scrollbar: scrollbar });
      const needed = sideBySideWidth(m);
      const room =
        needed -
        m.padLeft -
        m.padRight -
        m.column -
        m.gap -
        m.frameBorders -
        m.scrollbar;
      const cell = { width: cellWidth, height: 17 };
      const label = "cell " + cellWidth + ", scrollbar " + scrollbar;
      assert.strictEqual(
        TerminalSize.fit({ width: room, height: 600 }, cell).cols,
        SIDE_BY_SIDE_COLUMNS,
        label,
      );
      assert.strictEqual(
        TerminalSize.fit({ width: room - 1, height: 600 }, cell).cols,
        SIDE_BY_SIDE_COLUMNS - 1,
        label + ", one pixel less",
      );
    }
  }
});

test("a window is wide at exactly the width needed", function () {
  assert.strictEqual(
    wide({ windowWidth: 1257, needed: 1257, finePointer: true }),
    true,
  );
  assert.strictEqual(
    wide({ windowWidth: 2560, needed: 1257, finePointer: true }),
    true,
  );
});

test("a window one pixel below the width needed is not wide", function () {
  assert.strictEqual(
    wide({ windowWidth: 1256, needed: 1257, finePointer: true }),
    false,
  );
});

test("a window with a coarse pointer is not wide at any width", function () {
  for (const windowWidth of [1257, 2560, 10000]) {
    assert.strictEqual(
      wide({ windowWidth: windowWidth, needed: 1257, finePointer: false }),
      false,
      String(windowWidth),
    );
  }
});

test("a window is not wide when the width needed is unknown", function () {
  assert.strictEqual(
    wide({ windowWidth: 5000, needed: null, finePointer: true }),
    false,
  );
});

test("a live session is shown in both views side by side whatever view is selected", function () {
  for (const view of ["decisions", "control"]) {
    assert.deepStrictEqual(views({ wide: true, state: "live", view: view }), {
      decisions: true,
      control: true,
      switcher: false,
    });
  }
});

test("a session that has ended or is not controllable is shown in the Decisions view alone side by side", function () {
  for (const state of ["ended", "not controllable"]) {
    for (const view of ["decisions", "control"]) {
      assert.deepStrictEqual(
        views({ wide: true, state: state, view: view }),
        { decisions: true, control: false, switcher: false },
        state + " " + view,
      );
    }
  }
});

test("a narrow window shows the Control view with the switch when the Control view is selected", function () {
  for (const state of ["live", "ended", "not controllable"]) {
    assert.deepStrictEqual(
      views({ wide: false, state: state, view: "control" }),
      { decisions: false, control: true, switcher: true },
      state,
    );
  }
});

test("a narrow window shows the Decisions view with the switch when the Decisions view is selected", function () {
  for (const state of ["live", "ended", "not controllable"]) {
    assert.deepStrictEqual(
      views({ wide: false, state: state, view: "decisions" }),
      { decisions: true, control: false, switcher: true },
      state,
    );
  }
});

function chord(changes) {
  return Object.assign(
    {
      type: "keydown",
      altKey: true,
      ctrlKey: false,
      metaKey: false,
      shiftKey: false,
      code: "Backquote",
    },
    changes,
  );
}

test("Alt and the backquote key leave the terminal on keydown, keypress and keyup", function () {
  for (const type of ["keydown", "keypress", "keyup"]) {
    assert.strictEqual(leavesTerminal(chord({ type: type })), true, type);
  }
});

test("the chord is recognised by the physical key whatever character it types", function () {
  assert.strictEqual(
    leavesTerminal(chord({ key: "\u00ab", code: "Backquote" })),
    true,
  );
  assert.strictEqual(leavesTerminal(chord({ key: "`", code: "KeyA" })), false);
});

test("Alt and the backquote key with Ctrl, Meta or Shift added do not leave the terminal", function () {
  for (const modifier of ["ctrlKey", "metaKey", "shiftKey"]) {
    assert.strictEqual(
      leavesTerminal(chord({ [modifier]: true })),
      false,
      modifier,
    );
  }
});

test("Alt with another key does not leave the terminal", function () {
  for (const code of ["KeyA", "Digit1", "Tab", "Backslash"]) {
    assert.strictEqual(leavesTerminal(chord({ code: code })), false, code);
  }
});

test("a plain backquote key and Escape do not leave the terminal", function () {
  assert.strictEqual(leavesTerminal(chord({ altKey: false })), false);
  assert.strictEqual(
    leavesTerminal(chord({ altKey: false, code: "Escape" })),
    false,
  );
  assert.strictEqual(leavesTerminal(chord({ code: "Escape" })), false);
});
