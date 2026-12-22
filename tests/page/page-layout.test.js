"use strict";

const test = require("node:test");
const assert = require("node:assert");
const path = require("node:path");

const PageLayout = require(path.join(__dirname, "..", "..", "page-layout.js"));
const TerminalSize = require(
  path.join(__dirname, "..", "..", "terminal-size.js"),
);
const {
  SIDE_BY_SIDE_COLUMNS,
  KEYBOARD_MIN_HEIGHT,
  sideBySideWidth,
  wide,
  views,
  keyboardOpen,
  controlParts,
  stripWheel,
  scrollsWithin,
  leavesTerminal,
} = PageLayout;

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

test("a starting session has the Control view alone, with no switcher, at every width", function () {
  for (const wideWindow of [false, true]) {
    for (const view of ["decisions", "control"]) {
      for (const state of ["live", "ended", "not controllable"]) {
        assert.deepStrictEqual(
          views({ wide: wideWindow, state: state, view: view, starting: true }),
          { decisions: false, control: true, switcher: false },
          [wideWindow, view, state].join(" "),
        );
      }
    }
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

function parts(changes) {
  return controlParts(
    Object.assign(
      {
        finePointer: true,
        wide: false,
        view: "control",
        terminal: false,
        keyboardOpen: false,
        messageFocused: false,
      },
      changes,
    ),
  );
}

const FINE_PARTS = {
  tabs: true,
  header: "full",
  bar: false,
  keyRow: false,
  messageBox: true,
  messageGrows: "focus-or-text",
  start: "tabs",
  form: "over",
};

test("with a fine pointer side by side, the header stays full and the message box shows in either view", function () {
  for (const view of ["control", "decisions"]) {
    for (const open of [false, true]) {
      for (const messageFocused of [false, true]) {
        assert.deepStrictEqual(
          parts({
            wide: true,
            view: view,
            terminal: true,
            keyboardOpen: open,
            messageFocused: messageFocused,
          }),
          FINE_PARTS,
          view + " " + open + " " + messageFocused,
        );
      }
    }
  }
});

test("with a fine pointer below the side-by-side width, the Control view has a one-line header and a message box", function () {
  assert.deepStrictEqual(parts({ view: "control", terminal: true }), {
    tabs: true,
    header: "line",
    bar: false,
    keyRow: false,
    messageBox: true,
    messageGrows: "focus-or-text",
    start: "tabs",
    form: "over",
  });
});

test("with a fine pointer below the side-by-side width, the Decisions view has the full header and no message box", function () {
  assert.deepStrictEqual(parts({ view: "decisions" }), {
    tabs: true,
    header: "full",
    bar: false,
    keyRow: false,
    messageBox: false,
    messageGrows: "focus-or-text",
    start: "bar",
    form: "block",
  });
});

test("with a fine pointer, an open keyboard and a focused message box change nothing", function () {
  for (const view of ["control", "decisions"]) {
    assert.deepStrictEqual(
      parts({
        view: view,
        terminal: view === "control",
        keyboardOpen: true,
        messageFocused: true,
      }),
      parts({ view: view, terminal: view === "control" }),
      view,
    );
  }
});

test("without a fine pointer, the Decisions view is unchanged whatever the window width", function () {
  for (const wideWindow of [false, true]) {
    assert.deepStrictEqual(
      parts({ finePointer: false, wide: wideWindow, view: "decisions" }),
      {
        tabs: true,
        header: "full",
        bar: false,
        keyRow: false,
        messageBox: false,
        messageGrows: "focus",
        start: "bar",
        form: "block",
      },
      "wide " + wideWindow,
    );
  }
});

test("without a fine pointer, the Decisions view ignores the keyboard", function () {
  assert.deepStrictEqual(
    parts({
      finePointer: false,
      view: "decisions",
      keyboardOpen: true,
      messageFocused: true,
    }),
    parts({ finePointer: false, view: "decisions" }),
  );
});

test("without a fine pointer, the Control view is compact with a bar, a key row and a message box", function () {
  for (const wideWindow of [false, true]) {
    assert.deepStrictEqual(
      parts({ finePointer: false, wide: wideWindow, view: "control" }),
      {
        tabs: false,
        header: "none",
        bar: true,
        keyRow: true,
        messageBox: true,
        messageGrows: "focus",
        start: "none",
        form: "none",
      },
      "wide " + wideWindow,
    );
  }
});

test("without a fine pointer, an open keyboard with the terminal focused drops the bar and the message box and keeps the key row", function () {
  for (const wideWindow of [false, true]) {
    assert.deepStrictEqual(
      parts({
        finePointer: false,
        wide: wideWindow,
        view: "control",
        keyboardOpen: true,
        messageFocused: false,
      }),
      {
        tabs: false,
        header: "none",
        bar: false,
        keyRow: true,
        messageBox: false,
        messageGrows: "focus",
        start: "none",
        form: "none",
      },
      "wide " + wideWindow,
    );
  }
});

test("without a fine pointer, an open keyboard with the message box focused drops the bar and keeps the message box and the key row", function () {
  assert.deepStrictEqual(
    parts({
      finePointer: false,
      view: "control",
      keyboardOpen: true,
      messageFocused: true,
    }),
    {
      tabs: false,
      header: "none",
      bar: false,
      keyRow: true,
      messageBox: true,
      messageGrows: "focus",
      start: "none",
      form: "none",
    },
  );
});

test("without a fine pointer, a focused message box changes nothing while the keyboard is closed", function () {
  assert.deepStrictEqual(
    parts({ finePointer: false, view: "control", messageFocused: true }),
    parts({ finePointer: false, view: "control" }),
  );
});

test("the start button is in the tab strip while a terminal is on screen at a desk, in the bar otherwise, and absent from the compact Control view", function () {
  const cases = [
    [true, true, "control", true, "tabs"],
    [true, true, "decisions", true, "tabs"],
    [true, true, "decisions", false, "bar"],
    [true, true, "control", false, "bar"],
    [true, false, "control", true, "tabs"],
    [true, false, "control", false, "bar"],
    [true, false, "decisions", false, "bar"],
    [false, false, "control", false, "none"],
    [false, true, "control", false, "none"],
    [false, false, "decisions", false, "bar"],
    [false, true, "decisions", false, "bar"],
  ];
  for (const [finePointer, wideWindow, view, terminal, start] of cases) {
    for (const keyboardOpen of [false, true]) {
      assert.strictEqual(
        parts({
          finePointer: finePointer,
          wide: wideWindow,
          view: view,
          terminal: terminal,
          keyboardOpen: keyboardOpen,
        }).start,
        start,
        [finePointer, wideWindow, view, terminal, keyboardOpen].join(" "),
      );
    }
  }
});

test("a starting session has the parts of the Control view at that width and pointer, without the message box and, on a phone, with the tab strip while the keyboard is closed", function () {
  const cases = [
    { finePointer: true, wide: true },
    { finePointer: true, wide: false },
    { finePointer: false, wide: false },
    { finePointer: false, wide: true },
  ];
  for (const pointer of cases) {
    for (const terminal of [false, true]) {
      for (const keyboardOpen of [false, true]) {
        for (const messageFocused of [false, true]) {
          for (const view of ["control", "decisions"]) {
            const settings = Object.assign({}, pointer, {
              terminal: terminal,
              keyboardOpen: keyboardOpen,
              messageFocused: messageFocused,
            });
            const control = parts(Object.assign({ view: "control" }, settings));
            const starting = parts(
              Object.assign({ view: view, starting: true }, settings),
            );
            const expected = Object.assign({}, control, { messageBox: false });
            if (!pointer.finePointer) expected.tabs = !keyboardOpen;
            assert.deepStrictEqual(
              starting,
              expected,
              JSON.stringify([settings, view]),
            );
          }
        }
      }
    }
  }
});

test("a starting session at a desk has the tab strip, the full header side by side and a one-line header below, no key row, and no message box", function () {
  assert.deepStrictEqual(parts({ wide: true, terminal: true, starting: true }), {
    tabs: true,
    header: "full",
    bar: false,
    keyRow: false,
    messageBox: false,
    messageGrows: "focus-or-text",
    start: "tabs",
    form: "over",
  });
  assert.deepStrictEqual(parts({ terminal: true, starting: true }), {
    tabs: true,
    header: "line",
    bar: false,
    keyRow: false,
    messageBox: false,
    messageGrows: "focus-or-text",
    start: "tabs",
    form: "over",
  });
});

test("a starting session on a phone has the tab strip, the bar and the key row while the keyboard is closed, and the key row alone while it is open", function () {
  assert.deepStrictEqual(parts({ finePointer: false, starting: true }), {
    tabs: true,
    header: "none",
    bar: true,
    keyRow: true,
    messageBox: false,
    messageGrows: "focus",
    start: "none",
    form: "none",
  });
  assert.deepStrictEqual(
    parts({ finePointer: false, keyboardOpen: true, starting: true }),
    {
      tabs: false,
      header: "none",
      bar: false,
      keyRow: true,
      messageBox: false,
      messageGrows: "focus",
      start: "none",
      form: "none",
    },
  );
});

test("the start form opens over the page at every desk layout that shows a terminal, whether or not the tab strip is there to hold the button", function () {
  const cases = [
    { view: "control", terminal: true },
    { wide: true, view: "control", terminal: true },
    { wide: true, view: "decisions", terminal: true },
    { view: "control", terminal: true, starting: true },
    { wide: true, terminal: true, starting: true },
  ];
  for (const settings of cases) {
    assert.strictEqual(parts(settings).form, "over", JSON.stringify(settings));
  }
});

test("the start form is part of a page that shows no terminal", function () {
  const cases = [
    { view: "decisions" },
    { view: "control" },
    { view: "decisions", wide: true },
    { finePointer: false, view: "decisions" },
    { finePointer: false, view: "decisions", wide: true },
  ];
  for (const settings of cases) {
    assert.strictEqual(
      parts(settings).form,
      "block",
      JSON.stringify(settings),
    );
  }
});

test("there is no start form in the compact Control view", function () {
  for (const starting of [false, true]) {
    for (const keyboardOpen of [false, true]) {
      assert.strictEqual(
        parts({
          finePointer: false,
          terminal: true,
          starting: starting,
          keyboardOpen: keyboardOpen,
        }).form,
        "none",
        [starting, keyboardOpen].join(" "),
      );
    }
  }
});

function wheel(changes) {
  return stripWheel(
    Object.assign(
      {
        overflows: true,
        deltaX: 0,
        deltaY: 100,
        ctrlKey: false,
        metaKey: false,
      },
      changes,
    ),
  );
}

test("a vertical wheel turns an overflowing strip and is stopped over one that does not overflow", function () {
  for (const deltaY of [100, -100]) {
    assert.strictEqual(wheel({ deltaY: deltaY }), "turn", "deltaY " + deltaY);
    assert.strictEqual(
      wheel({ deltaY: deltaY, overflows: false }),
      "stop",
      "deltaY " + deltaY,
    );
  }
});

test("a sideways or equally diagonal wheel over the strip is left to the browser", function () {
  for (const overflows of [false, true]) {
    for (const [deltaX, deltaY] of [
      [100, 0],
      [-100, 20],
      [100, 100],
      [-100, 100],
    ]) {
      assert.strictEqual(
        wheel({ overflows: overflows, deltaX: deltaX, deltaY: deltaY }),
        "leave",
        [overflows, deltaX, deltaY].join(" "),
      );
    }
  }
});

test("a wheel over the strip with Ctrl or Meta held is left to the browser", function () {
  for (const overflows of [false, true]) {
    assert.strictEqual(wheel({ overflows: overflows, ctrlKey: true }), "leave");
    assert.strictEqual(wheel({ overflows: overflows, metaKey: true }), "leave");
  }
});

function box(scrollTop, scrollHeight) {
  return {
    scrollTop: scrollTop,
    clientHeight: 100,
    scrollHeight: scrollHeight === undefined ? 300 : scrollHeight,
  };
}

test("nothing scrolls without a box, or with one that does not overflow", function () {
  for (const deltaY of [100, -100]) {
    assert.strictEqual(scrollsWithin([], deltaY), false);
    assert.strictEqual(scrollsWithin([box(0, 100)], deltaY), false);
  }
});

test("a box scrolls away from the end it is at, and both ways from the middle", function () {
  assert.strictEqual(scrollsWithin([box(0)], -100), false);
  assert.strictEqual(scrollsWithin([box(0)], 100), true);
  assert.strictEqual(scrollsWithin([box(100)], -100), true);
  assert.strictEqual(scrollsWithin([box(100)], 100), true);
  assert.strictEqual(scrollsWithin([box(200)], -100), true);
  assert.strictEqual(scrollsWithin([box(200)], 100), false);
});

test("a box within a pixel of an end is at that end", function () {
  assert.strictEqual(scrollsWithin([box(1)], -100), false);
  assert.strictEqual(scrollsWithin([box(199)], 100), false);
  assert.strictEqual(scrollsWithin([box(1.5)], -100), true);
  assert.strictEqual(scrollsWithin([box(198.5)], 100), true);
});

test("an outer box scrolls on when the inner one is at its end", function () {
  assert.strictEqual(scrollsWithin([box(200), box(50)], 100), true);
  assert.strictEqual(scrollsWithin([box(0), box(50)], -100), true);
  assert.strictEqual(scrollsWithin([box(200), box(200)], 100), false);
});

function keyboard(changes) {
  return keyboardOpen(
    Object.assign(
      {
        finePointer: false,
        textFocused: true,
        visibleHeight: 400,
        tallestHeight: 800,
      },
      changes,
    ),
  );
}

test("the keyboard is open when a text field has the focus and the viewport is far below the tallest", function () {
  assert.strictEqual(KEYBOARD_MIN_HEIGHT, 120);
  assert.strictEqual(keyboard({}), true);
});

test("the keyboard is never open with a fine pointer", function () {
  assert.strictEqual(keyboard({ finePointer: true }), false);
});

test("the keyboard is not open without a focused text field", function () {
  assert.strictEqual(keyboard({ textFocused: false }), false);
  assert.strictEqual(keyboard({ textFocused: undefined }), false);
});

test("the keyboard is open only when the viewport is more than 120 pixels below the tallest", function () {
  assert.strictEqual(keyboard({ visibleHeight: 800 - 119 }), false);
  assert.strictEqual(keyboard({ visibleHeight: 800 - 120 }), false);
  assert.strictEqual(keyboard({ visibleHeight: 800 - 121 }), true);
});

test("the keyboard is not open when a height is not a finite number", function () {
  for (const bad of [NaN, Infinity, -Infinity, undefined, null, "400"]) {
    assert.strictEqual(
      keyboard({ visibleHeight: bad }),
      false,
      "visible " + bad,
    );
    assert.strictEqual(
      keyboard({ tallestHeight: bad }),
      false,
      "tallest " + bad,
    );
  }
});
