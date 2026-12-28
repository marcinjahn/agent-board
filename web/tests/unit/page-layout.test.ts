import assert from "node:assert";
import { test } from "vitest";

import * as PageLayout from "../../src/rules/page-layout.ts";
import * as TerminalSize from "../../src/rules/terminal-size.ts";
import type {
  Arrangement,
  ChordKey,
  DividerKey,
  Keyboard,
  KeyboardHeights,
  KeyboardInput,
  KeyboardRoom,
  Measures,
  PartsInput,
  PendingInput,
  PendingPlacement,
} from "../../src/rules/page-layout.ts";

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
  overviewWidth,
  clampOverview,
  dividerKey,
  separatorValues,
  wide,
  arrangement,
  readTerminalClosed,
  views,
  keyboardOpen,
  nextKeyboard,
  keyboardUse,
  frameInUse,
  framePlace,
  compactPlace,
  squeezed,
  SQUEEZED_HEIGHT,
  LOW_WITH_KEYBOARD_HEIGHT,
  lowWithKeyboard,
  shortUpright,
  statusRoom,
  controlParts,
  terminalPlace,
  terminalFrame,
  messageBoxHeight,
  pendingRow,
  belowEdge,
  scrollsWithin,
  endChord,
  keyScroll,
  pressesButton,
  wheelScroll,
  leavesTerminal,
} = PageLayout;

/* The rules check what they are given themselves, so some cases hand over what a parameter's type
   refuses. */
function malformed<Type>(value: unknown): Type {
  return value as Type;
}

const DESKTOP: Measures = {
  padLeft: 16,
  padRight: 16,
  column: 560,
  gap: 24,
  frameSides: 2,
  cellWidth: 7.8,
  scrollbar: 15,
  handle: 9,
  sessions: 248,
};

/* What the sessions list and its handle take from the window in DESKTOP. */
const LIST = DESKTOP.sessions + DESKTOP.handle;

/* The measures the width for the side-by-side layout is worked out from. */
const NEEDED_MEASURES = (Object.keys(DESKTOP) as (keyof Measures)[]).filter(
  (name) => name !== "column" && name !== "sessions",
);

function measures(changes: Partial<Measures>): Measures {
  return Object.assign({}, DESKTOP, changes);
}

function without(name: keyof Measures) {
  const copy: Partial<Measures> = measures({});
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
      sideBySideWidth(measures({ [name]: malformed<number>("7.8") })),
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

test("the width for the side-by-side layout depends neither on the width of the sessions list nor on the default width of the Overview half", function () {
  for (const changes of [
    { sessions: 184 },
    { sessions: 360 },
    { column: 900 },
  ]) {
    assert.strictEqual(sideBySideWidth(measures(changes)), 1290);
  }
});

test("zero paddings, gap, borders, handle and scrollbar are valid measures", function () {
  const bare = {
    padLeft: 0,
    padRight: 0,
    gap: 0,
    handle: 0,
    frameSides: 0,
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
      const needed = sideBySideWidth(m)!;
      const room =
        needed -
        m.padLeft -
        m.padRight -
        184 -
        m.handle -
        400 -
        m.gap -
        m.frameSides -
        m.scrollbar;
      const cell = { width: cellWidth, height: 17 };
      const label = "cell " + cellWidth + ", scrollbar " + scrollbar;
      assert.strictEqual(
        TerminalSize.fit({ width: room, height: 600 }, cell)!.cols,
        SIDE_BY_SIDE_COLUMNS,
        label,
      );
      assert.strictEqual(
        TerminalSize.fit({ width: room - 1, height: 600 }, cell)!.cols,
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
    sideBySideWidth(OVERLAY)!,
  )!;
}

test("at the narrowest side-by-side window the Overview half has 400 pixels and no other width", function () {
  const room = narrowestHalves();
  assert.deepStrictEqual([room.min, room.max, room.standard], [400, 400, 400]);
});

test("the default width of the Overview half is held within its limits", function () {
  const standard = (column: number, windowWidth: number) =>
    halves(measures({ scrollbar: 0, column }), windowWidth + LIST)!.standard;
  assert.strictEqual(standard(399, 1400), 400);
  assert.strictEqual(standard(400, 1400), 400);
  assert.strictEqual(standard(718, 1400), 718);
  assert.strictEqual(standard(719, 1400), 718);
});

test("a classic scrollbar takes its width from the halves", function () {
  assert.strictEqual(halves(DESKTOP, 1400 + LIST)!.span, 1344 - 15);
  assert.strictEqual(halves(DESKTOP, 1400 + LIST)!.max, 718 - 15);
});

test("the halves are unknown when a measure or the window width is", function () {
  assert.strictEqual(halves(undefined, 1400), null);
  for (const name of Object.keys(DESKTOP) as (keyof Measures)[]) {
    assert.strictEqual(halves(without(name), 1400), null, name);
  }
  assert.strictEqual(halves(measures({ cellWidth: 0 }), 1400), null);
  for (const bad of [NaN, Infinity, undefined, null, "1400"]) {
    assert.strictEqual(halves(OVERLAY, malformed(bad)), null, String(bad));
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
    assert.strictEqual(readSplit(malformed(text)), null, JSON.stringify(text));
  }
});

test("without a split the Overview half has its default width wherever that fits", function () {
  for (const windowWidth of [1280, 1400, 1920]) {
    assert.strictEqual(
      overviewWidth(null, halves(OVERLAY, windowWidth + LIST)!),
      560,
      String(windowWidth),
    );
  }
});

test("a split is the Overview half's share of the width, held within the limits", function () {
  const room = halves(OVERLAY, 1400 + LIST)!;
  assert.strictEqual(overviewWidth(0.5, room), 672);
  assert.strictEqual(overviewWidth(0.303, room), 407);
  assert.strictEqual(overviewWidth(0.1, room), 400);
  assert.strictEqual(overviewWidth(0.9, room), 718);
});

test("at the narrowest side-by-side window any split gives 400 pixels", function () {
  const room = narrowestHalves();
  for (let split = 0.01; split < 1; split += 0.01) {
    assert.strictEqual(overviewWidth(split, room), 400, String(split));
  }
});

test("a split gives its width again after a narrower window has held it back", function () {
  const large = halves(OVERLAY, 1920 + LIST)!;
  const split = readSplit(splitText(1000, large));
  assert.strictEqual(overviewWidth(split, large), 1000);
  assert.strictEqual(overviewWidth(split, halves(OVERLAY, 1280 + LIST)!), 598);
  assert.strictEqual(overviewWidth(split, halves(OVERLAY, 1920 + LIST)!), 1000);
});

test("a split is stored with four digits", function () {
  assert.strictEqual(splitText(560, halves(OVERLAY, 1400 + LIST)!), "0.4167");
  assert.strictEqual(splitText(672, halves(OVERLAY, 1400 + LIST)!), "0.5000");
});

test("every width within the limits comes back from its stored split", function () {
  for (const windowWidth of [1242, 1400, 1920, 3840]) {
    const room = halves(OVERLAY, windowWidth + LIST)!;
    for (let width = room.min; width <= room.max; width++) {
      assert.strictEqual(
        overviewWidth(readSplit(splitText(width, room)), room),
        width,
        windowWidth + " " + width,
      );
    }
  }
});

test("a width is rounded and held within the limits", function () {
  const room = halves(OVERLAY, 1400 + LIST)!;
  assert.strictEqual(clampOverview(500.4, room), 500);
  assert.strictEqual(clampOverview(500.5, room), 501);
  assert.strictEqual(clampOverview(-20, room), 400);
  assert.strictEqual(clampOverview(5000, room), 718);
});

function press(key: string, width: number, changes?: Partial<DividerKey>) {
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
    halves(OVERLAY, 1400 + LIST)!,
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
  const room = halves(OVERLAY, 1400 + LIST)!;
  assert.deepStrictEqual(separatorValues(560, room, 97), {
    now: 42,
    min: 30,
    max: 53,
    text: "Overview 42%, terminal 97 columns",
  });
  assert.deepStrictEqual(separatorValues(560, room, null), {
    now: 42,
    min: 30,
    max: 53,
    text: "Overview 42%",
  });
});

/* The page's measures at a desk whose layout needs 1246 pixels. */
const DESK: Measures = {
  padLeft: 0,
  padRight: 0,
  column: 520,
  gap: 9,
  frameSides: 2,
  cellWidth: 8.025,
  scrollbar: 0,
  handle: 9,
  sessions: 248,
};

test("a window of 1440 pixels with a list of 248 and a Overview half of 520 leaves the terminal 654", function () {
  const room = halves(DESK, 1440)!;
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
    assert.strictEqual(
      readSessionsWidth(malformed(text)),
      null,
      JSON.stringify(text),
    );
  }
});

test("side by side, the sessions list leaves the Overview half 400 pixels and the terminal 80 columns", function () {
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
    const room = sessionsRoom(DESK, windowWidth)!;
    assert.deepStrictEqual(room, { min: 184, max, standard }, `${windowWidth}`);
    for (const sessions of [room.min, room.standard, room.max]) {
      const both = halves(Object.assign({}, DESK, { sessions }), windowWidth)!;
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
    sessionsRoom(Object.assign({}, DESK, edges), 701)!.max,
    292 - 31,
  );
});

test("the room of the sessions list is whole pixels", function () {
  assert.strictEqual(
    sessionsRoom(Object.assign({}, DESK, { padLeft: 0.5 }), 701)!.max,
    291,
  );
});

test("the room of the sessions list needs neither its own width nor the measures of the terminal", function () {
  const own: Partial<Measures> = Object.assign({}, DESK);
  delete own.sessions;
  assert.strictEqual(sessionsRoom(own, 1310)!.max, 248);
  delete own.cellWidth;
  assert.strictEqual(sessionsRoom(own, 1310)!.max, 360);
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
  const room = sessionsRoom(DESK, 1440)!;
  assert.strictEqual(sessionsWidth(null, room), 248);
  assert.strictEqual(sessionsWidth(183, room), 184);
  assert.strictEqual(sessionsWidth(184, room), 184);
  assert.strictEqual(sessionsWidth(360, room), 360);
  assert.strictEqual(sessionsWidth(361, room), 360);
  const stored = readSessionsWidth(sessionsText(340));
  assert.strictEqual(sessionsWidth(stored, sessionsRoom(DESK, 1280)!), 218);
  assert.strictEqual(sessionsWidth(stored, sessionsRoom(DESK, 1680)!), 340);
});

test("the keys of the sessions list's divider move it by 16 or 80 pixels, to its limits and back to the default", function () {
  const room = sessionsRoom(DESK, 1440)!;
  const key = (name: string, width: number, changes?: Partial<DividerKey>) =>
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
  assert.deepStrictEqual(sessionsValues(248, sessionsRoom(DESK, 1440)!), {
    now: 248,
    min: 184,
    max: 360,
    text: "Sessions list 248 pixels",
  });
});

test("with a fine pointer the page is a desk from the width needed, narrow above 700 pixels and a phone up to there", function () {
  const cases: [number, Arrangement][] = [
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
    for (const view of ["overview", "control"] as const) {
      assert.deepStrictEqual(
        views({ wide: true, state, view, terminalClosed: false }),
        { overview: true, control: true, rail: false },
        state + " " + view,
      );
    }
  }
});

test("side by side a closed Control view leaves the Overview and the rail, for every session", function () {
  for (const state of ["live", "ended", "unlinked"]) {
    for (const view of ["overview", "control"] as const) {
      assert.deepStrictEqual(
        views({ wide: true, state, view, terminalClosed: true }),
        { overview: true, control: false, rail: true },
        state + " " + view,
      );
    }
  }
});

test("a closed Control view has no effect with one view at a time or on a starting session", function () {
  for (const input of [
    { wide: false, view: "control" },
    { wide: false, view: "overview" },
    { wide: false, starting: true },
    { wide: true, starting: true },
  ] as const) {
    assert.deepStrictEqual(
      views(Object.assign({ terminalClosed: true }, input)),
      views(Object.assign({ terminalClosed: false }, input)),
      JSON.stringify(input),
    );
  }
});

test('only the stored text "closed" closes the Control view', function () {
  assert.strictEqual(readTerminalClosed("closed"), true);
  for (const text of [null, undefined, "", "open", "Closed", "closed ", true]) {
    assert.strictEqual(
      readTerminalClosed(malformed(text)),
      false,
      String(text),
    );
  }
});

test("a narrow window shows the Control view alone when the Control view is selected", function () {
  for (const state of ["live", "ended", "unlinked"]) {
    assert.deepStrictEqual(
      views({ wide: false, state: state, view: "control" }),
      { overview: false, control: true, rail: false },
      state,
    );
  }
});

test("a narrow window shows the Overview alone when the Overview is selected", function () {
  for (const state of ["live", "ended", "unlinked"]) {
    assert.deepStrictEqual(
      views({ wide: false, state: state, view: "overview" }),
      { overview: true, control: false, rail: false },
      state,
    );
  }
});

test("a starting session has the Control view alone at every width", function () {
  for (const wideWindow of [false, true]) {
    for (const view of ["overview", "control"] as const) {
      for (const state of ["live", "ended", "unlinked"]) {
        assert.deepStrictEqual(
          views({ wide: wideWindow, state: state, view: view, starting: true }),
          { overview: false, control: true, rail: false },
          [wideWindow, view, state].join(" "),
        );
      }
    }
  }
});

function chord(changes: Partial<ChordKey> & { type?: string; key?: string }) {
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

function parts(changes: Partial<PartsInput>) {
  return controlParts(
    Object.assign(
      {
        finePointer: true,
        wide: false,
        phone: false,
        view: "control",
        terminal: false,
        keyboardOpen: false,
      },
      changes,
    ),
  );
}

const FINE_PARTS = {
  header: "full",
  bar: false,
  frame: true,
  keyRow: false,
  messageBox: true,
  messageGrows: "focus-or-text",
  form: "over",
};

test("with a fine pointer side by side, the header stays full and the message box shows in either view", function () {
  for (const view of ["control", "overview"] as const) {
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
    header: "line",
    bar: false,
    frame: true,
    keyRow: false,
    messageBox: true,
    messageGrows: "focus-or-text",
    form: "over",
  });
});

test("in a narrow window with a fine pointer the bar stands in both views, and the Control view has no header", function () {
  const control = parts({ phone: true, view: "control", terminal: true });
  assert.strictEqual(control.bar, true);
  assert.strictEqual(control.header, "none");
  const overview = parts({ phone: true, view: "overview" });
  assert.strictEqual(overview.bar, true);
  assert.strictEqual(overview.header, "full");
});

test("with a fine pointer below the side-by-side width, the Overview has the full header and no message box", function () {
  assert.deepStrictEqual(parts({ view: "overview" }), {
    header: "full",
    bar: false,
    frame: true,
    keyRow: false,
    messageBox: false,
    messageGrows: "focus-or-text",
    form: "block",
  });
});

test("with a fine pointer, an open keyboard changes nothing", function () {
  for (const view of ["control", "overview"] as const) {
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

test("without a fine pointer, the Overview is unchanged whatever the window width", function () {
  for (const wideWindow of [false, true]) {
    assert.deepStrictEqual(
      parts({ finePointer: false, wide: wideWindow, view: "overview" }),
      {
        header: "full",
        bar: true,
        frame: true,
        keyRow: false,
        messageBox: false,
        messageGrows: "focus",
        form: "over",
      },
      "wide " + wideWindow,
    );
  }
});

test("without a fine pointer, the Overview ignores the keyboard", function () {
  assert.deepStrictEqual(
    parts({
      finePointer: false,
      view: "overview",
      keyboardOpen: true,
    }),
    parts({ finePointer: false, view: "overview" }),
  );
});

test("without a fine pointer, the Control view is compact with a bar, a key row and a message box", function () {
  for (const wideWindow of [false, true]) {
    assert.deepStrictEqual(
      parts({ finePointer: false, wide: wideWindow, view: "control" }),
      {
        header: "none",
        bar: true,
        frame: true,
        keyRow: true,
        messageBox: true,
        messageGrows: "focus",
        form: "over",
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
  const low = (visibleHeight: number, open: boolean) =>
    lowWithKeyboard({ visibleHeight, keyboardOpen: open });
  assert.strictEqual(low(219, true), true);
  assert.strictEqual(low(220, true), false);
  assert.strictEqual(low(219, false), false);
  assert.strictEqual(low(malformed(undefined), true), false);
});

/* Page areas of phones, each with the height an open on-screen keyboard leaves visible, or null for
   a phone with keys of its own, and what then shows while the message box and while the terminal has
   the focus. */
type Part = "bar" | "frame" | "keyRow" | "messageBox";
const ALL: Part[] = ["bar", "frame", "keyRow", "messageBox"];
const PHONE_AREAS: {
  area: [number, number];
  left: number | null;
  message?: Part[];
  terminal?: Part[];
}[] = [
  { area: [375, 553], left: 553 - 304, message: ALL, terminal: ALL },
  {
    area: [667, 331],
    left: 331 - 244,
    message: ["messageBox"],
    terminal: ["frame"],
  },
  { area: [375, 667], left: 667 - 304, message: ALL, terminal: ALL },
  {
    area: [667, 375],
    left: 375 - 244,
    message: ["frame", "messageBox"],
    terminal: ["frame", "keyRow", "messageBox"],
  },
  { area: [412, 340], left: null },
  { area: [360, 296], left: null },
  { area: [390, 844], left: 844 - 336, message: ALL, terminal: ALL },
  {
    area: [844, 390],
    left: 390 - 210,
    message: ["frame", "messageBox"],
    terminal: ["frame", "keyRow", "messageBox"],
  },
  { area: [375, 495], left: 273, message: ALL, terminal: ALL },
  { area: [667, 311], left: 37, message: ["messageBox"], terminal: ["frame"] },
];

for (const { area, left, message, terminal } of PHONE_AREAS) {
  const [width, height] = area;
  const shown = function (
    visibleHeight: number,
    textFocused: boolean,
    messageFocused: boolean,
  ) {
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
    return ALL.filter((name) => result[name]);
  };

  test(`a phone area of ${width}x${height} shows every part without an on-screen keyboard`, function () {
    for (const [textFocused, messageFocused] of [
      [false, false],
      [true, false],
      [true, true],
    ]) {
      assert.deepStrictEqual(shown(height, textFocused, messageFocused), ALL);
    }
  });

  if (left === null) continue;

  test(`a phone area of ${width}x${height} shows what fits in the ${left} pixels above the keyboard`, function () {
    assert.deepStrictEqual(shown(left, true, true), message);
    assert.deepStrictEqual(shown(left, true, false), terminal);
  });
}

test("the message box shows for a live session in the Control view, and in the Overview side by side with a fine pointer, whatever the keyboard does, and never for a starting session", function () {
  for (const finePointer of [false, true]) {
    for (const wideWindow of [false, true]) {
      for (const view of ["control", "overview"] as const) {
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

test("a starting session has the parts of the Control view at that width and pointer, without the message box", function () {
  const cases = [
    { finePointer: true, wide: true },
    { finePointer: true, wide: false },
    { finePointer: false, wide: false },
    { finePointer: false, wide: true },
  ];
  for (const pointer of cases) {
    for (const terminal of [false, true]) {
      for (const keyboardOpen of [false, true]) {
        for (const view of ["control", "overview"] as const) {
          const settings: Partial<PartsInput> = Object.assign({}, pointer, {
            terminal: terminal,
            keyboardOpen: keyboardOpen,
          });
          const control = parts(Object.assign({ view: "control" }, settings));
          const starting = parts(
            Object.assign({ view: view, starting: true }, settings),
          );
          const expected = Object.assign({}, control, { messageBox: false });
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

test("a starting session at a desk has the full header side by side and a one-line header below, no key row, and no message box", function () {
  assert.deepStrictEqual(
    parts({ wide: true, terminal: true, starting: true }),
    {
      header: "full",
      bar: false,
      frame: true,
      keyRow: false,
      messageBox: false,
      messageGrows: "focus-or-text",
      form: "over",
    },
  );
  assert.deepStrictEqual(parts({ terminal: true, starting: true }), {
    header: "line",
    bar: false,
    frame: true,
    keyRow: false,
    messageBox: false,
    messageGrows: "focus-or-text",
    form: "over",
  });
});

test("a starting session on a phone has the bar and the key row, and no bar where an open keyboard leaves little", function () {
  const compact = {
    header: "none",
    bar: true,
    frame: true,
    keyRow: true,
    messageBox: false,
    messageGrows: "focus",
    form: "over",
  };
  for (const keyboardOpen of [false, true]) {
    assert.deepStrictEqual(
      parts({ finePointer: false, starting: true, keyboardOpen: keyboardOpen }),
      compact,
      String(keyboardOpen),
    );
  }
  assert.deepStrictEqual(
    parts({
      finePointer: false,
      keyboardOpen: true,
      low: true,
      starting: true,
    }),
    Object.assign({}, compact, { bar: false }),
  );
});

test("the start form opens over the page at every desk layout that shows a terminal", function () {
  const cases: Partial<PartsInput>[] = [
    { view: "control", terminal: true },
    { wide: true, view: "control", terminal: true },
    { wide: true, view: "overview", terminal: true },
    { view: "control", terminal: true, starting: true },
    { wide: true, terminal: true, starting: true },
  ];
  for (const settings of cases) {
    assert.strictEqual(parts(settings).form, "over", JSON.stringify(settings));
  }
});

test("beside a list at the side the start form is part of a page that shows no terminal", function () {
  const cases: Partial<PartsInput>[] = [
    { view: "overview" },
    { view: "control" },
    { view: "overview", wide: true },
  ];
  for (const settings of cases) {
    assert.strictEqual(parts(settings).form, "block", JSON.stringify(settings));
  }
});

test("under the bar the start form opens over a page that shows no terminal", function () {
  const cases: Partial<PartsInput>[] = [
    { phone: true, view: "overview" },
    { phone: true, view: "control" },
    { phone: true, finePointer: false, view: "overview" },
  ];
  for (const settings of cases) {
    assert.strictEqual(parts(settings).form, "over", JSON.stringify(settings));
  }
});

test("in the compact Control view the start form opens over the page", function () {
  for (const starting of [false, true]) {
    for (const keyboardOpen of [false, true]) {
      assert.strictEqual(
        parts({
          finePointer: false,
          terminal: true,
          starting: starting,
          keyboardOpen: keyboardOpen,
        }).form,
        "over",
        [starting, keyboardOpen].join(" "),
      );
    }
  }
});

function box(scrollTop: number, scrollHeight?: number) {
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

const NO_MODIFIER = {
  altKey: false,
  ctrlKey: false,
  metaKey: false,
  shiftKey: false,
};

test("a key scrolls a box as far as it scrolls a document", function () {
  const by = (key: string, shiftKey = false) =>
    keyScroll(box(50), { ...NO_MODIFIER, key, shiftKey });
  assert.strictEqual(by("ArrowDown"), 40);
  assert.strictEqual(by("ArrowUp"), -40);
  assert.strictEqual(by("PageDown"), 87.5);
  assert.strictEqual(by("PageUp"), -87.5);
  assert.strictEqual(by(" "), 87.5);
  assert.strictEqual(by(" ", true), -87.5);
  assert.strictEqual(by("Home"), -50);
  assert.strictEqual(by("End"), 150);
});

test("no other key scrolls, nor one with Shift but Space", function () {
  const by = (key: string, shiftKey: boolean) =>
    keyScroll(box(50), { ...NO_MODIFIER, key, shiftKey });
  assert.strictEqual(by("x", false), null);
  for (const key of [
    "ArrowDown",
    "ArrowUp",
    "PageDown",
    "PageUp",
    "Home",
    "End",
  ])
    assert.strictEqual(by(key, true), null, key);
});

test("only Ctrl with Home or End and Cmd with an arrow up or down scroll with a modifier, to an end", function () {
  const modifiers = ["altKey", "ctrlKey", "metaKey", "shiftKey"] as const;
  const keys = ["Home", "End", "ArrowUp", "ArrowDown", "PageDown", " ", "x"];
  const scrolling = [];
  /* Every set of modifiers with one that is more than Shift. */
  for (let held = 1; held < 2 ** modifiers.length; held++) {
    const names = modifiers.filter((_, at) => held & (1 << at));
    if (names.join() === "shiftKey") continue;
    const down = Object.fromEntries(names.map((name) => [name, true]));
    for (const key of keys) {
      const event = { ...NO_MODIFIER, ...down, key };
      const distance = keyScroll(box(50), event);
      assert.strictEqual(endChord(event) === null, distance === null);
      if (distance !== null) scrolling.push([...names, key, distance]);
    }
  }
  assert.deepStrictEqual(scrolling, [
    ["ctrlKey", "Home", -50],
    ["ctrlKey", "End", 150],
    ["metaKey", "ArrowUp", -50],
    ["metaKey", "ArrowDown", 150],
  ]);
});

test("Space and Enter press a button, the other scroll keys do not", function () {
  for (const key of [" ", "Enter"])
    assert.strictEqual(pressesButton({ key }), true, key);
  for (const key of [
    "ArrowDown",
    "ArrowUp",
    "PageDown",
    "PageUp",
    "Home",
    "End",
  ])
    assert.strictEqual(pressesButton({ key }), false, key);
});

test("the wheel scrolls a box by pixels, lines or pages", function () {
  const by = (deltaMode: number) =>
    wheelScroll(box(50), { deltaY: -3, deltaMode });
  assert.strictEqual(by(0), -3);
  assert.strictEqual(by(1), -120);
  assert.strictEqual(by(2), -300);
});

function keyboard(changes: Partial<KeyboardHeights>) {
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
      keyboard({ visibleHeight: malformed(bad) }),
      false,
      "visible " + bad,
    );
    assert.strictEqual(
      keyboard({ tallestHeight: malformed(bad) }),
      false,
      "tallest " + bad,
    );
  }
});

type Side = { width: number; closed: number; open: number };
const UPRIGHT: Side = { width: 390, closed: 844, open: 544 };
const SIDEWAYS: Side = { width: 844, closed: 390, open: 180 };

function settled(
  width: number,
  visibleHeight: number,
  changes?: Partial<KeyboardInput>,
): KeyboardInput {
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

function moving(
  width: number,
  visibleHeight: number,
  changes?: Partial<KeyboardInput>,
) {
  return settled(
    width,
    visibleHeight,
    Object.assign({ settled: false }, changes),
  );
}

const UNFOCUSED = { textFocused: false };

type KeyboardStep = [input: KeyboardInput, open: boolean];

/* Feeds [input, expected open] steps to nextKeyboard() and returns the last state. */
function follow(state: Keyboard | null, steps: KeyboardStep[]): Keyboard {
  steps.forEach(function ([input, open], index) {
    state = nextKeyboard(state, input);
    assert.strictEqual(
      state.open,
      open,
      `step ${index + 1}: ${JSON.stringify(input)}`,
    );
  });
  return state!;
}

function closedAt(side: Side) {
  return follow(null, [[settled(side.width, side.closed, UNFOCUSED), false]]);
}

function openAt(side: Side, state?: Keyboard) {
  return follow(state || closedAt(side), [
    [settled(side.width, side.closed), false],
    [moving(side.width, side.open), true],
    [settled(side.width, side.open), true],
  ]);
}

/* A state with the closed height of both orientations known and the keyboard open at `side`. */
function openWithBothKnown(side: Side) {
  const other = side === UPRIGHT ? SIDEWAYS : UPRIGHT;
  return openAt(side, closedAt(other));
}

/* The steps of a turn with the keyboard open at both ends. */
function openTurn(
  from: Side,
  to: Side,
  first: "width" | "height",
): KeyboardStep[] {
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

const TURNS: [from: Side, to: Side, first: "width" | "height"][] = [
  [UPRIGHT, SIDEWAYS, "width"],
  [UPRIGHT, SIDEWAYS, "height"],
  [SIDEWAYS, UPRIGHT, "width"],
  [SIDEWAYS, UPRIGHT, "height"],
];

test("the keyboard's settling is shorter than the wait before the session is resized", function () {
  const follower = new TerminalSize.Follower({
    measure: () => null,
    current: () => null,
    send: () => false,
  });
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
  const turned = follow(openAt(UPRIGHT), openTurn(UPRIGHT, SIDEWAYS, "width"));
  const state = follow(turned, [
    [settled(width, open + 121, UNFOCUSED), false],
  ]);
  assert.strictEqual(state.tallest[width], open + 121);
  assert.deepStrictEqual(state.lowest, {});
});

test("the lowest height at a width follows the keyboard growing", function () {
  const { width, open } = SIDEWAYS;
  const turned = follow(openAt(UPRIGHT), openTurn(UPRIGHT, SIDEWAYS, "width"));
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
  const turned = follow(openAt(UPRIGHT), openTurn(UPRIGHT, SIDEWAYS, "width"));
  for (const bad of [NaN, Infinity, undefined, null, "400"]) {
    for (const focus of [{}, UNFOCUSED]) {
      for (const input of [
        settled(SIDEWAYS.width, malformed(bad), focus),
        settled(UPRIGHT.width, malformed(bad), focus),
        settled(malformed(bad), SIDEWAYS.closed, focus),
      ]) {
        const state = nextKeyboard(turned, input);
        assert.deepStrictEqual(state.tallest, turned.tallest);
        assert.deepStrictEqual(state.lowest, turned.lowest);
      }
    }
  }
});

test("the state passed for the next keyboard state is not changed", function () {
  function freeze(state: Keyboard) {
    Object.freeze(state.tallest);
    Object.freeze(state.lowest);
    return Object.freeze(state);
  }
  let state: Keyboard | null = null;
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
    const before: string = JSON.stringify(state);
    const next: Keyboard = nextKeyboard(state, input);
    assert.strictEqual(JSON.stringify(state), before);
    state = freeze(next);
  }
});

test("the keyboard is open for the session only while one of the session's fields has the focus", function () {
  let state = closedAt(UPRIGHT);
  const use = function (input: KeyboardInput, sessionFocused: boolean) {
    state = nextKeyboard(state, input);
    return keyboardUse({ open: state.open, sessionFocused });
  };
  const { width, closed, open } = UPRIGHT;
  assert.strictEqual(use(settled(width, closed), false), null);
  assert.strictEqual(use(moving(width, open), false), "page");
  assert.strictEqual(use(settled(width, open), false), "page");
  assert.strictEqual(use(settled(width, open), true), "session");
  assert.strictEqual(use(settled(width, open), false), "page");
  assert.strictEqual(use(settled(width, closed), false), null);
  assert.strictEqual(use(settled(width, open), true), "session");
  assert.strictEqual(use(settled(width, closed), true), null);
});

const OVER_KEYBOARD = { height: 544, offsetTop: 120, scale: 1 };
const PINCHED = { height: 422, offsetTop: 200, scale: 2 };

test("in use, the page frame and the compact view stand on the visible part of the window, wherever that has moved", function () {
  for (const place of [framePlace, compactPlace]) {
    assert.deepStrictEqual(
      place(true, { height: 544, offsetTop: 0, scale: 1 }, 844),
      { top: 0, height: 544 },
    );
    assert.deepStrictEqual(place(true, OVER_KEYBOARD, 844), {
      top: 120,
      height: 544,
    });
  }
});

test("a pinch neither moves nor shrinks the page frame", function () {
  assert.deepStrictEqual(framePlace(true, PINCHED, 844), {
    top: 0,
    height: null,
  });
  assert.strictEqual(framePlace(false, PINCHED, 844), null);
});

test("the compact view fills the visible part of a pinched page, in use and at rest", function () {
  for (const inUse of [true, false])
    assert.deepStrictEqual(compactPlace(inUse, PINCHED, 844), {
      top: 200,
      height: 422,
    });
});

test("without a visual viewport the page frame in use has the height of the window", function () {
  for (const place of [framePlace, compactPlace])
    assert.deepStrictEqual(place(true, null, 844), { top: 0, height: 844 });
});

test("at rest the page frame and the compact view have no place of their own, whatever the visible viewport is", function () {
  for (const place of [framePlace, compactPlace])
    for (const viewport of [
      { height: 844, offsetTop: 0, scale: 1 },
      OVER_KEYBOARD,
      null,
    ])
      assert.strictEqual(
        place(false, viewport, 844),
        null,
        JSON.stringify(viewport),
      );
});

/* Where the frame stands over an open keyboard after each step, from rest. */
function framePlaces(steps: Parameters<typeof frameInUse>[1][]) {
  let inUse = false;
  return steps.map((step) => {
    inUse = frameInUse(inUse, step);
    return framePlace(inUse, OVER_KEYBOARD, 844);
  });
}

const FOLLOWING = { top: 120, height: 544 };
const FOCUSED = { fieldFocused: true, waitOver: false };
const LEFT = { fieldFocused: false, waitOver: false };
const WAITED = { fieldFocused: false, waitOver: true };

test("the page frame follows as soon as a field has the focus, until the wait after the focus has left is over", function () {
  assert.deepStrictEqual(framePlaces([FOCUSED, LEFT, LEFT, WAITED]), [
    FOLLOWING,
    FOLLOWING,
    FOLLOWING,
    null,
  ]);
});

test("the page frame goes on following while the focus moves to the next field", function () {
  assert.deepStrictEqual(
    framePlaces([
      FOCUSED,
      LEFT,
      FOCUSED,
      { fieldFocused: true, waitOver: true },
    ]),
    [FOLLOWING, FOLLOWING, FOLLOWING, FOLLOWING],
  );
});

test("only the focus of a field brings the page frame back from rest", function () {
  assert.deepStrictEqual(
    framePlaces([LEFT, WAITED, FOCUSED, WAITED, LEFT, WAITED, FOCUSED]),
    [null, null, FOLLOWING, null, null, null, FOLLOWING],
  );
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
  const frame = function (cursorBottom: number) {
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

function messageBox(changes: Partial<Parameters<typeof messageBoxHeight>[0]>) {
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
  inputs: 100,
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
      })!;
      const drawn =
        TerminalSize.fit(room, PHONE.cell)!.rows * PHONE.cell.height;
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

function row(
  previous: PendingPlacement | null,
  changes: Partial<PendingInput>,
) {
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
        inputs: 100,
        row: 64,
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
  assert.strictEqual(row(null, { height: 218 }).place, "room");
  assert.strictEqual(row(null, { height: 217 }).place, "over");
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
  assert.strictEqual(
    row(over, { height: 200, held: true, above: 0 }).place,
    "over",
  );
  assert.strictEqual(row(over, { height: 200, above: 0 }).place, "room");
});

test("a held row is placed anew when the viewport changes", function () {
  const shown = row(null, {});
  assert.strictEqual(row(shown, { held: true, height: 200 }).place, "over");
  assert.strictEqual(
    row(shown, { images: 0, held: true, height: 500 }).place,
    "room",
  );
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
  const view = (changes: Partial<KeyboardRoom>) =>
    squeezed(Object.assign({ keyboardOpen: true, visibleHeight: 37 }, changes));
  assert.strictEqual(view({}), true);
  assert.strictEqual(view({ visibleHeight: SQUEEZED_HEIGHT - 1 }), true);
  assert.strictEqual(view({ visibleHeight: SQUEEZED_HEIGHT }), false);
  assert.strictEqual(view({ keyboardOpen: false }), false);
  assert.strictEqual(view({ visibleHeight: undefined }), false);
});

test("a squeezed compact view shows the part being typed in alone", function () {
  const shown = (changes: Partial<PartsInput>) => {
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

test("a squeezed view changes nothing with the keyboard closed, a fine pointer or the Overview", function () {
  for (const input of [
    { finePointer: false, keyboardOpen: false },
    { finePointer: true, keyboardOpen: true },
    { finePointer: false, keyboardOpen: true, view: "overview" },
  ] as const) {
    assert.deepStrictEqual(
      parts(Object.assign({ squeezed: true, messageFocused: true }, input)),
      parts(input),
    );
  }
});

/* A Control view on an iPhone SE in Safari, with heights measured on one. `row` is the height of a
   terminal row at the scale it is shown at. On its side the message box and the keys share a row. */
const IPHONE = {
  upright: {
    width: 375,
    page: 495,
    visible: 273,
    pan: 222,
    row: 13.24,
    inputRows: 2,
  },
  sideways: {
    width: 667,
    page: 311,
    visible: 37,
    pan: 216,
    row: 17,
    inputRows: 1,
  },
};
type Phone = (typeof IPHONE)["upright"];
const INPUT_EDGE = 4;
const INPUT_ROW = 44;

/* What Safari reports of the visible viewport. */
type SafariStep = {
  visible: number;
  offsetTop: number;
  pan: number;
  settled: boolean;
};

/* The top and the bottom of what the page shows, null for a part it does not show. */
type Shown = {
  terminal: [number, number] | null;
  box: [number, number];
  keys: [number, number] | null;
};

/* The page as Safari lays it out: the compact view is fixed at the offset the page last read from the
   visible viewport, and every box is counted from where Safari has moved the page to, which is `pan`
   lower. The page works out its layout anew at each step. */
function safariPage(phone: Phone) {
  const inputsHeight = INPUT_EDGE + phone.inputRows * (INPUT_ROW + INPUT_EDGE);
  let keyboard: Keyboard | null = null;
  let messageFocused = false;
  let shown: Shown | null = null;

  function step({ visible, offsetTop, pan, settled }: SafariStep) {
    keyboard = nextKeyboard(keyboard, {
      finePointer: false,
      textFocused: messageFocused,
      width: phone.width,
      visibleHeight: visible,
      settled,
    });
    const room = { keyboardOpen: keyboard.open, visibleHeight: visible };
    const visibleParts = parts({
      finePointer: false,
      keyboardOpen: keyboard.open,
      low: lowWithKeyboard(room),
      squeezed: squeezed(room),
      messageFocused,
    });
    const view = { top: offsetTop - pan, height: visible };
    if (!visibleParts.frame) {
      shown = {
        terminal: null,
        box: [view.top, view.top + visible],
        keys: null,
      };
      return;
    }
    const top = view.top + (visibleParts.bar ? PHONE.bar : 0);
    const place = terminalPlace({
      compact: true,
      visibleHeight: visible,
      scrollY: pan,
      view,
      frame: { top, bottom: top },
      inputsHeight,
      contentBottom: view.top + visible,
      bottomGap: 0,
    });
    const terminalRoom = TerminalSize.room({
      width: phone.width,
      ...place,
      frameBorders: 2,
      framePadding: PHONE.frameEdges - 2,
    })!;
    const drawn =
      Math.max(5, Math.floor(terminalRoom.height / phone.row)) * phone.row;
    const frame = terminalFrame({
      room: terminalRoom.height,
      drawn,
      cursorBottom: drawn,
    });
    const bottom = top + frame.height + PHONE.frameEdges;
    const box =
      Math.max(bottom, view.top + visible - inputsHeight) + INPUT_EDGE;
    const keys = phone.inputRows === 1 ? box : box + INPUT_ROW + INPUT_EDGE;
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
const KEYBOARD_OPENS: Record<string, (phone: Phone) => SafariStep[]> = {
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
  const opened = function (phone: Phone) {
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
      box: [399, 443],
      keys: [447, 491],
    });
    assert.deepStrictEqual(open, {
      terminal: [48, 160],
      box: [177, 221],
      keys: [225, 269],
    });
  });

  test(`the message box alone fills what the keyboard of an iPhone on its side leaves, the viewport ${order}`, function () {
    const { closed, open } = opened(IPHONE.sideways);
    assert.deepStrictEqual(closed, {
      terminal: [48, 258],
      box: [263, 307],
      keys: [263, 307],
    });
    assert.deepStrictEqual(open, { terminal: null, box: [0, 37], keys: null });
  });
}

test("the terminal's place in a compact view does not depend on how far the page is moved", function () {
  const placed = (moved: number) =>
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
  assert.strictEqual(placed(0)!.height, 21);
});

test("outside the compact view the terminal's place does not depend on how far its view is scrolled", function () {
  const place = (scrolled: number) =>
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
  const row = (top: number, waiting: boolean) => ({
    top,
    bottom: top + 40,
    waiting,
  });
  const rows = [row(0, true), row(40, false), row(80, true), row(120, false)];
  assert.deepStrictEqual(belowEdge(rows, 90), { rows: 2, waiting: 1 });
  assert.deepStrictEqual(belowEdge(rows, 110), { rows: 1, waiting: 0 });
  assert.deepStrictEqual(belowEdge(rows, 160), { rows: 0, waiting: 0 });
});

/* Visible viewports with the height of the bar and of the inputs below the status line. The bar is
   gone above a keyboard that leaves little. */
const STATUS_VIEWS = [
  { width: 390, height: 844, bar: 48, inputs: 101, room: 695, upright: false },
  { width: 844, height: 190, bar: 0, inputs: 53, room: 137, upright: false },
  { width: 375, height: 553, bar: 48, inputs: 101, room: 404, upright: false },
  { width: 375, height: 495, bar: 48, inputs: 101, room: 346, upright: false },
  { width: 667, height: 331, bar: 48, inputs: 53, room: 230, upright: false },
  { width: 667, height: 311, bar: 48, inputs: 53, room: 210, upright: false },
  { width: 412, height: 340, bar: 48, inputs: 101, room: 191, upright: true },
  { width: 360, height: 296, bar: 48, inputs: 101, room: 147, upright: true },
];

for (const view of STATUS_VIEWS) {
  const size = view.width + "x" + view.height;

  test(
    "at " +
      size +
      " the status line may take what is seen between the bar and the inputs",
    function () {
      const room = statusRoom({
        viewTop: view.bar,
        covered: view.bar,
        bottom: view.height - view.inputs,
      });
      assert.strictEqual(room, view.room);
    },
  );

  test(
    "at " +
      size +
      " the screen is " +
      (view.upright ? "" : "not ") +
      "short and upright",
    function () {
      assert.strictEqual(shortUpright(view), view.upright);
    },
  );
}

test("the status line's room starts at what covers the view or at the top of the page", function () {
  assert.strictEqual(
    statusRoom({ viewTop: -120, covered: 48, bottom: 300 }),
    252,
  );
  assert.strictEqual(
    statusRoom({ viewTop: -120, covered: 0, bottom: 300 }),
    300,
  );
  assert.strictEqual(
    statusRoom({ viewTop: 90, covered: 48, bottom: 300 }),
    210,
  );
});

test("the status line has whole pixels of room, and none with its lower edge out of sight", function () {
  assert.strictEqual(
    statusRoom({ viewTop: 48.5, covered: 0, bottom: 200 }),
    151,
  );
  assert.strictEqual(statusRoom({ viewTop: 48, covered: 48, bottom: 20 }), 0);
});

test("a short upright screen is under 400 pixels high and under 600 wide", function () {
  assert.strictEqual(shortUpright({ width: 599, height: 399 }), true);
  assert.strictEqual(shortUpright({ width: 600, height: 399 }), false);
  assert.strictEqual(shortUpright({ width: 599, height: 400 }), false);
});
