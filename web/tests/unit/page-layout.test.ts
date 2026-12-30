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
  PanePress,
  PartsInput,
  PendingInput,
  PendingPlacement,
  ViewsInput,
} from "../../src/rules/page-layout.ts";

const {
  SIDE_BY_SIDE_COLUMNS,
  PANE_MIN_COLUMNS,
  leastTerminalColumns,
  KEYBOARD_MIN_HEIGHT,
  KEYBOARD_SETTLE_MS,
  allPanesFit,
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
  arrangement,
  readClosed,
  views,
  paneChange,
  keyboardOpen,
  nextKeyboard,
  keyboardUse,
  frameFollows,
  frameInUse,
  framePlace,
  compactPlace,
  viewportTop,
  scrollToField,
  sheetPlace,
  squeezed,
  SQUEEZED_HEIGHT,
  LOW_WITH_KEYBOARD_HEIGHT,
  lowWithKeyboard,
  sheetRoom,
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

const USUAL_CELL = 7.8;

const PAGE: Measures = {
  handle: 9,
  rail: 48,
  frameSides: 24,
  cellWidth: USUAL_CELL,
};

function measures(changes: Partial<Measures>): Measures {
  return Object.assign({}, PAGE, changes);
}

function without(name: keyof Measures) {
  const copy: Partial<Measures> = measures({});
  delete copy[name];
  return copy;
}

test("a terminal in a pane has at least 40 columns, and the Overview's width without a split leaves it 80", function () {
  assert.strictEqual(PANE_MIN_COLUMNS, 40);
  assert.strictEqual(SIDE_BY_SIDE_COLUMNS, 80);
});

test("the fewest columns asked for are the pane's least side by side and the phone's 60 on a phone", function () {
  assert.strictEqual(leastTerminalColumns("desk"), PANE_MIN_COLUMNS);
  assert.strictEqual(leastTerminalColumns("phone"), 60);
});

/* The widths of the sessions list, null for its rail, of the Overview and of the Control view, with
   nothing stored. */
type Panes = [sessions: number | null, overview: number, control: number];

function panes(windowWidth: number, cellWidth: number): Panes {
  const measured = measures({ cellWidth });
  const sessions = allPanesFit(windowWidth, measured)
    ? sessionsWidth(null, sessionsRoom(measured, windowWidth, true)!)
    : null;
  const room = halves(measured, windowWidth, sessions)!;
  const overview = overviewWidth(null, room);
  return [sessions, overview, room.span - overview];
}

test("the panes share the window, the Overview giving way for a terminal of 80 columns and the sessions list where the three do not fit", function () {
  const cases: [number, Panes, Panes, Panes][] = [
    [900, [null, 499, 344], [null, 380, 463], [null, 380, 463]],
    [1008, [236, 410, 344], [null, 380, 571], [null, 380, 571]],
    [1009, [236, 411, 344], [236, 380, 375], [236, 380, 375]],
    [1133, [236, 500, 379], [236, 380, 499], [236, 380, 499]],
    [1150, [236, 500, 396], [236, 380, 516], [236, 380, 516]],
    [1299, [236, 500, 545], [236, 397, 648], [236, 380, 665]],
    [1300, [264, 560, 458], [264, 380, 638], [264, 380, 638]],
    [1400, [264, 560, 558], [264, 470, 648], [264, 380, 738]],
    [1920, [264, 560, 1078], [264, 560, 1078], [264, 560, 1078]],
  ];
  for (const [windowWidth, narrow, usual, wide] of cases) {
    assert.deepStrictEqual(panes(windowWidth, 4), narrow, `${windowWidth}`);
    assert.deepStrictEqual(
      panes(windowWidth, USUAL_CELL),
      usual,
      `${windowWidth}`,
    );
    assert.deepStrictEqual(panes(windowWidth, 9.6), wide, `${windowWidth}`);
  }
});

test("no stored width makes the Control view narrower than 375 pixels, or than 80 unscaled columns where those are narrower, as before", function () {
  for (const cellWidth of [4, USUAL_CELL, 9.6]) {
    const measured = measures({ cellWidth });
    const unscaled = measured.frameSides + Math.round(80 * cellWidth);
    for (let windowWidth = 900; windowWidth <= 2000; windowWidth++) {
      const sessions = allPanesFit(windowWidth, measured)
        ? sessionsRoom(measured, windowWidth, true)!.max
        : null;
      const room = halves(measured, windowWidth, sessions)!;
      const control = room.span - room.max;
      assert.ok(
        control >= Math.min(375, unscaled),
        `${control} at ${windowWidth} with a cell of ${cellWidth}`,
      );
    }
  }
});

test("the safe areas at the sides are taken from the Overview and the sessions list before the Control view goes below its least width", function () {
  const measured = measures({ insets: 118 });
  for (let windowWidth = 932; windowWidth <= 2000; windowWidth++) {
    const sessions = allPanesFit(windowWidth, measured)
      ? sessionsRoom(measured, windowWidth, true)!.max
      : null;
    const room = halves(measured, windowWidth, sessions)!;
    assert.ok(room.span - room.max >= 375, `at ${windowWidth}`);
  }
  assert.strictEqual(allPanesFit(1009 + 118, measured), true);
  assert.strictEqual(allPanesFit(1008 + 118, measured), false);
});

test("while no cell is measured the Control view is given 375 pixels", function () {
  assert.strictEqual(allPanesFit(1009, without("cellWidth")), true);
  assert.strictEqual(allPanesFit(1008, without("cellWidth")), false);
  assert.strictEqual(
    halves(measures({ cellWidth: 0 }), 1133, 236)!.standard,
    500,
  );
});

test("the panes do not fit while the width of a handle is unknown", function () {
  assert.strictEqual(allPanesFit(1920, without("handle")), false);
  assert.strictEqual(allPanesFit(1920, undefined), false);
});

test("the halves are unknown when the width of a handle, of a rail or of the window is", function () {
  assert.strictEqual(halves(undefined, 1400, 264), null);
  for (const name of ["handle", "rail"] as const) {
    assert.strictEqual(halves(without(name), 1400, 264), null, name);
    for (const bad of [NaN, Infinity, -1, malformed<number>("9")]) {
      assert.strictEqual(
        halves(measures({ [name]: bad }), 1400, 264),
        null,
        `${name} ${bad}`,
      );
    }
  }
  for (const bad of [NaN, Infinity, undefined, null, "1400"]) {
    assert.strictEqual(halves(PAGE, malformed(bad), 264), null, String(bad));
  }
});

/* 1118 pixels, of which the Overview has 470 without a split. */
const ROOM = halves(PAGE, 1400, 264)!;

/* The narrowest window with all panes. */
const TIGHT_ROOM = halves(PAGE, 1009, 236)!;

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

test("a split is the Overview half's share of the width, held within the limits", function () {
  assert.strictEqual(overviewWidth(0.5, ROOM), 559);
  assert.strictEqual(overviewWidth(0.4, ROOM), 447);
  assert.strictEqual(overviewWidth(0.1, ROOM), 380);
  assert.strictEqual(overviewWidth(0.9, ROOM), 743);
});

test("at the narrowest window with all panes any split gives 380 pixels", function () {
  for (let split = 0.01; split < 1; split += 0.01) {
    assert.strictEqual(overviewWidth(split, TIGHT_ROOM), 380, String(split));
  }
});

test("a split gives its width again after a narrower window has held it back", function () {
  const split = readSplit(splitText(550, ROOM));
  assert.strictEqual(overviewWidth(split, ROOM), 550);
  assert.strictEqual(overviewWidth(split, TIGHT_ROOM), 380);
  assert.strictEqual(overviewWidth(split, halves(PAGE, 1400, 264)!), 550);
});

test("a split is stored with four digits", function () {
  assert.strictEqual(splitText(470, ROOM), "0.4204");
  assert.strictEqual(splitText(559, ROOM), "0.5000");
});

test("every width within the limits comes back from its stored split", function () {
  for (const windowWidth of [1133, 1400, 1920, 3840]) {
    const room = halves(PAGE, windowWidth, 236)!;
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
  assert.strictEqual(clampOverview(500.4, ROOM), 500);
  assert.strictEqual(clampOverview(500.5, ROOM), 501);
  assert.strictEqual(clampOverview(-20, ROOM), 380);
  assert.strictEqual(clampOverview(5000, ROOM), 743);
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
    ROOM,
  );
}

test("the left and right arrows move the divider 16 pixels, and 80 with Shift", function () {
  const shift = { shiftKey: true };
  assert.deepStrictEqual(press("ArrowLeft", 470), { width: 454 });
  assert.deepStrictEqual(press("ArrowRight", 470), { width: 486 });
  assert.deepStrictEqual(press("ArrowLeft", 470, shift), { width: 390 });
  assert.deepStrictEqual(press("ArrowRight", 470, shift), { width: 550 });
});

test("an arrow stops the divider at its limits", function () {
  for (const shiftKey of [false, true]) {
    const held = { shiftKey: shiftKey };
    assert.deepStrictEqual(press("ArrowLeft", 385, held), { width: 380 });
    assert.deepStrictEqual(press("ArrowLeft", 380, held), { width: 380 });
    assert.deepStrictEqual(press("ArrowRight", 738, held), { width: 743 });
    assert.deepStrictEqual(press("ArrowRight", 743, held), { width: 743 });
  }
});

test("Home and End move the divider to its limits and Enter resets it, with or without Shift", function () {
  for (const shiftKey of [false, true]) {
    const held = { shiftKey: shiftKey };
    assert.deepStrictEqual(press("Home", 470, held), { width: 380 });
    assert.deepStrictEqual(press("End", 470, held), { width: 743 });
    assert.deepStrictEqual(press("Enter", 470, held), { reset: true });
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
  assert.deepStrictEqual(separatorValues(470, ROOM, 97), {
    now: 42,
    min: 34,
    max: 66,
    text: "Reading view 42%, terminal 97 columns",
  });
  assert.deepStrictEqual(separatorValues(470, ROOM, null), {
    now: 42,
    min: 34,
    max: 66,
    text: "Reading view 42%",
  });
});

/* A window, the width of its sessions list, and what its halves share: the width, the Overview's
   greatest and default widths, and the greatest width as a percentage. */
const WINDOWS = [
  [1133, 236, 879, 504, 380, 57],
  [1400, 264, 1118, 743, 470, 66],
  [2000, 264, 1718, 1343, 560, 78],
] as const;

test("the Overview can be made as wide as leaves the Control view 375 pixels, and is no wider by default", function () {
  for (const [windowWidth, sessions, span, max, standard, share] of WINDOWS) {
    const room = halves(PAGE, windowWidth, sessions)!;
    const at = `${windowWidth}`;
    assert.deepStrictEqual(room, { span, min: 380, max, standard }, at);
    assert.strictEqual(span - overviewWidth(0.95, room), 375, at);
    assert.strictEqual(clampOverview(5000, room), max, at);
    assert.strictEqual(separatorValues(max, room, null).max, share, at);
    const key = (name: string, width: number) =>
      dividerKey(
        {
          key: name,
          shiftKey: false,
          ctrlKey: false,
          altKey: false,
          metaKey: false,
        },
        width,
        room,
      );
    assert.deepStrictEqual(key("ArrowRight", max - 10), { width: max }, at);
    assert.deepStrictEqual(key("ArrowRight", max), { width: max }, at);
    assert.deepStrictEqual(key("End", standard), { width: max }, at);
    assert.deepStrictEqual(key("Home", max), { width: 380 }, at);
    assert.deepStrictEqual(key("Enter", max), { reset: true }, at);
  }
});

test("a split made in a wide window is held within the limits of a narrower one", function () {
  const wide = halves(PAGE, 2000, 264)!;
  const narrow = halves(PAGE, 1133, 236)!;
  const split = readSplit(splitText(wide.max, wide));
  assert.strictEqual(overviewWidth(split, narrow), narrow.max);
  assert.strictEqual(overviewWidth(split, wide), wide.max);
});

test("a terminal whose 80 columns need under 375 pixels leaves the Overview the rest", function () {
  const room = halves(measures({ cellWidth: 4 }), 1400, 264)!;
  assert.strictEqual(room.span - room.max, 344);
});

test("the sessions list is between 184 and 360 pixels wide", function () {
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

test("beside a Control view the sessions list leaves that 375 pixels and the Overview 380", function () {
  const cases = [
    [1009, 236, 236],
    [1010, 237, 236],
    [1132, 359, 236],
    [1133, 360, 236],
    [1299, 360, 236],
    [1300, 360, 264],
    [1920, 360, 264],
  ];
  for (const [windowWidth, max, standard] of cases) {
    assert.deepStrictEqual(
      sessionsRoom(PAGE, windowWidth, true),
      { min: 184, max, standard },
      `${windowWidth}`,
    );
  }
});

test("without a Control view beside it the sessions list has its whole range in every window with panes", function () {
  for (const [windowWidth, standard] of [
    [900, 236],
    [1299, 236],
    [1300, 264],
  ]) {
    assert.deepStrictEqual(
      sessionsRoom(PAGE, windowWidth, false),
      { min: 184, max: 360, standard },
      `${windowWidth}`,
    );
  }
});

test("the room of the sessions list is whole pixels", function () {
  assert.strictEqual(
    sessionsRoom(measures({ handle: 9.25 }), 1010, true)!.max,
    236,
  );
});

test("the room of the sessions list is unknown when the width of the window or of a handle is", function () {
  assert.strictEqual(sessionsRoom(undefined, 1440, true), null);
  assert.strictEqual(sessionsRoom(PAGE, NaN, true), null);
  assert.strictEqual(sessionsRoom(without("handle"), 1440, true), null);
});

test("a stored width of the sessions list is held within the limits, and shown again in a window with room for it", function () {
  const room = sessionsRoom(PAGE, 1440, true)!;
  assert.strictEqual(sessionsWidth(null, room), 264);
  assert.strictEqual(sessionsWidth(183, room), 184);
  assert.strictEqual(sessionsWidth(184, room), 184);
  assert.strictEqual(sessionsWidth(360, room), 360);
  assert.strictEqual(sessionsWidth(361, room), 360);
  const stored = readSessionsWidth(sessionsText(340));
  const shownAt = (windowWidth: number) =>
    sessionsWidth(stored, sessionsRoom(PAGE, windowWidth, true)!);
  assert.strictEqual(shownAt(1100), 327);
  assert.strictEqual(shownAt(1680), 340);
});

test("the keys of the sessions list's divider move it by 16 or 80 pixels, to its limits and back to the default", function () {
  const room = sessionsRoom(PAGE, 1440, true)!;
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
  assert.deepStrictEqual(sessionsValues(248, sessionsRoom(PAGE, 1440, true)!), {
    now: 248,
    min: 184,
    max: 360,
    text: "Sessions list 248 pixels",
  });
});

test("the panes stand side by side in a window from 900 pixels", function () {
  const cases: [number, Arrangement][] = [
    [375, "phone"],
    [899, "phone"],
    [900, "desk"],
    [1920, "desk"],
  ];
  for (const [windowWidth, expected] of cases)
    assert.strictEqual(
      arrangement(windowWidth, PAGE),
      expected,
      `${windowWidth}`,
    );
});

test("the panes stand side by side only where the safe areas leave room for a sessions rail, the narrowest Overview and the narrowest Control view", function () {
  const cases: [number, number, Arrangement][] = [
    [899, 0, "phone"],
    [900, 0, "desk"],
    [900, 88, "desk"],
    [900, 89, "phone"],
    [900, 118, "phone"],
    [929, 118, "phone"],
    [930, 118, "desk"],
    [932, 118, "desk"],
  ];
  for (const [windowWidth, insets, expected] of cases)
    assert.strictEqual(
      arrangement(windowWidth, measures({ insets })),
      expected,
      `${windowWidth} with ${insets}`,
    );
});

test("while the width of a rail or of a handle is unknown the window's width alone arranges the panes", function () {
  for (const measured of [
    null,
    { insets: 118 },
    { ...without("rail"), insets: 118 },
    { ...without("handle"), insets: 118 },
  ]) {
    assert.strictEqual(arrangement(899, measured), "phone");
    assert.strictEqual(arrangement(900, measured), "desk");
  }
});

/* What shows of a live session side by side, with room for all panes and none closed, as far as
   `changes` say nothing else: the panes that are open, and the rails. */
function shownOf(changes: Partial<ViewsInput>): string {
  const shown = views(
    Object.assign(
      {
        arrangement: "desk",
        state: "live",
        view: "overview",
        starting: false,
        terminalClosed: false,
        sessionsClosed: false,
        fits: true,
      },
      changes,
    ),
  );
  const names = ["overview", "control", "controlRail", "sessionsRail"] as const;
  return names.filter((name) => shown[name]).join(" ");
}

test("side by side a pane that is closed, or has no room, is a rail", function () {
  const cases: [Partial<ViewsInput>, string][] = [
    [{}, "overview control"],
    [{ terminalClosed: true }, "overview controlRail"],
    [{ sessionsClosed: true }, "overview control sessionsRail"],
    [
      { terminalClosed: true, sessionsClosed: true },
      "overview controlRail sessionsRail",
    ],
    [{ fits: false }, "overview control sessionsRail"],
    [{ fits: false, terminalClosed: true }, "overview controlRail"],
  ];
  for (const [changes, expected] of cases) {
    for (const view of ["overview", "control"] as const) {
      for (const whose of [
        { state: "live" },
        { state: "unlinked", starting: true },
      ] as const) {
        const input = { ...changes, ...whose, view };
        assert.strictEqual(shownOf(input), expected, JSON.stringify(input));
      }
    }
  }
});

test("side by side a session without a terminal to reach has neither a Control view nor its rail", function () {
  for (const state of ["ended", "unlinked", null] as const) {
    for (const terminalClosed of [false, true]) {
      for (const fits of [false, true]) {
        const input = { state, terminalClosed, fits };
        assert.strictEqual(shownOf(input), "overview", JSON.stringify(input));
      }
    }
    assert.strictEqual(
      shownOf({ state, sessionsClosed: true }),
      "overview sessionsRail",
      String(state),
    );
  }
});

test("one view at a time the selected view shows alone, and what is closed has no effect", function () {
  for (const closed of [false, true]) {
    const phone = (changes: Partial<ViewsInput>) =>
      shownOf({
        arrangement: "phone",
        terminalClosed: closed,
        sessionsClosed: closed,
        fits: false,
        ...changes,
      });
    for (const state of ["live", "ended", "unlinked"] as const) {
      assert.strictEqual(phone({ state, view: "control" }), "control");
      assert.strictEqual(phone({ state, view: "overview" }), "overview");
      assert.strictEqual(phone({ state, starting: true }), "control");
    }
    assert.strictEqual(phone({ state: null, view: "control" }), "overview");
  }
});

test('only the stored text "closed" closes a pane', function () {
  assert.strictEqual(readClosed("closed"), true);
  for (const text of [null, undefined, "", "open", "Closed", "closed ", true]) {
    assert.strictEqual(readClosed(malformed(text)), false, String(text));
  }
});

test("a pane that is opened or closed is remembered alone where the panes fit", function () {
  for (const controlReachable of [false, true]) {
    for (const open of [false, true]) {
      const press = { open, fits: true, controlReachable };
      assert.deepStrictEqual(paneChange({ pane: "control", ...press }), {
        terminalClosed: !open,
      });
      assert.deepStrictEqual(paneChange({ pane: "sessions", ...press }), {
        sessionsClosed: !open,
      });
    }
  }
});

test("without room for all panes the sessions list opens in the place of a Control view that can be closed", function () {
  const change = (changes: Partial<PanePress>) =>
    paneChange({
      pane: "sessions",
      open: true,
      fits: false,
      controlReachable: true,
      ...changes,
    });
  assert.deepStrictEqual(change({}), {
    sessionsClosed: false,
    terminalClosed: true,
  });
  assert.deepStrictEqual(change({ controlReachable: false }), {
    sessionsClosed: false,
  });
  assert.deepStrictEqual(change({ open: false }), { sessionsClosed: true });
  assert.deepStrictEqual(change({ pane: "control" }), {
    terminalClosed: false,
  });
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
        arrangement: "phone",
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

test("side by side the header stays full and the message box shows in either view, with a key row under a coarse pointer while the Control pane has the focus", function () {
  for (const view of ["control", "overview"] as const) {
    for (const keyboardOpen of [false, true]) {
      for (const controlFocused of [false, true]) {
        const input = {
          arrangement: "desk",
          view,
          terminal: true,
          keyboardOpen,
          controlFocused,
        } as const;
        assert.deepStrictEqual(parts(input), FINE_PARTS, JSON.stringify(input));
        assert.deepStrictEqual(
          parts({ ...input, finePointer: false }),
          { ...FINE_PARTS, keyRow: controlFocused, messageGrows: "focus" },
          JSON.stringify(input),
        );
      }
    }
  }
});

test("in a pane of a touch screen a keyboard that leaves little takes the key row from the message box but not from the terminal, and one that squeezes takes it from both", function () {
  const pane = {
    finePointer: false,
    arrangement: "desk",
    terminal: true,
    keyboardOpen: true,
  } as const;
  const elsewhere = parts(pane);
  const withKeys = { ...elsewhere, keyRow: true };
  const cases: [Partial<PartsInput>, typeof elsewhere][] = [
    [{ low: true }, elsewhere],
    [{ low: true, controlFocused: true }, withKeys],
    [{ low: true, controlFocused: true, messageFocused: true }, elsewhere],
    [{ squeezed: true, controlFocused: true }, elsewhere],
    [{ squeezed: true, controlFocused: true, messageFocused: true }, elsewhere],
  ];
  for (const [changes, expected] of cases)
    assert.deepStrictEqual(
      parts({ ...pane, ...changes }),
      expected,
      JSON.stringify(changes),
    );
});

test("one view at a time with a fine pointer, the Control view has the bar, no header and a message box", function () {
  assert.deepStrictEqual(parts({ view: "control", terminal: true }), {
    header: "none",
    bar: true,
    frame: true,
    keyRow: false,
    messageBox: true,
    messageGrows: "focus-or-text",
    form: "over",
  });
});

test("one view at a time with a fine pointer, the Overview has the bar, the full header and no message box", function () {
  assert.deepStrictEqual(parts({ view: "overview" }), {
    header: "full",
    bar: true,
    frame: true,
    keyRow: false,
    messageBox: false,
    messageGrows: "focus-or-text",
    form: "over",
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

test("one view at a time without a fine pointer, the Overview has the bar, the full header and no inputs", function () {
  assert.deepStrictEqual(parts({ finePointer: false, view: "overview" }), {
    header: "full",
    bar: true,
    frame: true,
    keyRow: false,
    messageBox: false,
    messageGrows: "focus",
    form: "over",
  });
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

test("one view at a time without a fine pointer, the Control view is compact with a bar, a key row and a message box", function () {
  assert.deepStrictEqual(parts({ finePointer: false, view: "control" }), {
    header: "none",
    bar: true,
    frame: true,
    keyRow: true,
    messageBox: true,
    messageGrows: "focus",
    form: "over",
  });
});

test("without a fine pointer, an open keyboard that leaves room changes nothing in the Control view", function () {
  for (const arrangement of ["phone", "desk"] as const) {
    for (const messageFocused of [false, true]) {
      const settings = { finePointer: false, arrangement, messageFocused };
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

test("a sheet typed in takes all that is seen under 360 pixels, and its foot scrolls with it under 220", function () {
  assert.strictEqual(sheetRoom(360), null);
  assert.strictEqual(sheetRoom(359), "short");
  assert.strictEqual(sheetRoom(220), "short");
  assert.strictEqual(sheetRoom(219), "scrolling-foot");
  assert.strictEqual(sheetRoom(malformed(undefined)), null);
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

test("the message box shows for a live session in the Control view, and beside the Overview, whatever the pointer and the keyboard, and never for a starting session", function () {
  for (const finePointer of [false, true]) {
    for (const arrangement of ["phone", "desk"] as const) {
      for (const view of ["control", "overview"] as const) {
        for (const keyboardOpen of [false, true]) {
          for (const starting of [false, true]) {
            const settings = {
              finePointer: finePointer,
              arrangement: arrangement,
              view: view,
              keyboardOpen: keyboardOpen,
              starting: starting,
            };
            assert.strictEqual(
              parts(settings).messageBox,
              !starting && (view === "control" || arrangement === "desk"),
              JSON.stringify(settings),
            );
          }
        }
      }
    }
  }
});

test("a starting session has the parts of the Control view in that arrangement and with that pointer, without the message box", function () {
  const cases: Partial<PartsInput>[] = [
    { finePointer: true, arrangement: "desk" },
    { finePointer: true, arrangement: "phone" },
    { finePointer: false, arrangement: "phone" },
    { finePointer: false, arrangement: "desk" },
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

test("a starting session with a fine pointer has the full header side by side and the bar one view at a time, no key row, and no message box", function () {
  assert.deepStrictEqual(
    parts({ arrangement: "desk", terminal: true, starting: true }),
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
    header: "none",
    bar: true,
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

test("side by side the start form opens over a page that shows a terminal, and is part of one that shows none", function () {
  for (const finePointer of [false, true]) {
    for (const view of ["control", "overview"] as const) {
      const form = (changes: Partial<PartsInput>) =>
        parts({ arrangement: "desk", finePointer, view, ...changes }).form;
      assert.strictEqual(form({ terminal: true }), "over");
      assert.strictEqual(form({ terminal: true, starting: true }), "over");
      assert.strictEqual(form({ terminal: false }), "block");
    }
  }
});

test("under the bar the start form opens over a page that shows no terminal", function () {
  const cases: Partial<PartsInput>[] = [
    { view: "overview" },
    { view: "control" },
    { finePointer: false, view: "overview" },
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
    keyScroll(box(50), { ...NO_MODIFIER, key, shiftKey }, 100);
  assert.strictEqual(by("ArrowDown"), 40);
  assert.strictEqual(by("ArrowUp"), -40);
  assert.strictEqual(by("PageDown"), 87.5);
  assert.strictEqual(by("PageUp"), -87.5);
  assert.strictEqual(by(" "), 87.5);
  assert.strictEqual(by(" ", true), -87.5);
  assert.strictEqual(by("Home"), -50);
  assert.strictEqual(by("End"), 150);
});

test("a page is what is seen of the box, while its end stays the end of what it holds", function () {
  const by = (key: string) => keyScroll(box(50), { ...NO_MODIFIER, key }, 40);
  assert.strictEqual(by("PageDown"), 35);
  assert.strictEqual(by(" "), 35);
  assert.strictEqual(by("ArrowDown"), 40);
  assert.strictEqual(by("End"), 150);
});

test("no other key scrolls, nor one with Shift but Space", function () {
  const by = (key: string, shiftKey: boolean) =>
    keyScroll(box(50), { ...NO_MODIFIER, key, shiftKey }, 100);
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
      const distance = keyScroll(box(50), event, 100);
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

/* A phone's window of 390 x 844: the frame fills it, and the pane reaches from the bar at its head
   to its end, under the bar of the places. */
const WINDOW_FRAME = { top: 0, left: 0, width: 390, height: 844 };
const PANE = { top: 52, left: 0, width: 390, height: 792 };
const PLACES_ROOM = 76;

test("a sheet on a phone has the box above the bar of the places and covers the page down to the end of the frame", function () {
  const above = { ...PANE, height: 716 };
  for (const viewport of [null, { top: 0, height: 844, scale: 1 }])
    for (const pane of [PANE, above])
      assert.deepStrictEqual(
        sheetPlace({
          arrangement: "phone",
          pane,
          frame: WINDOW_FRAME,
          placesRoom: PLACES_ROOM,
          inUse: false,
          viewport,
        }),
        { box: above, lowerEdge: 844 },
      );
});

test("in a phone's window on its side the box of a sheet ends above the bar of the places as well", function () {
  const { box } = sheetPlace({
    arrangement: "phone",
    pane: { top: 52, left: 0, width: 844, height: 338 },
    frame: { top: 0, left: 0, width: 844, height: 390 },
    placesRoom: PLACES_ROOM,
    inUse: false,
    viewport: { top: 0, height: 390, scale: 1 },
  });
  assert.deepStrictEqual(box, { top: 52, left: 0, width: 844, height: 262 });
});

test("without the bar of the places a sheet has the whole pane", function () {
  assert.deepStrictEqual(
    sheetPlace({
      arrangement: "phone",
      pane: PANE,
      frame: WINDOW_FRAME,
      placesRoom: 0,
      inUse: false,
      viewport: null,
    }),
    { box: PANE, lowerEdge: 844 },
  );
});

test("a sheet over an open keyboard ends where the visible area does, wherever that has moved", function () {
  const place = (pane: typeof PANE, frame: typeof PANE) =>
    sheetPlace({
      arrangement: "phone",
      pane,
      frame,
      placesRoom: 0,
      inUse: true,
      viewport: { top: 120, height: 544, scale: 1 },
    });
  const paneAbove = { top: 172, left: 0, width: 390, height: 492 };
  const frameAbove = { top: 120, left: 0, width: 390, height: 544 };
  assert.deepStrictEqual(place(paneAbove, frameAbove), {
    box: paneAbove,
    lowerEdge: 664,
  });
  assert.deepStrictEqual(
    place(PANE, WINDOW_FRAME),
    { box: { top: 120, left: 0, width: 390, height: 544 }, lowerEdge: 664 },
    "a page that does not stand on the visible area yet",
  );
});

test("a sheet stands the same whether boxes are measured from the window or from a visible area that was moved down", function () {
  const viewport = { top: 260, height: 407, scale: 1 };
  /* As in a DOMRect, none of the values is the object's own. */
  const measured = (box: typeof PANE): typeof PANE => Object.create(box);
  const place = (measuredFrom: number) =>
    sheetPlace({
      arrangement: "phone",
      pane: measured({
        top: 312 - measuredFrom,
        left: 0,
        width: 375,
        height: 355,
      }),
      frame: measured({
        top: 260 - measuredFrom,
        left: 0,
        width: 375,
        height: 407,
      }),
      frameTop: 260,
      placesRoom: 0,
      inUse: true,
      viewport,
    });
  for (const measuredFrom of [0, viewport.top])
    assert.deepStrictEqual(place(measuredFrom), {
      box: { top: 312, left: 0, width: 375, height: 355 },
      lowerEdge: 667,
    });
});

test("the visible area begins where the document says, and never reaches past the window", function () {
  const top = (offsets: Partial<Parameters<typeof viewportTop>[0]>) =>
    viewportTop({
      offsetTop: 0,
      pageTop: 0,
      scrollY: 0,
      height: 407,
      windowHeight: 667,
      ...offsets,
    });
  assert.strictEqual(top({}), 0);
  assert.strictEqual(top({ offsetTop: 260, pageTop: 260 }), 260);
  assert.strictEqual(top({ offsetTop: 24, pageTop: 260 }), 260, "behind");
  assert.strictEqual(top({ pageTop: 300, scrollY: 200 }), 100, "scrolled");
  assert.strictEqual(top({ offsetTop: 90, pageTop: NaN }), 90, "unknown");
  assert.strictEqual(
    top({ offsetTop: 24, pageTop: 24, height: 667 }),
    0,
    "left over from a keyboard that has closed",
  );
});

test("a pane scrolls only for a field that is not in sight whole, together with its label", function () {
  const pane = { top: 100, bottom: 300 };
  const label = { top: 80, bottom: 96 };
  assert.strictEqual(
    scrollToField(pane, { top: 256, bottom: 300 }, null),
    0,
    "in sight",
  );
  assert.strictEqual(
    scrollToField(pane, { top: 256.4, bottom: 300.4 }, null),
    0,
    "a fraction past the end",
  );
  assert.strictEqual(scrollToField(pane, { top: 380, bottom: 420 }, null), 200);
  assert.strictEqual(
    scrollToField(pane, { top: 100, bottom: 144 }, label),
    -88,
    "for the label",
  );
  assert.strictEqual(
    scrollToField({ top: 100, bottom: 150 }, { top: 100, bottom: 144 }, label),
    0,
    "too low for both",
  );
});

test("a pinch cuts nothing from where a sheet stands", function () {
  for (const inUse of [true, false])
    assert.deepStrictEqual(
      sheetPlace({
        arrangement: "phone",
        pane: PANE,
        frame: WINDOW_FRAME,
        placesRoom: 0,
        inUse,
        viewport: { top: 200, height: 422, scale: 2 },
      }),
      { box: PANE, lowerEdge: 844 },
    );
});

test("a sheet beside other panes covers the page no further down than its own pane", function () {
  const pane = { top: 60, left: 300, width: 480, height: 700 };
  const place = (inUse: boolean) =>
    sheetPlace({
      arrangement: "desk",
      pane,
      frame: { top: 0, left: 0, width: 1180, height: 820 },
      placesRoom: 0,
      inUse,
      viewport: { top: 0, height: 500, scale: 1 },
    });
  assert.deepStrictEqual(place(false), { box: pane, lowerEdge: 760 });
  assert.deepStrictEqual(place(true), {
    box: { ...pane, height: 440 },
    lowerEdge: 500,
  });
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

test("the page frame follows the visible viewport on a phone and on a touch screen with panes, but not around panes with a mouse", function () {
  const follows = (arrangement: Arrangement, finePointer: boolean) =>
    frameFollows({ arrangement, finePointer });
  assert.strictEqual(follows("phone", false), true);
  assert.strictEqual(follows("phone", true), true);
  assert.strictEqual(follows("desk", false), true);
  assert.strictEqual(follows("desk", true), false);
});

test("a tablet's keyboard counts by what it leaves visible: one over the page lowers the frame, a floating one changes nothing", function () {
  const [width, height] = [1180, 820];
  const typedIn = (visibleHeight: number) => {
    const { open } = follow(null, [
      [settled(width, height, UNFOCUSED), false],
      [settled(width, height), false],
      [moving(width, visibleHeight), visibleHeight < height],
      [settled(width, visibleHeight), visibleHeight < height],
    ]);
    const viewport = { height: visibleHeight, offsetTop: 0, scale: 1 };
    return { open, frame: framePlace(true, viewport, height) };
  };
  assert.deepStrictEqual(typedIn(400), {
    open: true,
    frame: { top: 0, height: 400 },
  });
  assert.deepStrictEqual(typedIn(height), {
    open: false,
    frame: { top: 0, height },
  });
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
