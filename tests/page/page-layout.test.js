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
  KEYBOARD_SETTLE_MS,
  sideBySideWidth,
  SESSIONS_WIDTH,
  SESSIONS_MIN_WIDTH,
  SESSIONS_MAX_WIDTH,
  readSessionsWidth,
  sessionsText,
  sessionsRoom,
  sessionsWidth,
  sessionsKey,
  sessionsValues,
  halves,
  readSplit,
  splitText,
  decisionsWidth,
  clampDecisions,
  dividerKey,
  separatorValues,
  wide,
  arrangement,
  readTerminalClosed,
  views,
  keyboardOpen,
  nextKeyboard,
  squeezed,
  SQUEEZED_HEIGHT,
  LOW_WITH_KEYBOARD_HEIGHT,
  lowWithKeyboard,
  SHORT_SCREEN_HEIGHT,
  shortScreen,
  controlParts,
  terminalPlace,
  terminalFrame,
  messageBoxHeight,
  pendingRow,
  stripWheel,
  belowEdge,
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
  handle: 9,
  sessions: 248,
};

/* What the sessions list and its handle take from the window in DESKTOP. */
const LIST = DESKTOP.sessions + DESKTOP.handle;

/* The measures the width for the side-by-side layout is worked out from. */
const NEEDED_MEASURES = Object.keys(DESKTOP).filter(
  (name) => name !== "column" && name !== "sessions",
);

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

test("the width for the side-by-side layout on the desktop measures is 1290 pixels", function () {
  assert.strictEqual(sideBySideWidth(DESKTOP), 1290);
});

test("the width for the side-by-side layout is 15 pixels less with overlay scrollbars", function () {
  assert.strictEqual(sideBySideWidth(measures({ scrollbar: 0 })), 1275);
});

test("a cell of 7.83 pixels with a 15 pixel scrollbar needs 1292 pixels", function () {
  assert.strictEqual(sideBySideWidth(measures({ cellWidth: 7.83 })), 1292);
});

test("the 80 columns of the terminal are rounded up when the cell makes them end on a half pixel or more", function () {
  // 80 * 7.8125 = 625 and 80 * 7.81 = 624.8, which round to 625
  assert.strictEqual(sideBySideWidth(measures({ cellWidth: 7.81 })), 1291);
  assert.strictEqual(sideBySideWidth(measures({ cellWidth: 7.8125 })), 1291);
});

test("the 80 columns of the terminal are rounded down when the cell makes them end below a half pixel", function () {
  // 80 * 7.804 = 624.32, which rounds to 624
  assert.strictEqual(sideBySideWidth(measures({ cellWidth: 7.804 })), 1290);
});

test("the width for the side-by-side layout is unknown when a measure is missing", function () {
  for (const name of NEEDED_MEASURES) {
    assert.strictEqual(sideBySideWidth(without(name)), null, name);
  }
  assert.strictEqual(sideBySideWidth(undefined), null);
  assert.strictEqual(sideBySideWidth(null), null);
});

test("the width for the side-by-side layout is unknown when a measure is not a finite number", function () {
  for (const name of NEEDED_MEASURES) {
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
  for (const name of NEEDED_MEASURES) {
    assert.strictEqual(sideBySideWidth(measures({ [name]: -1 })), null, name);
  }
});

test("the width for the side-by-side layout is unknown when the cell has no width", function () {
  assert.strictEqual(sideBySideWidth(measures({ cellWidth: 0 })), null);
  assert.strictEqual(sideBySideWidth(measures({ cellWidth: -7.8 })), null);
  assert.strictEqual(sideBySideWidth(measures({ cellWidth: NaN })), null);
  assert.strictEqual(sideBySideWidth(without("cellWidth")), null);
});

test("the width for the side-by-side layout depends neither on the width of the sessions list nor on the default width of the Decisions half", function () {
  for (const changes of [{ sessions: 184 }, { sessions: 360 }, { column: 900 }]) {
    assert.strictEqual(sideBySideWidth(measures(changes)), 1290);
  }
});

test("zero paddings, gap, borders, handle and scrollbar are valid measures", function () {
  const bare = {
    padLeft: 0,
    padRight: 0,
    gap: 0,
    handle: 0,
    frameBorders: 0,
    cellWidth: 8,
    scrollbar: 0,
  };
  assert.strictEqual(sideBySideWidth(bare), 184 + 400 + 640);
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
        184 -
        m.handle -
        400 -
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

const OVERLAY = measures({ scrollbar: 0 });

test("the halves share the window less the sessions list, its handle, the paddings and the gap, and leave the terminal 80 columns", function () {
  assert.deepStrictEqual(halves(OVERLAY, 1400 + LIST), {
    span: 1344,
    min: 400,
    max: 718,
    standard: 560,
  });
  assert.deepStrictEqual(halves(OVERLAY, 1280 + LIST), {
    span: 1224,
    min: 400,
    max: 598,
    standard: 560,
  });
});

/* The narrowest side-by-side window, with the only list that fits it. */
function narrowestHalves() {
  return halves(
    measures({ scrollbar: 0, sessions: 184 }),
    sideBySideWidth(OVERLAY),
  );
}

test("at the narrowest side-by-side window the Decisions half has 400 pixels and no other width", function () {
  const room = narrowestHalves();
  assert.deepStrictEqual(
    [room.min, room.max, room.standard],
    [400, 400, 400],
  );
});

test("the default width of the Decisions half is held within its limits", function () {
  const standard = (column, windowWidth) =>
    halves(measures({ scrollbar: 0, column }), windowWidth + LIST).standard;
  assert.strictEqual(standard(399, 1400), 400);
  assert.strictEqual(standard(400, 1400), 400);
  assert.strictEqual(standard(718, 1400), 718);
  assert.strictEqual(standard(719, 1400), 718);
});

test("a classic scrollbar takes its width from the halves", function () {
  assert.strictEqual(halves(DESKTOP, 1400 + LIST).span, 1344 - 15);
  assert.strictEqual(halves(DESKTOP, 1400 + LIST).max, 718 - 15);
});

test("the halves are unknown when a measure or the window width is", function () {
  assert.strictEqual(halves(undefined, 1400), null);
  for (const name of Object.keys(DESKTOP)) {
    assert.strictEqual(halves(without(name), 1400), null, name);
  }
  assert.strictEqual(halves(measures({ cellWidth: 0 }), 1400), null);
  for (const bad of [NaN, Infinity, undefined, null, "1400"]) {
    assert.strictEqual(halves(OVERLAY, bad), null, String(bad));
  }
});

test("a stored split is a plain decimal between 0 and 1", function () {
  assert.strictEqual(readSplit("0.3030"), 0.303);
  assert.strictEqual(readSplit(".5"), 0.5);
});

test("anything else stored is no split", function () {
  const texts = [
    null,
    undefined,
    "",
    "0",
    "1",
    "0.0",
    "1.5",
    "-0.3",
    "+0.3",
    "NaN",
    "3e-1",
    " 0.3",
    "0.3 ",
    "0.3\n",
    "0.3x",
    {},
    0.3,
  ];
  for (const text of texts) {
    assert.strictEqual(readSplit(text), null, JSON.stringify(text));
  }
});

test("without a split the Decisions half has its default width wherever that fits", function () {
  for (const windowWidth of [1280, 1400, 1920]) {
    assert.strictEqual(
      decisionsWidth(null, halves(OVERLAY, windowWidth + LIST)),
      560,
      String(windowWidth),
    );
  }
});

test("a split is the Decisions half's share of the width, held within the limits", function () {
  const room = halves(OVERLAY, 1400 + LIST);
  assert.strictEqual(decisionsWidth(0.5, room), 672);
  assert.strictEqual(decisionsWidth(0.303, room), 407);
  assert.strictEqual(decisionsWidth(0.1, room), 400);
  assert.strictEqual(decisionsWidth(0.9, room), 718);
});

test("at the narrowest side-by-side window any split gives 400 pixels", function () {
  const room = narrowestHalves();
  for (let split = 0.01; split < 1; split += 0.01) {
    assert.strictEqual(decisionsWidth(split, room), 400, String(split));
  }
});

test("a split gives its width again after a narrower window has held it back", function () {
  const large = halves(OVERLAY, 1920 + LIST);
  const split = readSplit(splitText(1000, large));
  assert.strictEqual(decisionsWidth(split, large), 1000);
  assert.strictEqual(decisionsWidth(split, halves(OVERLAY, 1280 + LIST)), 598);
  assert.strictEqual(decisionsWidth(split, halves(OVERLAY, 1920 + LIST)), 1000);
});

test("a split is stored with four digits", function () {
  assert.strictEqual(splitText(560, halves(OVERLAY, 1400 + LIST)), "0.4167");
  assert.strictEqual(splitText(672, halves(OVERLAY, 1400 + LIST)), "0.5000");
});

test("every width within the limits comes back from its stored split", function () {
  for (const windowWidth of [1242, 1400, 1920, 3840]) {
    const room = halves(OVERLAY, windowWidth + LIST);
    for (let width = room.min; width <= room.max; width++) {
      assert.strictEqual(
        decisionsWidth(readSplit(splitText(width, room)), room),
        width,
        windowWidth + " " + width,
      );
    }
  }
});

test("a width is rounded and held within the limits", function () {
  const room = halves(OVERLAY, 1400 + LIST);
  assert.strictEqual(clampDecisions(500.4, room), 500);
  assert.strictEqual(clampDecisions(500.5, room), 501);
  assert.strictEqual(clampDecisions(-20, room), 400);
  assert.strictEqual(clampDecisions(5000, room), 718);
});

function press(key, width, changes) {
  return dividerKey(
    Object.assign(
      {
        key: key,
        shiftKey: false,
        ctrlKey: false,
        altKey: false,
        metaKey: false,
      },
      changes,
    ),
    width,
    halves(OVERLAY, 1400 + LIST),
  );
}

test("the left and right arrows move the divider 16 pixels, and 80 with Shift", function () {
  const shift = { shiftKey: true };
  assert.deepStrictEqual(press("ArrowLeft", 560), { width: 544 });
  assert.deepStrictEqual(press("ArrowRight", 560), { width: 576 });
  assert.deepStrictEqual(press("ArrowLeft", 560, shift), { width: 480 });
  assert.deepStrictEqual(press("ArrowRight", 560, shift), { width: 640 });
});

test("an arrow stops the divider at its limits", function () {
  for (const shiftKey of [false, true]) {
    const held = { shiftKey: shiftKey };
    assert.deepStrictEqual(press("ArrowLeft", 405, held), { width: 400 });
    assert.deepStrictEqual(press("ArrowLeft", 400, held), { width: 400 });
    assert.deepStrictEqual(press("ArrowRight", 710, held), { width: 718 });
    assert.deepStrictEqual(press("ArrowRight", 718, held), { width: 718 });
  }
});

test("Home and End move the divider to its limits and Enter resets it, with or without Shift", function () {
  for (const shiftKey of [false, true]) {
    const held = { shiftKey: shiftKey };
    assert.deepStrictEqual(press("Home", 560, held), { width: 400 });
    assert.deepStrictEqual(press("End", 560, held), { width: 718 });
    assert.deepStrictEqual(press("Enter", 560, held), { reset: true });
  }
});

test("the divider takes no other key, and none with Ctrl, Alt or Meta held", function () {
  for (const key of ["ArrowUp", "ArrowDown", "Tab", "Escape", " ", "a"]) {
    assert.strictEqual(press(key, 560), null, key);
  }
  for (const key of ["ArrowLeft", "ArrowRight", "Home", "End", "Enter"]) {
    for (const modifier of ["ctrlKey", "altKey", "metaKey"]) {
      assert.strictEqual(
        press(key, 560, { [modifier]: true }),
        null,
        modifier + " " + key,
      );
    }
  }
});

test("the divider's values are percentages of the width the halves share", function () {
  const room = halves(OVERLAY, 1400 + LIST);
  assert.deepStrictEqual(separatorValues(560, room, 97), {
    now: 42,
    min: 30,
    max: 53,
    text: "Decisions 42%, terminal 97 columns",
  });
  assert.deepStrictEqual(separatorValues(560, room, null), {
    now: 42,
    min: 30,
    max: 53,
    text: "Decisions 42%",
  });
});

/* The page's measures at a desk whose layout needs 1246 pixels. */
const DESK = {
  padLeft: 0,
  padRight: 0,
  column: 520,
  gap: 9,
  frameBorders: 2,
  cellWidth: 8.025,
  scrollbar: 0,
  handle: 9,
  sessions: 248,
};

test("a window of 1440 pixels with a list of 248 and a Decisions half of 520 leaves the terminal 654", function () {
  const room = halves(DESK, 1440);
  assert.strictEqual(room.standard, 520);
  assert.strictEqual(room.span - room.standard, 654);
});

test("the sessions list is 248 pixels by default, between 184 and 360", function () {
  assert.strictEqual(SESSIONS_WIDTH, 248);
  assert.strictEqual(SESSIONS_MIN_WIDTH, 184);
  assert.strictEqual(SESSIONS_MAX_WIDTH, 360);
});

test("a stored width of the sessions list is a whole number, within the limits or not", function () {
  assert.strictEqual(readSessionsWidth("248"), 248);
  assert.strictEqual(readSessionsWidth("20"), 20);
  assert.strictEqual(readSessionsWidth("5000"), 5000);
  assert.strictEqual(readSessionsWidth(sessionsText(300)), 300);
  assert.strictEqual(sessionsText(300.4), "300");
});

test("anything else stored is no width of the sessions list", function () {
  for (const text of [
    null,
    undefined,
    "",
    "248.5",
    "-248",
    "+248",
    "2e2",
    " 248",
    "248 ",
    "248\n",
    "248px",
    "NaN",
    "9".repeat(400),
    {},
    248,
  ]) {
    assert.strictEqual(readSessionsWidth(text), null, JSON.stringify(text));
  }
});

test("side by side, the sessions list leaves the Decisions half 400 pixels and the terminal 80 columns", function () {
  assert.strictEqual(sideBySideWidth(DESK), 1246);
  const cases = [
    [1246, 184, 184],
    [1247, 185, 185],
    [1309, 247, 247],
    [1310, 248, 248],
    [1311, 249, 248],
    [1421, 359, 248],
    [1422, 360, 248],
    [1423, 360, 248],
    [1440, 360, 248],
    [1680, 360, 248],
    [1920, 360, 248],
  ];
  for (const [windowWidth, max, standard] of cases) {
    const room = sessionsRoom(DESK, windowWidth);
    assert.deepStrictEqual(room, { min: 184, max, standard }, `${windowWidth}`);
    for (const sessions of [room.min, room.standard, room.max]) {
      const both = halves(Object.assign({}, DESK, { sessions }), windowWidth);
      assert.ok(both.max >= both.min, `${windowWidth} with ${sessions}`);
    }
  }
});

test("below the side-by-side width, the sessions list leaves the one view 400 pixels", function () {
  const cases = [
    [1245, 360, 248],
    [769, 360, 248],
    [768, 359, 248],
    [701, 292, 248],
    [657, 248, 248],
    [656, 247, 247],
    [594, 185, 185],
    [593, 184, 184],
    [500, 184, 184],
  ];
  for (const [windowWidth, max, standard] of cases) {
    assert.deepStrictEqual(
      sessionsRoom(DESK, windowWidth),
      { min: 184, max, standard },
      `${windowWidth}`,
    );
  }
});

test("the paddings and a scrollbar take their width from the sessions list", function () {
  const edges = { padLeft: 10, padRight: 6, scrollbar: 15 };
  assert.strictEqual(
    sessionsRoom(Object.assign({}, DESK, edges), 701).max,
    292 - 31,
  );
});

test("the room of the sessions list is whole pixels", function () {
  assert.strictEqual(
    sessionsRoom(Object.assign({}, DESK, { padLeft: 0.5 }), 701).max,
    291,
  );
});

test("the room of the sessions list needs neither its own width nor the measures of the terminal", function () {
  const own = Object.assign({}, DESK);
  delete own.sessions;
  assert.strictEqual(sessionsRoom(own, 1310).max, 248);
  delete own.cellWidth;
  assert.strictEqual(sessionsRoom(own, 1310).max, 360);
});

test("the room of the sessions list is unknown when the window width or a measure around it is", function () {
  assert.strictEqual(sessionsRoom(undefined, 1440), null);
  assert.strictEqual(sessionsRoom(DESK, NaN), null);
  for (const name of ["padLeft", "padRight", "scrollbar", "handle"]) {
    assert.strictEqual(
      sessionsRoom(Object.assign({}, DESK, { [name]: undefined }), 1440),
      null,
      name,
    );
  }
});

test("a stored width of the sessions list is held within the limits, and shown again in a window with room for it", function () {
  const room = sessionsRoom(DESK, 1440);
  assert.strictEqual(sessionsWidth(null, room), 248);
  assert.strictEqual(sessionsWidth(183, room), 184);
  assert.strictEqual(sessionsWidth(184, room), 184);
  assert.strictEqual(sessionsWidth(360, room), 360);
  assert.strictEqual(sessionsWidth(361, room), 360);
  const stored = readSessionsWidth(sessionsText(340));
  assert.strictEqual(sessionsWidth(stored, sessionsRoom(DESK, 1280)), 218);
  assert.strictEqual(sessionsWidth(stored, sessionsRoom(DESK, 1680)), 340);
});

test("the keys of the sessions list's divider move it by 16 or 80 pixels, to its limits and back to the default", function () {
  const room = sessionsRoom(DESK, 1440);
  const key = (name, width, changes) =>
    sessionsKey(Object.assign({ key: name }, changes), width, room);
  const shift = { shiftKey: true };
  assert.deepStrictEqual(key("ArrowLeft", 248), { width: 232 });
  assert.deepStrictEqual(key("ArrowRight", 248), { width: 264 });
  assert.deepStrictEqual(key("ArrowLeft", 280, shift), { width: 200 });
  assert.deepStrictEqual(key("ArrowRight", 248, shift), { width: 328 });
  assert.deepStrictEqual(key("ArrowLeft", 190), { width: 184 });
  assert.deepStrictEqual(key("ArrowRight", 350), { width: 360 });
  assert.deepStrictEqual(key("Home", 248), { width: 184 });
  assert.deepStrictEqual(key("End", 248), { width: 360 });
  assert.deepStrictEqual(key("Enter", 300), { reset: true });
  assert.strictEqual(key("ArrowUp", 248), null);
  for (const modifier of ["ctrlKey", "altKey", "metaKey"]) {
    for (const name of ["ArrowLeft", "ArrowRight", "Home", "End", "Enter"]) {
      assert.strictEqual(key(name, 248, { [modifier]: true }), null, modifier);
    }
  }
});

test("the values of the sessions list's divider are pixels", function () {
  assert.deepStrictEqual(sessionsValues(248, sessionsRoom(DESK, 1440)), {
    now: 248,
    min: 184,
    max: 360,
    text: "Sessions list 248 pixels",
  });
});

test("with a fine pointer the page is a desk from the width needed, narrow above 700 pixels and a phone up to there", function () {
  const cases = [
    [1920, "desk"],
    [1440, "desk"],
    [1246, "desk"],
    [1245, "narrow"],
    [701, "narrow"],
    [700, "phone"],
    [375, "phone"],
  ];
  for (const [windowWidth, expected] of cases) {
    assert.strictEqual(
      arrangement({ finePointer: true, windowWidth, needed: 1246 }),
      expected,
      `${windowWidth}`,
    );
  }
});

test("with a coarse pointer the page is a phone at every width", function () {
  for (const windowWidth of [375, 700, 701, 1246, 1920]) {
    assert.strictEqual(
      arrangement({ finePointer: false, windowWidth, needed: 1246 }),
      "phone",
      `${windowWidth}`,
    );
  }
});

test("the page is narrow in a large window while the width needed is unknown", function () {
  assert.strictEqual(
    arrangement({ finePointer: true, windowWidth: 1920, needed: null }),
    "narrow",
  );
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

test("side by side every session is shown in both views whatever view is selected", function () {
  for (const state of ["live", "ended", "unlinked"]) {
    for (const view of ["decisions", "control"]) {
      assert.deepStrictEqual(
        views({ wide: true, state, view, terminalClosed: false }),
        { decisions: true, control: true, rail: false, switcher: false },
        state + " " + view,
      );
    }
  }
});

test("side by side a closed Control view leaves the Decisions view and the rail, for every session", function () {
  for (const state of ["live", "ended", "unlinked"]) {
    for (const view of ["decisions", "control"]) {
      assert.deepStrictEqual(
        views({ wide: true, state, view, terminalClosed: true }),
        { decisions: true, control: false, rail: true, switcher: false },
        state + " " + view,
      );
    }
  }
});

test("a closed Control view has no effect with one view at a time or on a starting session", function () {
  for (const input of [
    { wide: false, view: "control" },
    { wide: false, view: "decisions" },
    { wide: false, starting: true },
    { wide: true, starting: true },
  ]) {
    assert.deepStrictEqual(
      views(Object.assign({ terminalClosed: true }, input)),
      views(Object.assign({ terminalClosed: false }, input)),
      JSON.stringify(input),
    );
  }
});

test("only the stored text \"closed\" closes the Control view", function () {
  assert.strictEqual(readTerminalClosed("closed"), true);
  for (const text of [null, undefined, "", "open", "Closed", "closed ", true]) {
    assert.strictEqual(readTerminalClosed(text), false, String(text));
  }
});

test("a narrow window shows the Control view with the switch when the Control view is selected", function () {
  for (const state of ["live", "ended", "unlinked"]) {
    assert.deepStrictEqual(
      views({ wide: false, state: state, view: "control" }),
      { decisions: false, control: true, rail: false, switcher: true },
      state,
    );
  }
});

test("a narrow window shows the Decisions view with the switch when the Decisions view is selected", function () {
  for (const state of ["live", "ended", "unlinked"]) {
    assert.deepStrictEqual(
      views({ wide: false, state: state, view: "decisions" }),
      { decisions: true, control: false, rail: false, switcher: true },
      state,
    );
  }
});

test("a starting session has the Control view alone, with no switcher, at every width", function () {
  for (const wideWindow of [false, true]) {
    for (const view of ["decisions", "control"]) {
      for (const state of ["live", "ended", "unlinked"]) {
        assert.deepStrictEqual(
          views({ wide: wideWindow, state: state, view: view, starting: true }),
          { decisions: false, control: true, rail: false, switcher: false },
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
      },
      changes,
    ),
  );
}

const FINE_PARTS = {
  tabs: true,
  header: "full",
  bar: false,
  frame: true,
  keyRow: false,
  messageBox: true,
  messageGrows: "focus-or-text",
  start: "tabs",
  form: "over",
};

test("with a fine pointer side by side, the header stays full and the message box shows in either view", function () {
  for (const view of ["control", "decisions"]) {
    for (const open of [false, true]) {
      assert.deepStrictEqual(
        parts({
          wide: true,
          view: view,
          terminal: true,
          keyboardOpen: open,
        }),
        FINE_PARTS,
        view + " " + open,
      );
    }
  }
});

test("with a fine pointer below the side-by-side width, the Control view has a one-line header and a message box", function () {
  assert.deepStrictEqual(parts({ view: "control", terminal: true }), {
    tabs: true,
    header: "line",
    bar: false,
    frame: true,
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
    frame: true,
    keyRow: false,
    messageBox: false,
    messageGrows: "focus-or-text",
    start: "bar",
    form: "block",
  });
});

test("with a fine pointer, an open keyboard changes nothing", function () {
  for (const view of ["control", "decisions"]) {
    assert.deepStrictEqual(
      parts({
        view: view,
        terminal: view === "control",
        keyboardOpen: true,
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
        frame: true,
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
        frame: true,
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

test("without a fine pointer, an open keyboard that leaves room changes nothing in the Control view", function () {
  for (const wideWindow of [false, true]) {
    for (const messageFocused of [false, true]) {
      const settings = { finePointer: false, wide: wideWindow, messageFocused };
      assert.deepStrictEqual(
        parts(Object.assign({ keyboardOpen: true, low: false }, settings)),
        parts(settings),
        JSON.stringify(settings),
      );
    }
  }
});

test("an open keyboard that leaves little drops the bar, and the key row too while the message box has the focus", function () {
  const settings = { finePointer: false, keyboardOpen: true, low: true };
  const closed = parts({ finePointer: false });
  assert.deepStrictEqual(
    parts(Object.assign({ messageFocused: false }, settings)),
    Object.assign({}, closed, { bar: false }),
  );
  assert.deepStrictEqual(
    parts(Object.assign({ messageFocused: true }, settings)),
    Object.assign({}, closed, { bar: false, keyRow: false }),
  );
});

test("everything is back as soon as the keyboard closes", function () {
  assert.deepStrictEqual(
    parts({
      finePointer: false,
      keyboardOpen: false,
      low: true,
      squeezed: true,
      messageFocused: true,
    }),
    parts({ finePointer: false }),
  );
});

test("the view is low only with the keyboard open and less than 220 pixels visible", function () {
  assert.strictEqual(LOW_WITH_KEYBOARD_HEIGHT, 220);
  const low = (visibleHeight, open) =>
    lowWithKeyboard({ visibleHeight, keyboardOpen: open });
  assert.strictEqual(low(219, true), true);
  assert.strictEqual(low(220, true), false);
  assert.strictEqual(low(219, false), false);
  assert.strictEqual(low(undefined, true), false);
});

test("a screen is short up to 480 pixels, and never because of the keyboard", function () {
  assert.strictEqual(SHORT_SCREEN_HEIGHT, 480);
  const short = (visibleHeight, open) =>
    shortScreen({ visibleHeight, keyboardOpen: open });
  assert.strictEqual(short(479, false), true);
  assert.strictEqual(short(480, false), true);
  assert.strictEqual(short(481, false), false);
  assert.strictEqual(short(480, true), false);
  assert.strictEqual(short(undefined, false), false);
});

/* Page areas of phones, each with the height an open on-screen keyboard leaves visible, or null for
   a phone with keys of its own, and what then shows while the message box and while the terminal has
   the focus. */
const ALL = ["bar", "frame", "keyRow", "messageBox"];
const PHONE_AREAS = [
  { area: [375, 553], short: false, left: 553 - 304, message: ALL, terminal: ALL },
  { area: [667, 331], short: true, left: 331 - 244, message: ["messageBox"], terminal: ["frame"] },
  { area: [375, 667], short: false, left: 667 - 304, message: ALL, terminal: ALL },
  {
    area: [667, 375],
    short: true,
    left: 375 - 244,
    message: ["frame", "messageBox"],
    terminal: ["frame", "keyRow", "messageBox"],
  },
  { area: [412, 340], short: true, left: null },
  { area: [360, 296], short: true, left: null },
  { area: [390, 844], short: false, left: 844 - 336, message: ALL, terminal: ALL },
  {
    area: [844, 390],
    short: true,
    left: 390 - 210,
    message: ["frame", "messageBox"],
    terminal: ["frame", "keyRow", "messageBox"],
  },
  { area: [375, 495], short: false, left: 273, message: ALL, terminal: ALL },
  { area: [667, 311], short: true, left: 37, message: ["messageBox"], terminal: ["frame"] },
];

for (const { area, short, left, message, terminal } of PHONE_AREAS) {
  const [width, height] = area;
  const shown = function (visibleHeight, textFocused, messageFocused) {
    const open = keyboardOpen({
      finePointer: false,
      textFocused,
      visibleHeight,
      tallestHeight: height,
    });
    const measured = { visibleHeight, keyboardOpen: open };
    const result = parts({
      finePointer: false,
      keyboardOpen: open,
      squeezed: squeezed(measured),
      low: lowWithKeyboard(measured),
      messageFocused,
    });
    return {
      short: shortScreen(measured),
      parts: ALL.filter((name) => result[name]),
    };
  };

  test(`a phone area of ${width}x${height} shows every part without an on-screen keyboard`, function () {
    for (const [textFocused, messageFocused] of [
      [false, false],
      [true, false],
      [true, true],
    ]) {
      assert.deepStrictEqual(shown(height, textFocused, messageFocused), {
        short,
        parts: ALL,
      });
    }
  });

  if (left === null) continue;

  test(`a phone area of ${width}x${height} shows what fits in the ${left} pixels above the keyboard`, function () {
    assert.deepStrictEqual(shown(left, true, true), {
      short: false,
      parts: message,
    });
    assert.deepStrictEqual(shown(left, true, false), {
      short: false,
      parts: terminal,
    });
  });
}

test("the message box shows for a live session in the Control view, and in the Decisions view side by side with a fine pointer, whatever the keyboard does, and never for a starting session", function () {
  for (const finePointer of [false, true]) {
    for (const wideWindow of [false, true]) {
      for (const view of ["control", "decisions"]) {
        for (const keyboardOpen of [false, true]) {
          for (const starting of [false, true]) {
            const settings = {
              finePointer: finePointer,
              wide: wideWindow,
              view: view,
              keyboardOpen: keyboardOpen,
              starting: starting,
            };
            assert.strictEqual(
              parts(settings).messageBox,
              !starting && (view === "control" || (finePointer && wideWindow)),
              JSON.stringify(settings),
            );
          }
        }
      }
    }
  }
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
        for (const view of ["control", "decisions"]) {
          const settings = Object.assign({}, pointer, {
            terminal: terminal,
            keyboardOpen: keyboardOpen,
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
});

test("a starting session at a desk has the tab strip, the full header side by side and a one-line header below, no key row, and no message box", function () {
  assert.deepStrictEqual(parts({ wide: true, terminal: true, starting: true }), {
    tabs: true,
    header: "full",
    bar: false,
    frame: true,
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
    frame: true,
    keyRow: false,
    messageBox: false,
    messageGrows: "focus-or-text",
    start: "tabs",
    form: "over",
  });
});

test("a starting session on a phone has the tab strip, the bar and the key row while the keyboard is closed, no tab strip while it is open, and no bar either where that leaves little", function () {
  assert.deepStrictEqual(parts({ finePointer: false, starting: true }), {
    tabs: true,
    header: "none",
    bar: true,
    frame: true,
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
      bar: true,
      frame: true,
      keyRow: true,
      messageBox: false,
      messageGrows: "focus",
      start: "none",
      form: "none",
    },
  );
  assert.deepStrictEqual(
    parts({ finePointer: false, keyboardOpen: true, low: true, starting: true }),
    {
      tabs: false,
      header: "none",
      bar: false,
      frame: true,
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

const UPRIGHT = { width: 390, closed: 844, open: 544 };
const SIDEWAYS = { width: 844, closed: 390, open: 180 };

function settled(width, visibleHeight, changes) {
  return Object.assign(
    {
      finePointer: false,
      textFocused: true,
      width,
      visibleHeight,
      settled: true,
    },
    changes,
  );
}

function moving(width, visibleHeight, changes) {
  return settled(
    width,
    visibleHeight,
    Object.assign({ settled: false }, changes),
  );
}

const UNFOCUSED = { textFocused: false };

/* Feeds [input, expected open] steps to nextKeyboard() and returns the last state. */
function follow(state, steps) {
  steps.forEach(function ([input, open], index) {
    state = nextKeyboard(state, input);
    assert.strictEqual(
      state.open,
      open,
      `step ${index + 1}: ${JSON.stringify(input)}`,
    );
  });
  return state;
}

function closedAt(side) {
  return follow(null, [[settled(side.width, side.closed, UNFOCUSED), false]]);
}

function openAt(side, state) {
  return follow(state || closedAt(side), [
    [settled(side.width, side.closed), false],
    [moving(side.width, side.open), true],
    [settled(side.width, side.open), true],
  ]);
}

/* A state with the closed height of both orientations known and the keyboard open at `side`. */
function openWithBothKnown(side) {
  const other = side === UPRIGHT ? SIDEWAYS : UPRIGHT;
  return openAt(side, closedAt(other));
}

/* The steps of a turn with the keyboard open at both ends. */
function openTurn(from, to, first) {
  const passing =
    first === "width"
      ? moving(to.width, from.open)
      : moving(from.width, to.open);
  return [
    [passing, true],
    [moving(to.width, to.open), true],
    [settled(to.width, to.open), true],
  ];
}

const TURNS = [
  [UPRIGHT, SIDEWAYS, "width"],
  [UPRIGHT, SIDEWAYS, "height"],
  [SIDEWAYS, UPRIGHT, "width"],
  [SIDEWAYS, UPRIGHT, "height"],
];

test("the keyboard's settling is shorter than the wait before the session is resized", function () {
  const follower = new TerminalSize.Follower({});
  assert.strictEqual(KEYBOARD_SETTLE_MS, 150);
  assert.ok(KEYBOARD_SETTLE_MS < follower.settleMs);
});

test("the keyboard counts as open at once, and as closed by height only when settled", function () {
  const { width, closed, open } = UPRIGHT;
  follow(null, [
    [settled(width, closed, UNFOCUSED), false],
    [settled(width, closed), false],
    [moving(width, 700), true],
    [moving(width, open), true],
    [settled(width, open), true],
    [moving(width, 700), true],
    [moving(width, closed), true],
    [settled(width, closed), false],
  ]);
});

test("the keyboard counts as closed at once when no text field has the focus", function () {
  const { width, closed, open } = UPRIGHT;
  const state = follow(openAt(UPRIGHT), [
    [moving(width, open, UNFOCUSED), false],
  ]);
  assert.strictEqual(state.settledOpen, false);
  follow(openAt(UPRIGHT), [
    [settled(width, open, UNFOCUSED), false],
    [moving(width, closed, UNFOCUSED), false],
    [settled(width, closed, UNFOCUSED), false],
  ]);
});

test("the browser's own bar showing and hiding does not count as the keyboard", function () {
  const { width, closed } = UPRIGHT;
  const state = follow(null, [
    [settled(width, closed - 56), false],
    [moving(width, closed), false],
    [settled(width, closed), false],
    [moving(width, closed - 56), false],
    [settled(width, closed - 56), false],
  ]);
  assert.deepStrictEqual(state.tallest, { [width]: closed });
});

test("a field focused before any settled height does not count as an open keyboard", function () {
  const { width, open } = UPRIGHT;
  follow(null, [
    [moving(width, open), false],
    [settled(width, open), false],
  ]);
});

test("the keyboard stays open through a turn to a width not seen before", function () {
  for (const [from, to, first] of TURNS) {
    const state = follow(openAt(from), openTurn(from, to, first));
    assert.deepStrictEqual(state, {
      open: true,
      settledOpen: true,
      width: to.width,
      tallest: { [from.width]: from.closed },
      lowest: { [to.width]: to.open },
    });
  }
});

test("the keyboard stays open through a turn to a width seen before", function () {
  for (const [from, to, first] of TURNS) {
    const state = follow(openWithBothKnown(from), openTurn(from, to, first));
    assert.deepStrictEqual(state.tallest, {
      [from.width]: from.closed,
      [to.width]: to.closed,
    });
    assert.deepStrictEqual(state.lowest, {});
  }
});

test("the keyboard stays open when the phone is turned there and back twice", function () {
  for (const [from, to, first] of TURNS) {
    follow(openAt(from), [
      ...openTurn(from, to, first),
      ...openTurn(to, from, first),
      ...openTurn(from, to, first),
      ...openTurn(to, from, first),
    ]);
  }
});

test("a keyboard dismissed after a turn with the focus kept counts as closed once settled", function () {
  for (const start of [openAt, openWithBothKnown]) {
    for (const [from, to, first] of TURNS) {
      const state = follow(start(from), [
        ...openTurn(from, to, first),
        [moving(to.width, to.closed), true],
        [settled(to.width, to.closed), false],
        [moving(to.width, to.open), true],
        [settled(to.width, to.open), true],
      ]);
      assert.strictEqual(state.tallest[to.width], to.closed);
      assert.deepStrictEqual(state.lowest, {});
    }
  }
});

test("a keyboard closed during a turn to a width seen before counts as closed once settled", function () {
  for (const [from, to] of TURNS) {
    follow(openWithBothKnown(from), [
      [moving(to.width, from.open), true],
      [moving(to.width, to.closed), true],
      [settled(to.width, to.closed), false],
    ]);
  }
});

test("a keyboard closed during a turn to a width not seen before counts as closed after it was opened and closed again", function () {
  for (const [from, to] of TURNS) {
    follow(openAt(from), [
      [moving(to.width, from.open), true],
      [moving(to.width, to.closed), true],
      [settled(to.width, to.closed), true],
      [moving(to.width, to.open), true],
      [settled(to.width, to.open), true],
      [moving(to.width, to.closed), true],
      [settled(to.width, to.closed), false],
    ]);
  }
});

test("a turn with the keyboard closed and a field focused never opens it when the width arrives first", function () {
  for (const [from, to] of TURNS) {
    follow(closedAt(from), [
      [settled(from.width, from.closed), false],
      [moving(to.width, from.closed), false],
      [moving(to.width, to.closed), false],
      [settled(to.width, to.closed), false],
    ]);
  }
});

test("a turn sideways with the keyboard closed and a field focused counts as open only while the height has arrived without the width", function () {
  follow(closedAt(UPRIGHT), [
    [settled(UPRIGHT.width, UPRIGHT.closed), false],
    [moving(UPRIGHT.width, SIDEWAYS.closed), true],
    [moving(SIDEWAYS.width, SIDEWAYS.closed), false],
    [settled(SIDEWAYS.width, SIDEWAYS.closed), false],
    [moving(SIDEWAYS.width, UPRIGHT.closed), false],
    [moving(UPRIGHT.width, UPRIGHT.closed), false],
    [settled(UPRIGHT.width, UPRIGHT.closed), false],
  ]);
});

test("the focus leaving in the middle of a turn closes the keyboard for good", function () {
  for (const [from, to] of TURNS) {
    const state = follow(openAt(from), [
      [moving(to.width, from.open), true],
      [moving(to.width, from.open, UNFOCUSED), false],
      [moving(to.width, to.closed), false],
      [settled(to.width, to.closed), false],
    ]);
    assert.strictEqual(state.tallest[to.width], to.closed);
  }
});

test("the keyboard counts as open again when the focus comes back before it has slid away", function () {
  for (const [from, to, first] of TURNS) {
    const turned = follow(openAt(from), openTurn(from, to, first));
    for (const step of [moving, settled]) {
      const state = follow(turned, [
        [step(to.width, to.open, UNFOCUSED), false],
        [settled(to.width, to.open + 120, UNFOCUSED), false],
        [step(to.width, to.open), true],
      ]);
      assert.deepStrictEqual(state.lowest, { [to.width]: to.open });
      assert.strictEqual(to.width in state.tallest, false);
    }
  }
});

test("without the focus, a height far above the lowest one is recorded as that of a closed keyboard", function () {
  const { width, open } = SIDEWAYS;
  const turned = follow(
    openAt(UPRIGHT),
    openTurn(UPRIGHT, SIDEWAYS, "width"),
  );
  const state = follow(turned, [
    [settled(width, open + 121, UNFOCUSED), false],
  ]);
  assert.strictEqual(state.tallest[width], open + 121);
  assert.deepStrictEqual(state.lowest, {});
});

test("the lowest height at a width follows the keyboard growing", function () {
  const { width, open } = SIDEWAYS;
  const turned = follow(
    openAt(UPRIGHT),
    openTurn(UPRIGHT, SIDEWAYS, "width"),
  );
  const state = follow(turned, [
    [settled(width, open - 40), true],
    [settled(width, open), true],
  ]);
  assert.deepStrictEqual(state.lowest, { [width]: open - 40 });
});

test("with a fine pointer the keyboard is closed and no height is recorded", function () {
  const fine = { finePointer: true };
  const { width, closed, open } = UPRIGHT;
  const state = follow(null, [
    [settled(width, closed, fine), false],
    [moving(width, open, fine), false],
    [settled(width, open, fine), false],
  ]);
  assert.deepStrictEqual(state.tallest, {});
  assert.deepStrictEqual(state.lowest, {});
  const before = openAt(UPRIGHT);
  for (const step of [moving, settled]) {
    const after = follow(before, [[step(width, 900, fine), false]]);
    assert.strictEqual(after.settledOpen, false);
    assert.deepStrictEqual(after.tallest, before.tallest);
  }
});

test("a width or height that is not a finite number leaves the recorded heights alone", function () {
  const turned = follow(
    openAt(UPRIGHT),
    openTurn(UPRIGHT, SIDEWAYS, "width"),
  );
  for (const bad of [NaN, Infinity, undefined, null, "400"]) {
    for (const focus of [{}, UNFOCUSED]) {
      for (const input of [
        settled(SIDEWAYS.width, bad, focus),
        settled(UPRIGHT.width, bad, focus),
        settled(bad, SIDEWAYS.closed, focus),
      ]) {
        const state = nextKeyboard(turned, input);
        assert.deepStrictEqual(state.tallest, turned.tallest);
        assert.deepStrictEqual(state.lowest, turned.lowest);
      }
    }
  }
});

test("the state passed for the next keyboard state is not changed", function () {
  function freeze(state) {
    Object.freeze(state.tallest);
    Object.freeze(state.lowest);
    return Object.freeze(state);
  }
  let state = null;
  for (const input of [
    settled(UPRIGHT.width, UPRIGHT.closed - 56),
    settled(UPRIGHT.width, UPRIGHT.closed),
    settled(UPRIGHT.width, UPRIGHT.open),
    moving(SIDEWAYS.width, SIDEWAYS.open),
    settled(SIDEWAYS.width, SIDEWAYS.open),
    settled(SIDEWAYS.width, SIDEWAYS.open - 40),
    settled(SIDEWAYS.width, SIDEWAYS.closed),
    moving(SIDEWAYS.width, SIDEWAYS.closed, UNFOCUSED),
  ]) {
    const before = JSON.stringify(state);
    const next = nextKeyboard(state, input);
    assert.strictEqual(JSON.stringify(state), before);
    state = freeze(next);
  }
});

test("a frame with room for the whole terminal is as high as the terminal and does not move it", function () {
  for (const cursorBottom of [18, 180, 360]) {
    assert.deepStrictEqual(
      terminalFrame({ room: 400, drawn: 360, cursorBottom }),
      { height: 360, shift: 0 },
    );
  }
  assert.deepStrictEqual(
    terminalFrame({ room: 360, drawn: 360, cursorBottom: 360 }),
    { height: 360, shift: 0 },
  );
  assert.deepStrictEqual(
    terminalFrame({ room: 400, drawn: 359.2, cursorBottom: 359.2 }),
    { height: 360, shift: 0 },
  );
});

test("a frame lower than the terminal ends at the cursor's row, but not above the terminal's top", function () {
  const frame = function (cursorBottom) {
    return terminalFrame({ room: 100, drawn: 360, cursorBottom });
  };
  assert.deepStrictEqual(frame(360), { height: 100, shift: 260 });
  assert.deepStrictEqual(frame(180), { height: 100, shift: 80 });
  assert.deepStrictEqual(frame(18), { height: 100, shift: 0 });
});

test("a frame never moves the terminal's lower end above its own", function () {
  assert.deepStrictEqual(
    terminalFrame({ room: 100, drawn: 360, cursorBottom: 361 }),
    { height: 100, shift: 260 },
  );
});

test("a frame lower than one row shows the lower part of the cursor's row", function () {
  assert.deepStrictEqual(
    terminalFrame({ room: 8, drawn: 90, cursorBottom: 54 }),
    { height: 8, shift: 46 },
  );
  assert.deepStrictEqual(
    terminalFrame({ room: 8, drawn: 90, cursorBottom: 18 }),
    { height: 8, shift: 10 },
  );
});

test("a frame without room has no height", function () {
  assert.deepStrictEqual(
    terminalFrame({ room: 0, drawn: 90, cursorBottom: 90 }),
    { height: 0, shift: 90 },
  );
});

function messageBox(changes) {
  return messageBoxHeight(
    Object.assign(
      { wanted: 40, line: 40, taken: 44, room: 300, rows: 90 },
      changes,
    ),
  );
}

test("the message box is as high as its text while five terminal rows still fit", function () {
  assert.strictEqual(messageBox({}), 40);
  assert.strictEqual(messageBox({ wanted: 85 }), 85);
  assert.strictEqual(messageBox({ wanted: 152 }), 152);
});

test("the message box stops growing where it would leave less than five terminal rows", function () {
  assert.strictEqual(messageBox({ wanted: 152, room: 150 }), 104);
  assert.strictEqual(messageBox({ wanted: 104, room: 150 }), 104);
});

test("the message box is one line where five terminal rows do not fit", function () {
  assert.strictEqual(messageBox({ wanted: 152, room: 86 }), 40);
  assert.strictEqual(messageBox({ wanted: 152, room: 8 }), 40);
  assert.strictEqual(messageBox({ wanted: 152, room: 0 }), 40);
});

test("the message box gets the same height whatever height it had when it was measured", function () {
  for (const wanted of [40, 85, 152]) {
    const fromOneLine = messageBox({ wanted, taken: 44, room: 150 });
    const fromGrown = messageBox({ wanted, taken: 104, room: 90 });
    assert.strictEqual(fromGrown, fromOneLine, "wanted " + wanted);
  }
});

/* The compact Control view's measures at scale 1, in CSS pixels. */
const PHONE = {
  cell: { width: 7.8, height: 18 },
  width: 844,
  bar: 48,
  inputs: 106,
  frameEdges: 6,
};

test("the terminal's frame and the inputs under it end inside the visible viewport of a phone", function () {
  const views = [
    { visible: 120, bar: false },
    { visible: 170, bar: true },
    { visible: 175, bar: false },
    { visible: 180, bar: false },
    { visible: 288, bar: false },
    { visible: 390, bar: true },
    { visible: 544, bar: false },
    { visible: 844, bar: true },
  ];
  for (const inset of [
    { top: 0, bottom: 0 },
    { top: 47, bottom: 34 },
  ]) {
    for (const view of views) {
      const viewportHeight = view.visible + inset.top + inset.bottom;
      const frameTop = inset.top + (view.bar ? PHONE.bar : 0);
      const below = PHONE.inputs + inset.bottom;
      const room = TerminalSize.room({
        width: PHONE.width,
        viewportTop: 0,
        viewportHeight,
        frameTop,
        below,
        frameBorders: 2,
        framePadding: PHONE.frameEdges - 2,
      });
      const drawn =
        TerminalSize.fit(room, PHONE.cell).rows * PHONE.cell.height;
      const frame = terminalFrame({
        room: room.height,
        drawn,
        cursorBottom: drawn,
      });
      const end = frameTop + frame.height + PHONE.frameEdges + below;
      const name = `${view.visible} visible, insets ${inset.top} and ${inset.bottom}`;
      assert.ok(frame.height > 0, `${name}: no terminal shows`);
      assert.ok(end <= viewportHeight, `${name}: the inputs end at ${end}`);
    }
  }
});

function row(previous, changes) {
  return pendingRow(
    previous,
    Object.assign(
      {
        images: 1,
        held: false,
        compact: true,
        width: 390,
        height: 844,
        above: 54,
        inputs: 106,
        row: 66,
      },
      changes,
    ),
  );
}

test("no row of pending images is shown without one", function () {
  assert.strictEqual(row(null, { images: 0 }).place, "none");
  assert.strictEqual(row(row(null, {}), { images: 0 }).place, "none");
});

test("the row of pending images takes room while the compact view holds it", function () {
  assert.strictEqual(row(null, {}).place, "room");
  assert.strictEqual(row(null, { height: 226 }).place, "room");
  assert.strictEqual(row(null, { height: 225 }).place, "over");
});

test("the row of pending images takes room outside the compact view, whatever the height", function () {
  assert.strictEqual(row(null, { compact: false, height: 100 }).place, "room");
});

test("a held row keeps its room, empty too, until it is released", function () {
  const shown = row(null, {});
  const emptied = row(shown, { images: 0, held: true });
  assert.strictEqual(emptied.place, "room");
  assert.strictEqual(row(emptied, { held: true, inputs: 900 }).place, "room");
  assert.strictEqual(row(emptied, { images: 0 }).place, "none");
});

test("a row that took no room takes none while held", function () {
  const none = row(null, { images: 0 });
  assert.strictEqual(row(none, { held: true }).place, "over");
  const over = row(null, { height: 200 });
  assert.strictEqual(row(over, { height: 200, held: true, above: 0 }).place, "over");
  assert.strictEqual(row(over, { height: 200, above: 0 }).place, "room");
});

test("a held row is placed anew when the viewport changes", function () {
  const shown = row(null, {});
  assert.strictEqual(row(shown, { held: true, height: 200 }).place, "over");
  assert.strictEqual(row(shown, { images: 0, held: true, height: 500 }).place, "room");
  const over = row(null, { height: 200 });
  assert.strictEqual(row(over, { held: true, width: 844 }).place, "room");
});

test("with images pending the inputs still end inside the visible viewport of a phone", function () {
  const views = [
    { width: 390, visible: 844, bar: true, place: "room" },
    { width: 375, visible: 548, bar: true, place: "room" },
    { width: 844, visible: 390, bar: true, place: "room" },
    { width: 390, visible: 120, bar: false, place: "over" },
    { width: 390, visible: 170, bar: true, place: "over" },
  ];
  for (const view of views) {
    const above = (view.bar ? PHONE.bar : 0) + PHONE.frameEdges;
    const placed = row(null, {
      width: view.width,
      height: view.visible,
      above,
      inputs: PHONE.inputs,
    });
    const name = `${view.width}x${view.visible}`;
    assert.strictEqual(placed.place, view.place, name);
    const taken = PHONE.inputs + (placed.place === "room" ? 66 : 0);
    assert.ok(above + taken <= view.visible, `${name}: the inputs do not fit`);
  }
});

test("a view is squeezed only with the keyboard open and less height than the message box and the key row need", function () {
  const view = (changes) =>
    squeezed(
      Object.assign({ keyboardOpen: true, visibleHeight: 37 }, changes),
    );
  assert.strictEqual(view({}), true);
  assert.strictEqual(view({ visibleHeight: SQUEEZED_HEIGHT - 1 }), true);
  assert.strictEqual(view({ visibleHeight: SQUEEZED_HEIGHT }), false);
  assert.strictEqual(view({ keyboardOpen: false }), false);
  assert.strictEqual(view({ visibleHeight: undefined }), false);
});

test("a squeezed compact view shows the part being typed in alone", function () {
  const shown = (changes) => {
    const result = parts(
      Object.assign(
        { finePointer: false, keyboardOpen: true, squeezed: true },
        changes,
      ),
    );
    return [result.bar, result.frame, result.keyRow, result.messageBox];
  };
  assert.deepStrictEqual(shown({ messageFocused: true }), [
    false,
    false,
    false,
    true,
  ]);
  assert.deepStrictEqual(shown({ messageFocused: false }), [
    false,
    true,
    false,
    false,
  ]);
  for (const messageFocused of [false, true]) {
    assert.deepStrictEqual(shown({ messageFocused, starting: true }), [
      false,
      true,
      false,
      false,
    ]);
  }
});

test("a squeezed view changes nothing with the keyboard closed, a fine pointer or the Decisions view", function () {
  for (const input of [
    { finePointer: false, keyboardOpen: false },
    { finePointer: true, keyboardOpen: true },
    { finePointer: false, keyboardOpen: true, view: "decisions" },
  ]) {
    assert.deepStrictEqual(
      parts(Object.assign({ squeezed: true, messageFocused: true }, input)),
      parts(input),
    );
  }
});

/* A Control view on an iPhone SE in Safari, with heights measured on one. `row` is the height of a
   terminal row at the scale it is shown at. */
const IPHONE = {
  upright: { width: 375, page: 495, visible: 273, pan: 222, row: 13.24 },
  sideways: { width: 667, page: 311, visible: 37, pan: 216, row: 17 },
};
const INPUT_EDGE = 6;
const INPUT_ROW = 44;

/* The page as Safari lays it out: the compact view is fixed at the offset the page last read from the
   visible viewport, and every box is counted from where Safari has moved the page to, which is `pan`
   lower. The page works out its layout anew at each step. */
function safariPage(phone) {
  let keyboard = null;
  let messageFocused = false;
  let shown = null;

  function step({ visible, offsetTop, pan, settled }) {
    keyboard = nextKeyboard(keyboard, {
      finePointer: false,
      textFocused: messageFocused,
      width: phone.width,
      visibleHeight: visible,
      settled,
    });
    const visibleParts = parts({
      finePointer: false,
      keyboardOpen: keyboard.open,
      squeezed: squeezed({ keyboardOpen: keyboard.open, visibleHeight: visible }),
      messageFocused,
    });
    const view = { top: offsetTop - pan, height: visible };
    if (!visibleParts.frame) {
      shown = { terminal: null, box: [view.top, view.top + visible], keys: null };
      return;
    }
    const top = view.top + (visibleParts.bar ? PHONE.bar : 0);
    const place = terminalPlace({
      compact: true,
      visibleHeight: visible,
      scrollY: pan,
      view,
      frame: { top, bottom: top },
      inputsHeight: PHONE.inputs,
      contentBottom: view.top + visible,
      bottomGap: 0,
    });
    const room = TerminalSize.room({
      width: phone.width,
      ...place,
      frameBorders: 2,
      framePadding: PHONE.frameEdges - 2,
    });
    const drawn = Math.max(5, Math.floor(room.height / phone.row)) * phone.row;
    const frame = terminalFrame({
      room: room.height,
      drawn,
      cursorBottom: drawn,
    });
    const bottom = top + frame.height + PHONE.frameEdges;
    const box = Math.max(bottom, view.top + visible - PHONE.inputs) + INPUT_EDGE;
    const keys = box + INPUT_ROW + INPUT_EDGE;
    shown = {
      terminal: [top, bottom],
      box: [box, box + INPUT_ROW],
      keys: [keys, keys + INPUT_ROW],
    };
  }

  return {
    step,
    focusMessage() {
      messageFocused = true;
    },
    shown: () => shown,
  };
}

/* What Safari reports, in either order in which it has been seen to resize and to move the visible
   viewport. */
const KEYBOARD_OPENS = {
  "resized before it is moved": ({ visible, pan }) => [
    { visible, offsetTop: 0, pan: 0, settled: false },
    { visible, offsetTop: 0, pan, settled: false },
    { visible, offsetTop: pan, pan, settled: false },
    { visible, offsetTop: pan, pan, settled: true },
  ],
  "resized and moved at once": ({ visible, pan }) => [
    { visible, offsetTop: pan, pan, settled: false },
    { visible, offsetTop: pan, pan, settled: true },
  ],
};

for (const [order, steps] of Object.entries(KEYBOARD_OPENS)) {
  const opened = function (phone) {
    const page = safariPage(phone);
    page.step({ visible: phone.page, offsetTop: 0, pan: 0, settled: true });
    const closed = page.shown();
    page.focusMessage();
    steps(phone).forEach(page.step);
    return { closed, open: page.shown() };
  };

  test(`the message box and the key row stay above the keyboard of an upright iPhone, the viewport ${order}`, function () {
    const { closed, open } = opened(IPHONE.upright);
    assert.deepStrictEqual(closed, {
      terminal: [48, 385],
      box: [395, 439],
      keys: [445, 489],
    });
    assert.deepStrictEqual(open, {
      terminal: [48, 160],
      box: [173, 217],
      keys: [223, 267],
    });
  });

  test(`the message box alone fills what the keyboard of an iPhone on its side leaves, the viewport ${order}`, function () {
    const { closed, open } = opened(IPHONE.sideways);
    assert.deepStrictEqual(closed, {
      terminal: [48, 190],
      box: [211, 255],
      keys: [261, 305],
    });
    assert.deepStrictEqual(open, { terminal: null, box: [0, 37], keys: null });
  });
}

test("the terminal's place in a compact view does not depend on how far the page is moved", function () {
  const placed = (moved) =>
    TerminalSize.room({
      width: 667,
      ...terminalPlace({
        compact: true,
        visibleHeight: 37,
        scrollY: moved,
        view: { top: -moved, height: 37 },
        frame: { top: -moved, bottom: 20 - moved },
        inputsHeight: 10,
        contentBottom: 37 - moved,
        bottomGap: 0,
      }),
      frameBorders: 2,
      framePadding: 4,
    });
  assert.deepStrictEqual(placed(216), placed(0));
  assert.strictEqual(placed(0).height, 21);
});

test("outside the compact view the terminal's place does not depend on how far its view is scrolled", function () {
  const place = (scrolled) =>
    terminalPlace({
      compact: false,
      visibleHeight: 800,
      scrollY: scrolled,
      view: { top: 100 - scrolled, height: 600 },
      frame: { top: 150 - scrolled, bottom: 640 - scrolled },
      inputsHeight: 44,
      contentBottom: 700 - scrolled,
      bottomGap: 16,
    });
  const expected = {
    viewportTop: 0,
    viewportHeight: 800,
    frameTop: 150,
    below: 76,
  };
  assert.deepStrictEqual(place(0), expected);
  assert.deepStrictEqual(place(50), expected);
});

test("the rows mostly below the edge of a list are counted, and those waiting among them", () => {
  const row = (top, waiting) => ({ top, bottom: top + 40, waiting });
  const rows = [row(0, true), row(40, false), row(80, true), row(120, false)];
  assert.deepStrictEqual(belowEdge(rows, 90), { rows: 2, waiting: 1 });
  assert.deepStrictEqual(belowEdge(rows, 110), { rows: 1, waiting: 0 });
  assert.deepStrictEqual(belowEdge(rows, 160), { rows: 0, waiting: 0 });
});
