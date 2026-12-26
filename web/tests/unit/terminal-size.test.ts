import assert from "node:assert";
import { test } from "vitest";

import * as TerminalSize from "../../src/rules/terminal-size.ts";
import type { Extent, FollowerPage, Size, SizeFrame, Timer } from "../../src/rules/terminal-size.ts";

const { MIN_COLUMNS, room, fit, leastHeight, Follower } = TerminalSize;

const SETTLE_MS = 250;
const BLUR_MS = 1000;
const FOCUS_HOLD_MS = 300;

const SIZE = { cols: 100, rows: 30 };
const OTHER_SIZE = { cols: 120, rows: 40 };

/* A clock the test moves by hand; a timer runs when the clock reaches its due time. */
function newClock() {
  let now = 0;
  let nextId = 1;
  const timers = new Map<Timer, { callback: () => void; due: number }>();
  return {
    setTimeout: function (callback: () => void, ms: number) {
      const id = nextId++;
      timers.set(id, { callback: callback, due: now + ms });
      return id;
    },
    clearTimeout: function (id: Timer) {
      timers.delete(id);
    },
    pending: function () {
      return timers.size;
    },
    advance: function (ms: number) {
      const target = now + ms;
      for (;;) {
        let nextId: Timer | null = null;
        for (const [id, timer] of timers) {
          if (
            timer.due <= target &&
            (nextId === null || timer.due < timers.get(nextId)!.due)
          ) {
            nextId = id;
          }
        }
        if (nextId === null) break;
        const timer = timers.get(nextId)!;
        timers.delete(nextId);
        now = timer.due;
        timer.callback();
      }
      now = target;
    },
  };
}

type SetupOptions = {
  measure?: Size | null;
  current?: Size | null;
  visible?: boolean;
  focused?: boolean;
  mayHaveSettled?: () => void;
};

type State = { measure: Size | null; current: Size | null; sendOk: boolean };

/* A follower on a page whose measured and current sizes the test sets, recording every frame the
   follower sends. */
function setup(options?: SetupOptions) {
  options = options || {};
  const clock = newClock();
  const state: State = {
    measure: options.measure === undefined ? SIZE : options.measure,
    current: options.current === undefined ? null : options.current,
    sendOk: true,
  };
  const sent: SizeFrame[] = [];
  const page: FollowerPage = {
    measure: function () {
      return state.measure;
    },
    current: function () {
      return state.current;
    },
    send: function (frame) {
      sent.push(frame);
      return state.sendOk;
    },
  };
  if (options.mayHaveSettled) page.mayHaveSettled = options.mayHaveSettled;
  const follower = new Follower(page, {
    visible: options.visible === undefined ? true : options.visible,
    focused: options.focused === undefined ? true : options.focused,
    settleMs: SETTLE_MS,
    blurMs: BLUR_MS,
    setTimeout: clock.setTimeout,
    clearTimeout: clock.clearTimeout,
  });
  return { follower: follower, state: state, sent: sent, clock: clock };
}

/* A connection whose first catch-up has ended with `isResponder`. */
function endCatchUp(t: ReturnType<typeof setup>, isResponder: boolean) {
  t.follower.connected();
  t.follower.resetApplied();
  t.follower.responderApplied(isResponder);
}

/* A connection whose first catch-up has ended with `isResponder` and whose settle has run out. */
function catchUp(t: ReturnType<typeof setup>, isResponder: boolean) {
  endCatchUp(t, isResponder);
  t.clock.advance(SETTLE_MS);
}

/* A page that owned the size and whose window lost the focus for longer than the blur time. */
function lostFocus() {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.follower.focused(false);
  t.clock.advance(BLUR_MS);
  assert.deepStrictEqual(t.sent, [RELEASE]);
  return t;
}

/* A page that owned the size, whose tab was hidden and whose window lost the focus for longer than
   the blur time. */
function hiddenAndLostFocus() {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.follower.visible(false);
  t.follower.focused(false);
  t.clock.advance(BLUR_MS + 1);
  assert.deepStrictEqual(t.sent, [RELEASE]);
  return t;
}

function fitFrame(size: Size) {
  return { type: "fit", cols: size.cols, rows: size.rows };
}

const RELEASE = { type: "release" };

/* The rules check their measures themselves, so a room or cell without one of its sides is handed
   over as if it were whole. */
function incomplete(extent: Partial<Extent>) {
  return extent as unknown as Extent;
}

test("fit counts the columns and rows a wide room holds", function () {
  assert.deepStrictEqual(
    fit({ width: 1000, height: 500 }, { width: 10, height: 20 }),
    { cols: 100, rows: 25 },
  );
  assert.deepStrictEqual(
    fit({ width: 1005, height: 519 }, { width: 10, height: 20 }),
    { cols: 100, rows: 25 },
  );
});

test("fit gives a room narrower than the minimum the minimum columns and counts the rows at the scale", function () {
  assert.strictEqual(MIN_COLUMNS, 60);
  // 30 columns would fit; 60 are shown at half scale, so a cell is 10 pixels tall and 40 rows fit.
  assert.deepStrictEqual(
    fit({ width: 300, height: 400 }, { width: 10, height: 20 }),
    { cols: 60, rows: 40 },
  );
  assert.deepStrictEqual(
    fit({ width: 600, height: 400 }, { width: 10, height: 20 }),
    { cols: 60, rows: 20 },
  );
});

test("fit returns the largest column count whose rounded drawn width fits a fractional character width", function () {
  for (const width of [8.43, 7.8, 9.6015625]) {
    for (const roomWidth of [700, 1000, 1457, 1458, 1459, 1460, 1700]) {
      const { cols } = fit({ width: roomWidth, height: 900 }, { width, height: 20 })!;
      assert.ok(Math.round(cols * width) <= roomWidth, `${cols} columns of ${width} overflow ${roomWidth}`);
      assert.ok(Math.round((cols + 1) * width) > roomWidth, `${cols + 1} columns of ${width} fit ${roomWidth}`);
    }
  }
  // 1458 / 8.43 is 172.9, but 173 columns draw round(1458.39) = 1458 pixels.
  assert.strictEqual(fit({ width: 1458, height: 900 }, { width: 8.43, height: 20 })!.cols, 173);
});

test("fit counts the rows below the minimum from the rounded width of the minimum columns", function () {
  // 60 columns of 8.43 draw round(505.8) = 506 pixels, so 300 pixels scale them by 300 / 506 and
  // 344 pixels hold 29 rows of 20; the unrounded 505.8 would give 28.
  assert.deepStrictEqual(
    fit({ width: 300, height: 344 }, { width: 8.43, height: 20 }),
    { cols: 60, rows: 29 },
  );
  // 60 columns of 9.6015625 draw round(576.09) = 576 pixels; the unrounded width would give 53.
  assert.deepStrictEqual(
    fit({ width: 300, height: 552 }, { width: 9.6015625, height: 20 }),
    { cols: 60, rows: 52 },
  );
});

test("fit keeps at least 5 rows and at most 1000 columns and rows", function () {
  assert.deepStrictEqual(
    fit({ width: 1000, height: 50 }, { width: 10, height: 20 }),
    { cols: 100, rows: 5 },
  );
  assert.deepStrictEqual(
    fit({ width: 20000, height: 500 }, { width: 10, height: 20 }),
    { cols: 1000, rows: 25 },
  );
  assert.deepStrictEqual(
    fit({ width: 1000, height: 30000 }, { width: 10, height: 20 }),
    { cols: 100, rows: 1000 },
  );
});

test("fit is null for a measure that is zero, negative, not finite or missing", function () {
  const room = { width: 1000, height: 500 };
  const cell = { width: 10, height: 20 };
  assert.strictEqual(fit({ width: 0, height: 500 }, cell), null);
  assert.strictEqual(fit({ width: -1, height: 500 }, cell), null);
  assert.strictEqual(fit({ width: 1000, height: -500 }, cell), null);
  assert.strictEqual(fit(room, { width: 0, height: 20 }), null);
  assert.strictEqual(fit(room, { width: 10, height: 0 }), null);
  assert.strictEqual(fit(room, { width: -10, height: 20 }), null);
  assert.strictEqual(fit(room, { width: 10, height: -20 }), null);
  assert.strictEqual(fit({ width: NaN, height: 500 }, cell), null);
  assert.strictEqual(fit({ width: 1000, height: Infinity }, cell), null);
  assert.strictEqual(fit(room, { width: NaN, height: 20 }), null);
  assert.strictEqual(fit(room, { width: 10, height: Infinity }), null);
  assert.strictEqual(fit(incomplete({ width: 1000 }), cell), null);
  assert.strictEqual(fit(room, incomplete({ height: 20 })), null);
  assert.strictEqual(fit(undefined, cell), null);
  assert.strictEqual(fit(room, null), null);
});

test("fit gives the minimum rows to a room of no height and still refuses a negative one", function () {
  const cell = { width: 10, height: 20 };
  assert.deepStrictEqual(fit({ width: 1000, height: 0 }, cell), { cols: 100, rows: 5 });
  assert.strictEqual(fit({ width: 1000, height: -1 }, cell), null);
  assert.strictEqual(fit({ width: 0, height: 0 }, cell), null);
});

test("the least height is five rows at the scale the terminal is shown at", function () {
  const cell = { width: 10, height: 20 };
  assert.strictEqual(leastHeight({ width: 1000, height: 500 }, cell), 100);
  assert.strictEqual(leastHeight({ width: 600, height: 500 }, cell), 100);
  // 60 columns are shown at half scale.
  assert.strictEqual(leastHeight({ width: 300, height: 500 }, cell), 50);
  assert.strictEqual(leastHeight({ width: 300, height: 0 }, cell), 50);
});

test("a room of the least height fits 5 rows, and one of twice that height 10", function () {
  const cell = { width: 7.8, height: 18 };
  for (const width of [320, 375, 390, 667, 844]) {
    const least = leastHeight({ width, height: 500 }, cell)!;
    assert.strictEqual(fit({ width, height: least }, cell)!.rows, 5, `${width} wide`);
    assert.strictEqual(fit({ width, height: 2 * least }, cell)!.rows, 10, `${width} wide, twice`);
  }
});

test("the least height is null for a room or a cell that fit refuses", function () {
  const room = { width: 1000, height: 500 };
  const cell = { width: 10, height: 20 };
  assert.strictEqual(leastHeight(null, cell), null);
  assert.strictEqual(leastHeight(room, null), null);
  assert.strictEqual(leastHeight({ width: 0, height: 500 }, cell), null);
  assert.strictEqual(leastHeight({ width: 1000, height: -1 }, cell), null);
  assert.strictEqual(leastHeight(room, { width: 0, height: 20 }), null);
  assert.strictEqual(leastHeight(room, { width: 10, height: NaN }), null);
});

const BAND = {
  width: 800,
  viewportTop: 0,
  viewportHeight: 600,
  frameTop: 100,
  below: 50,
  frameBorders: 2,
  framePadding: 8,
};

test("room is the visible band below the frame less what is held below it, the borders and the padding", function () {
  assert.deepStrictEqual(room(BAND), { width: 800, height: 440 });
});

test("room has no floor in pixels", function () {
  const small = room({ ...BAND, viewportHeight: 190 });
  assert.deepStrictEqual(small, { width: 800, height: 30 });
  assert.strictEqual(fit(small, { width: 10, height: 20 })!.rows, 5);

  const hidden = room({ ...BAND, frameTop: 700 });
  assert.deepStrictEqual(hidden, { width: 800, height: 0 });
  assert.strictEqual(fit(hidden, { width: 10, height: 20 })!.rows, 5);
});

test("room counts the visible band from where the visible viewport is scrolled to", function () {
  assert.strictEqual(room({ ...BAND, viewportTop: 120, frameTop: 220 })!.height, 440);
});

test("room rounds the height down to whole pixels", function () {
  assert.strictEqual(room({ ...BAND, viewportHeight: 600.9 })!.height, 440);
});

test("room keeps the last row of the terminal above the key row as the keyboard opens", function () {
  const cell = { width: 7.8, height: 18 };
  const scale = 375 / 468;
  const phone = { width: 375, viewportTop: 0, frameTop: 44, below: 60, frameBorders: 2, framePadding: 4 };
  const rowsWith = function (viewportHeight: number, viewportTop: number, frameTop: number) {
    const measures = { ...phone, viewportTop, viewportHeight, frameTop };
    const { rows } = fit(room(measures), cell)!;
    const lastRowBottom = frameTop + measures.frameBorders + measures.framePadding + rows * cell.height * scale;
    assert.ok(
      lastRowBottom <= viewportTop + viewportHeight - measures.below,
      `${rows} rows end at ${lastRowBottom} in a viewport of ${viewportHeight} at ${viewportTop}`,
    );
    return rows;
  };

  const closed = rowsWith(548, 0, 44);
  const open = rowsWith(288, 0, 44);
  assert.ok(closed > open, `${closed} rows with the keyboard closed, ${open} open`);
  assert.strictEqual(rowsWith(548, 120, 164), closed);
  assert.strictEqual(rowsWith(288, 120, 164), open);
});

test("room is null for a measure that is not finite, not positive where it must be, negative or missing", function () {
  assert.strictEqual(room(undefined), null);
  assert.strictEqual(room(null), null);
  for (const key of Object.keys(BAND)) {
    assert.strictEqual(room({ ...BAND, [key]: NaN }), null, `${key} NaN`);
    assert.strictEqual(room({ ...BAND, [key]: Infinity }), null, `${key} Infinity`);
    assert.strictEqual(room({ ...BAND, [key]: undefined }), null, `${key} missing`);
  }
  assert.strictEqual(room({ ...BAND, width: 0 }), null);
  assert.strictEqual(room({ ...BAND, width: -1 }), null);
  assert.strictEqual(room({ ...BAND, viewportHeight: 0 }), null);
  assert.strictEqual(room({ ...BAND, viewportHeight: -5 }), null);
  assert.strictEqual(room({ ...BAND, below: -1 }), null);
  assert.strictEqual(room({ ...BAND, frameBorders: -1 }), null);
  assert.strictEqual(room({ ...BAND, framePadding: -1 }), null);
  assert.deepStrictEqual(room({ ...BAND, below: 0, frameBorders: 0, framePadding: 0 }), { width: 800, height: 500 });
});

test("nothing is sent before the first catch-up ends, and one fit the settle time after it ends on an active page", function () {
  const t = setup();
  t.follower.connected();
  t.follower.used();
  t.follower.roomChanged();
  t.clock.advance(SETTLE_MS);
  t.follower.visible(false);
  t.follower.visible(true);
  t.follower.focused(false);
  t.clock.advance(BLUR_MS);
  t.follower.focused(true);
  t.follower.resetApplied();
  t.follower.used();
  assert.deepStrictEqual(t.sent, []);

  t.follower.responderApplied(false);
  t.clock.advance(SETTLE_MS - 1);
  assert.deepStrictEqual(t.sent, []);
  t.clock.advance(1);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
  t.clock.advance(10 * BLUR_MS);
  assert.strictEqual(t.sent.length, 1);
});

test("a room change within the settle after a catch-up sends the one fit the settle time after the change, at the new size", function () {
  const t = setup();
  endCatchUp(t, false);
  t.clock.advance(200);
  t.state.measure = OTHER_SIZE;
  t.follower.roomChanged();
  t.clock.advance(SETTLE_MS - 1);
  assert.deepStrictEqual(t.sent, []);
  t.clock.advance(1);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE)]);
  t.clock.advance(10 * BLUR_MS);
  assert.strictEqual(t.sent.length, 1);
});

test("the settle after a catch-up sends a fit on a page that is the responder at another size", function () {
  const t = setup({ current: OTHER_SIZE });
  endCatchUp(t, true);
  assert.deepStrictEqual(t.sent, []);
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
});

test("a page that becomes active within the settle after a catch-up sends its one fit when the settle runs out", function () {
  const t = setup({ visible: false });
  endCatchUp(t, false);
  t.follower.visible(true);
  assert.deepStrictEqual(t.sent, []);
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
});

test("use within the settle after a catch-up sends a fit at once and nothing when the settle runs out", function () {
  const t = setup();
  endCatchUp(t, false);
  t.follower.used();
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
});

test("a disconnect within the settle after a catch-up sends nothing", function () {
  const t = setup();
  endCatchUp(t, false);
  t.follower.disconnected();
  t.clock.advance(10 * SETTLE_MS);
  assert.deepStrictEqual(t.sent, []);
  assert.strictEqual(t.clock.pending(), 0);
});

test("a page opened with the focus sends one fit the settle time after its first catch-up, with no focus hold", function () {
  const t = setup({ focused: true });
  endCatchUp(t, false);
  assert.strictEqual(t.clock.pending(), 1);
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
  assert.strictEqual(t.clock.pending(), 0);
});

test("a focus back after a counted loss sends one fit once held for the focus hold time", function () {
  const t = lostFocus();
  t.follower.focused(true);
  t.clock.advance(FOCUS_HOLD_MS - 1);
  assert.deepStrictEqual(t.sent, [RELEASE]);
  t.clock.advance(1);
  assert.deepStrictEqual(t.sent, [RELEASE, fitFrame(SIZE)]);
  t.clock.advance(10 * BLUR_MS);
  assert.strictEqual(t.sent.length, 2);
});

test("a focus right after the tab is shown again sends one fit at once", function () {
  const t = hiddenAndLostFocus();
  t.follower.visible(true);
  t.clock.advance(5);
  t.follower.focused(true);
  assert.deepStrictEqual(t.sent, [RELEASE, fitFrame(SIZE)]);
  t.clock.advance(10 * BLUR_MS);
  assert.deepStrictEqual(t.sent, [RELEASE, fitFrame(SIZE)]);
  assert.strictEqual(t.clock.pending(), 0);
});

test("a focus later than the focus hold time after the tab is shown again is held for the focus hold time", function () {
  const t = hiddenAndLostFocus();
  t.follower.visible(true);
  t.clock.advance(FOCUS_HOLD_MS + 1);
  t.follower.focused(true);
  t.clock.advance(FOCUS_HOLD_MS - 1);
  assert.deepStrictEqual(t.sent, [RELEASE]);
  t.clock.advance(1);
  assert.deepStrictEqual(t.sent, [RELEASE, fitFrame(SIZE)]);
  t.clock.advance(10 * BLUR_MS);
  assert.strictEqual(t.sent.length, 2);
});

test("a tab shown again with no focus sends nothing and leaves no timer", function () {
  const t = hiddenAndLostFocus();
  t.follower.visible(true);
  assert.strictEqual(t.follower.active(), false);
  t.clock.advance(FOCUS_HOLD_MS);
  assert.deepStrictEqual(t.sent, [RELEASE]);
  assert.strictEqual(t.clock.pending(), 0);
});

test("a tab hidden again within the focus hold time takes nothing from a focus after it", function () {
  const t = hiddenAndLostFocus();
  t.follower.visible(true);
  t.follower.visible(false);
  t.follower.focused(true);
  t.clock.advance(10 * BLUR_MS);
  assert.deepStrictEqual(t.sent, [RELEASE]);
  assert.strictEqual(t.follower.active(), false);
});

test("a tab shown again within the settle after a catch-up sends its one fit when the settle runs out", function () {
  const t = setup({ visible: false, focused: false });
  endCatchUp(t, false);
  t.follower.visible(true);
  t.follower.focused(true);
  assert.deepStrictEqual(t.sent, []);
  assert.strictEqual(t.follower.active(), true);
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
  t.clock.advance(10 * BLUR_MS);
  assert.strictEqual(t.sent.length, 1);
});

test("a focus back after a counted loss and lost again within the focus hold time sends nothing", function () {
  const t = lostFocus();
  t.follower.focused(true);
  t.clock.advance(100);
  t.follower.focused(false);
  t.clock.advance(10 * BLUR_MS);
  assert.deepStrictEqual(t.sent, [RELEASE]);
  assert.strictEqual(t.follower.active(), false);
});

test("use within the focus hold time sends one fit at once and nothing when the hold would end", function () {
  const t = lostFocus();
  t.follower.focused(true);
  t.clock.advance(100);
  t.follower.used();
  assert.deepStrictEqual(t.sent, [RELEASE, fitFrame(SIZE)]);
  t.clock.advance(10 * BLUR_MS);
  assert.deepStrictEqual(t.sent, [RELEASE, fitFrame(SIZE)]);
});

test("a focus back after a loss shorter than the blur time starts no hold and sends nothing", function () {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.follower.focused(false);
  t.clock.advance(BLUR_MS - 1);
  t.follower.focused(true);
  assert.strictEqual(t.clock.pending(), 0);
  assert.strictEqual(t.follower.active(), true);
  t.clock.advance(10 * BLUR_MS);
  assert.deepStrictEqual(t.sent, []);
});

test("a catch-up that ends on an inactive page sends nothing, and becoming active then sends one fit", function () {
  const t = setup({ visible: false });
  catchUp(t, false);
  assert.deepStrictEqual(t.sent, []);

  t.follower.visible(true);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
});

test("a catch-up that ends while the window has no focus sends nothing until the focus is back", function () {
  const t = setup({ focused: false });
  catchUp(t, false);
  assert.deepStrictEqual(t.sent, []);

  t.follower.focused(true);
  t.clock.advance(FOCUS_HOLD_MS);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
});

test("a responder change outside a catch-up sends nothing, also on an active page", function () {
  const t = setup({ measure: null });
  catchUp(t, false);
  t.state.measure = OTHER_SIZE;
  assert.strictEqual(t.follower.active(), true);

  t.follower.responderApplied(false);
  t.follower.responderApplied(true);
  t.follower.responderApplied(false);
  assert.deepStrictEqual(t.sent, []);
});

test("a page that is the responder at the measured size sends nothing on activation, use or catch-up", function () {
  const t = setup({ visible: false, current: SIZE });
  catchUp(t, true);
  t.follower.visible(true);
  t.follower.used();
  t.follower.resetApplied();
  t.follower.responderApplied(true);
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, []);
});

test("a page that is the responder at another size than the measured one sends a fit on a catch-up", function () {
  const t = setup({ current: OTHER_SIZE });
  catchUp(t, true);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
});

test("a page that is the responder at another size than the measured one sends a fit on activation", function () {
  const t = setup({ visible: false, current: OTHER_SIZE });
  catchUp(t, true);
  assert.deepStrictEqual(t.sent, []);
  t.follower.visible(true);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
});

test("a page that is the responder at another size than the measured one sends a fit on use", function () {
  const t = setup({ measure: null, current: OTHER_SIZE });
  catchUp(t, true);
  t.state.measure = SIZE;
  t.follower.used();
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
});

test("a use within the blur time after a loss of focus keeps the size", function () {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.follower.focused(false);
  t.clock.advance(300);
  t.state.measure = OTHER_SIZE;
  t.follower.used();
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE)]);
  t.clock.advance(10 * BLUR_MS);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE)]);
  assert.strictEqual(t.follower.active(), true);
  assert.strictEqual(t.clock.pending(), 0);

  const unchanged = setup({ current: SIZE });
  catchUp(unchanged, true);
  unchanged.follower.focused(false);
  unchanged.clock.advance(300);
  unchanged.follower.used();
  assert.strictEqual(unchanged.clock.pending(), 0);
  unchanged.clock.advance(10 * BLUR_MS);
  assert.deepStrictEqual(unchanged.sent, []);
});

test("a loss of focus after a use is waited out in full, whatever was left of an earlier one", function () {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.follower.focused(false);
  t.clock.advance(300);
  t.follower.used();
  t.clock.advance(200);
  t.follower.focused(false);
  t.clock.advance(BLUR_MS - 1);
  assert.deepStrictEqual(t.sent, []);
  t.clock.advance(1);
  assert.deepStrictEqual(t.sent, [RELEASE]);
});

test("use on an active page that is not the responder sends one fit until it is answered", function () {
  const t = setup({ measure: null });
  catchUp(t, false);
  t.state.measure = SIZE;

  t.follower.used();
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
  t.follower.used();
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);

  // Someone else was given the size, so the page may ask again.
  t.follower.responderApplied(false);
  t.follower.used();
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE), fitFrame(SIZE)]);
});

test("use asks again for a size that differs from the one asked for", function () {
  const t = setup({ measure: null });
  catchUp(t, false);
  t.state.measure = SIZE;
  t.follower.used();
  t.state.measure = OTHER_SIZE;
  t.follower.used();
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE), fitFrame(OTHER_SIZE)]);
});

test("a fit that could not be sent is tried again on the next use", function () {
  const t = setup({ measure: null });
  catchUp(t, false);
  t.state.measure = SIZE;
  t.state.sendOk = false;
  t.follower.used();
  t.state.sendOk = true;
  t.follower.used();
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE), fitFrame(SIZE)]);
  t.follower.used();
  assert.strictEqual(t.sent.length, 2);
});

test("several room changes within the settle time send one fit, after the last", function () {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.state.measure = OTHER_SIZE;

  t.follower.roomChanged();
  t.clock.advance(100);
  t.follower.roomChanged();
  t.clock.advance(100);
  t.follower.roomChanged();
  t.clock.advance(SETTLE_MS - 1);
  assert.deepStrictEqual(t.sent, []);
  t.clock.advance(1);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE)]);
  t.clock.advance(10 * SETTLE_MS);
  assert.strictEqual(t.sent.length, 1);
});

test("a room change that leaves the measured size at the current one sends nothing", function () {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.follower.roomChanged();
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, []);
});

test("a room change on a page that is not the responder sends nothing", function () {
  const t = setup({ measure: null });
  catchUp(t, false);
  t.state.measure = OTHER_SIZE;
  t.follower.roomChanged();
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, []);
});

test("a room change on an inactive page sends nothing", function () {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.follower.visible(false);
  t.sent.length = 0;
  t.state.measure = OTHER_SIZE;

  t.follower.roomChanged();
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, []);
});

test("a room change that settles after the page became inactive sends nothing", function () {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.state.measure = OTHER_SIZE;
  t.follower.roomChanged();
  t.follower.visible(false);
  t.sent.length = 0;
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, []);
});

test("a short loss of focus sends nothing", function () {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.follower.focused(false);
  t.clock.advance(BLUR_MS - 1);
  assert.strictEqual(t.follower.active(), true);
  t.follower.focused(true);
  t.clock.advance(10 * BLUR_MS);
  assert.strictEqual(t.follower.active(), true);
  assert.deepStrictEqual(t.sent, []);
});

test("a loss of focus longer than the blur time releases the size, and the focus back takes it again", function () {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.follower.focused(false);
  t.clock.advance(BLUR_MS);
  assert.strictEqual(t.follower.active(), false);
  assert.deepStrictEqual(t.sent, [RELEASE]);

  // The page's terminal still has the size it measures, but it is not the responder any more.
  t.follower.focused(true);
  t.clock.advance(FOCUS_HOLD_MS);
  assert.deepStrictEqual(t.sent, [RELEASE, fitFrame(SIZE)]);
});

test("a hidden document releases the size at once", function () {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.follower.visible(false);
  assert.strictEqual(t.follower.active(), false);
  assert.deepStrictEqual(t.sent, [RELEASE]);

  t.follower.visible(false);
  t.follower.visible(false);
  assert.deepStrictEqual(t.sent, [RELEASE]);
});

test("a hidden document releases a size the page asked for and was not answered about", function () {
  const t = setup({ measure: null });
  catchUp(t, false);
  t.state.measure = SIZE;
  t.follower.used();
  t.sent.length = 0;

  t.follower.visible(false);
  assert.deepStrictEqual(t.sent, [RELEASE]);
});

test("a hidden document sends nothing when the page is neither the responder nor has asked", function () {
  const t = setup({ measure: null });
  catchUp(t, false);
  t.follower.visible(false);
  t.follower.visible(true);
  t.follower.focused(false);
  t.clock.advance(BLUR_MS);
  assert.deepStrictEqual(t.sent, []);
});

test("closing releases the size the page holds", function () {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.follower.close();
  assert.deepStrictEqual(t.sent, [RELEASE]);
  assert.strictEqual(t.follower.active(), false);
});

test("closing a page that holds no size sends nothing", function () {
  const t = setup({ measure: null });
  catchUp(t, false);
  t.follower.close();
  assert.deepStrictEqual(t.sent, []);
});

test("after closing nothing is sent and no timer fires", function () {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.state.measure = OTHER_SIZE;
  t.follower.roomChanged();
  t.follower.focused(false);
  assert.strictEqual(t.clock.pending(), 2);

  t.follower.close();
  assert.deepStrictEqual(t.sent, [RELEASE]);
  assert.strictEqual(t.clock.pending(), 0);

  t.clock.advance(10 * BLUR_MS);
  t.follower.close();
  t.follower.connected();
  t.follower.resetApplied();
  t.follower.responderApplied(false);
  t.follower.responderApplied(true);
  t.follower.visible(false);
  t.follower.visible(true);
  t.follower.focused(false);
  t.follower.focused(true);
  t.follower.roomChanged();
  t.follower.used();
  t.clock.advance(10 * BLUR_MS);
  assert.deepStrictEqual(t.sent, [RELEASE]);
  assert.strictEqual(t.clock.pending(), 0);
});

test("disconnecting resets the page: nothing is sent until the next catch-up ends", function () {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.state.measure = OTHER_SIZE;
  t.follower.roomChanged();

  t.follower.disconnected();
  t.clock.advance(SETTLE_MS);
  t.follower.used();
  t.follower.visible(false);
  t.follower.visible(true);
  t.follower.focused(false);
  t.clock.advance(BLUR_MS);
  t.follower.focused(true);
  assert.deepStrictEqual(t.sent, []);

  t.follower.connected();
  t.follower.used();
  t.follower.resetApplied();
  t.follower.used();
  assert.deepStrictEqual(t.sent, []);

  t.follower.responderApplied(false);
  assert.deepStrictEqual(t.sent, []);
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE)]);
});

/* An active page that is not the responder and has asked for nothing, with SIZE as its room. */
function activeWithoutSize() {
  const t = setup({ measure: null });
  catchUp(t, false);
  t.state.measure = SIZE;
  return t;
}

test("room changes during an adjustment send nothing, and its end sends one fit", function () {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.follower.adjustmentStarted();
  t.state.measure = { cols: 110, rows: 30 };
  t.follower.roomChanged();
  t.clock.advance(10 * SETTLE_MS);
  t.state.measure = OTHER_SIZE;
  t.follower.roomChanged();
  t.clock.advance(SETTLE_MS - 1);
  assert.deepStrictEqual(t.sent, []);

  t.follower.adjustmentEnded(true);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE)]);
  assert.strictEqual(t.clock.pending(), 1);
  t.clock.advance(10 * SETTLE_MS);
  assert.strictEqual(t.sent.length, 1);
});

test("the settle after an adjustment sends nothing when its fit was already answered", function () {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.follower.adjustmentStarted();
  t.state.measure = OTHER_SIZE;
  t.follower.roomChanged();
  t.follower.adjustmentEnded(true);
  t.state.current = OTHER_SIZE;
  t.follower.responderApplied(true);
  t.clock.advance(10 * SETTLE_MS);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE)]);
});

test("a page that becomes active by a held focus during an adjustment sends its one fit at the end", function () {
  const t = lostFocus();
  t.follower.adjustmentStarted();
  t.follower.focused(true);
  t.clock.advance(10 * FOCUS_HOLD_MS);
  assert.strictEqual(t.follower.active(), true);
  assert.deepStrictEqual(t.sent, [RELEASE]);

  t.follower.adjustmentEnded(false);
  assert.deepStrictEqual(t.sent, [RELEASE, fitFrame(SIZE)]);
  t.clock.advance(10 * BLUR_MS);
  assert.strictEqual(t.sent.length, 2);
});

test("a page whose tab is shown during an adjustment sends its one fit at the end", function () {
  const t = setup({ visible: false });
  catchUp(t, false);
  t.follower.adjustmentStarted();
  t.follower.visible(true);
  t.clock.advance(10 * SETTLE_MS);
  assert.deepStrictEqual(t.sent, []);

  t.follower.adjustmentEnded(false);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
  t.clock.advance(10 * BLUR_MS);
  assert.strictEqual(t.sent.length, 1);
});

test("use during an adjustment makes the page active and sends its one fit at the end", function () {
  const t = lostFocus();
  t.follower.adjustmentStarted();
  t.follower.used();
  t.follower.used();
  assert.strictEqual(t.follower.active(), true);
  assert.deepStrictEqual(t.sent, [RELEASE]);

  t.follower.adjustmentEnded(false);
  assert.deepStrictEqual(t.sent, [RELEASE, fitFrame(SIZE)]);
  t.clock.advance(10 * BLUR_MS);
  assert.strictEqual(t.sent.length, 2);
});

test("an adjustment begun by a use within the blur time keeps the size and sends one fit at its end", function () {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.follower.focused(false);
  t.clock.advance(300);
  t.follower.adjustmentStarted();
  t.follower.used();
  t.clock.advance(2 * BLUR_MS);
  assert.deepStrictEqual(t.sent, []);

  t.state.measure = OTHER_SIZE;
  t.follower.adjustmentEnded(true);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE)]);
  t.clock.advance(10 * BLUR_MS);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE)]);
});

test("the first request after a catch-up that falls into an adjustment is made at its end", function () {
  const t = setup();
  endCatchUp(t, false);
  t.follower.adjustmentStarted();
  t.clock.advance(10 * SETTLE_MS);
  assert.deepStrictEqual(t.sent, []);

  t.follower.adjustmentEnded(false);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
});

test("an active page that is not the responder asks at the end of an adjustment that changed the width", function () {
  const t = activeWithoutSize();
  t.follower.adjustmentStarted();
  t.follower.adjustmentEnded(true);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
});

test("a focus lost for longer than the blur time during an adjustment releases the size, and the end sends no fit", function () {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.follower.adjustmentStarted();
  t.follower.used();
  t.state.measure = OTHER_SIZE;
  t.follower.focused(false);
  t.clock.advance(BLUR_MS);
  assert.deepStrictEqual(t.sent, [RELEASE]);

  t.follower.adjustmentEnded(true);
  assert.strictEqual(t.follower.active(), false);
  t.clock.advance(10 * BLUR_MS);
  assert.deepStrictEqual(t.sent, [RELEASE]);
});

test("an adjustment that ends before the connection sends nothing, and the settle after the catch-up asks", function () {
  const t = setup();
  t.follower.adjustmentStarted();
  t.follower.used();
  t.follower.adjustmentEnded(true);
  assert.deepStrictEqual(t.sent, []);
  catchUp(t, false);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
});

test("an adjustment that ends before the catch-up does sends nothing, and the settle after it asks", function () {
  const t = setup();
  t.follower.connected();
  t.follower.resetApplied();
  t.follower.adjustmentStarted();
  t.follower.used();
  t.follower.adjustmentEnded(true);
  assert.deepStrictEqual(t.sent, []);
  t.follower.responderApplied(false);
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
});

test("an adjustment that changed nothing and held no request back sends nothing at its end", function () {
  const t = activeWithoutSize();
  t.follower.adjustmentStarted();
  t.follower.adjustmentEnded(false);
  t.clock.advance(10 * SETTLE_MS);
  assert.deepStrictEqual(t.sent, []);
});

test("a press on a page that holds the size at an unchanged width sends nothing", function () {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.follower.adjustmentStarted();
  t.follower.used();
  t.follower.adjustmentEnded(false);
  t.clock.advance(10 * SETTLE_MS);
  assert.deepStrictEqual(t.sent, []);
});

test("a request held back in one adjustment is not made at the end of the next", function () {
  const t = activeWithoutSize();
  t.follower.adjustmentStarted();
  t.follower.used();
  t.follower.adjustmentEnded(false);
  t.follower.responderApplied(false);
  t.follower.adjustmentStarted();
  t.follower.adjustmentEnded(false);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
});

for (const isResponder of [true, false]) {
  test(`a cut leaves a request held back to the settle, at the new room, on a page that is ${isResponder ? "" : "not "}the responder`, function () {
    const t = setup({ current: SIZE });
    t.state.measure = isResponder ? SIZE : null;
    catchUp(t, isResponder);
    t.state.measure = { cols: 110, rows: 30 };
    t.follower.adjustmentStarted();
    t.follower.used();
    t.follower.adjustmentCut();
    t.clock.advance(100);
    t.state.measure = OTHER_SIZE;
    t.follower.roomChanged();
    t.clock.advance(SETTLE_MS - 1);
    assert.deepStrictEqual(t.sent, []);

    t.clock.advance(1);
    assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE)]);
    t.clock.advance(10 * SETTLE_MS);
    assert.strictEqual(t.sent.length, 1);
  });
}

test("a cut with no request held back starts no settle and sends nothing", function () {
  const t = activeWithoutSize();
  t.follower.adjustmentStarted();
  t.follower.adjustmentCut();
  assert.strictEqual(t.clock.pending(), 0);
  t.follower.roomChanged();
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, []);
});

test("a cut followed by closing sends no fit", function () {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  t.state.measure = OTHER_SIZE;
  t.follower.adjustmentStarted();
  t.follower.used();
  t.follower.adjustmentCut();
  t.follower.close();
  t.clock.advance(10 * BLUR_MS);
  assert.deepStrictEqual(t.sent, [RELEASE]);
  assert.strictEqual(t.clock.pending(), 0);
});

test("closing ends an adjustment: neither its end nor its cut sends anything after it", function () {
  const t = activeWithoutSize();
  t.follower.adjustmentStarted();
  t.follower.used();
  t.follower.close();
  t.follower.adjustmentEnded(true);
  t.follower.adjustmentStarted();
  t.follower.adjustmentCut();
  t.follower.adjustmentEnded(true);
  assert.deepStrictEqual(t.sent, []);
  assert.strictEqual(t.clock.pending(), 0);
});

test("a second start during an adjustment keeps the request held back", function () {
  const t = activeWithoutSize();
  t.follower.adjustmentStarted();
  t.follower.used();
  t.follower.adjustmentStarted();
  assert.deepStrictEqual(t.sent, []);
  t.follower.adjustmentEnded(false);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
});

test("an end or a cut without a start changes nothing", function () {
  const t = activeWithoutSize();
  t.follower.adjustmentEnded(true);
  t.follower.adjustmentCut();
  assert.strictEqual(t.clock.pending(), 0);
  assert.deepStrictEqual(t.sent, []);
  t.follower.used();
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
});

test("an adjustment outlives a reconnection: nothing is sent until its end", function () {
  const t = activeWithoutSize();
  t.follower.adjustmentStarted();
  t.follower.disconnected();
  catchUp(t, false);
  t.follower.used();
  t.clock.advance(10 * SETTLE_MS);
  assert.deepStrictEqual(t.sent, []);

  t.follower.adjustmentEnded(false);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
});

test("a disconnect drops a request held back, and the settle after the next catch-up asks instead", function () {
  const t = activeWithoutSize();
  t.follower.adjustmentStarted();
  t.follower.used();
  t.follower.disconnected();
  endCatchUp(t, false);
  t.follower.adjustmentEnded(false);
  assert.deepStrictEqual(t.sent, []);
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
});

/* A page that holds the size, with nothing pending. */
function settled() {
  const t = setup({ current: SIZE });
  catchUp(t, true);
  assert.strictEqual(t.follower.isSettled(), true);
  return t;
}

test("a page is not settled before its connection has caught up and its first request is due", function () {
  const t = setup({ current: SIZE });
  assert.strictEqual(t.follower.isSettled(), false);
  t.follower.connected();
  assert.strictEqual(t.follower.isSettled(), false);
  t.follower.resetApplied();
  assert.strictEqual(t.follower.isSettled(), false);
  t.follower.responderApplied(true);
  assert.strictEqual(t.follower.isSettled(), false);
  t.clock.advance(SETTLE_MS);
  assert.strictEqual(t.follower.isSettled(), true);
});

test("a page is not settled while it catches up again on the same connection", function () {
  const t = settled();
  t.follower.resetApplied();
  assert.strictEqual(t.follower.isSettled(), false);
  t.follower.responderApplied(true);
  t.clock.advance(SETTLE_MS);
  assert.strictEqual(t.follower.isSettled(), true);
});

/* A settled page and what isSettled() said, and how many frames were sent, at each call of
   mayHaveSettled() since. */
function settledAndTold() {
  const told: [boolean, number][] = [];
  const t = setup({
    current: SIZE,
    mayHaveSettled: () => told.push([t.follower.isSettled(), t.sent.length]),
  });
  catchUp(t, true);
  told.length = 0;
  t.sent.length = 0;
  return { ...t, told: told };
}

test("the page is told once a changed room has settled", function () {
  const t = settledAndTold();
  t.follower.roomChanged();
  t.clock.advance(SETTLE_MS - 1);
  assert.deepStrictEqual(t.told, []);
  t.clock.advance(1);
  assert.deepStrictEqual(t.told.pop(), [true, t.sent.length]);
});

test("the page is told once a lost focus has been waited out, after the size is given back", function () {
  const t = settledAndTold();
  t.follower.focused(false);
  t.clock.advance(BLUR_MS);
  assert.deepStrictEqual(t.sent, [RELEASE]);
  assert.deepStrictEqual(t.told, [[true, 1]]);
});

test("the page is told when the focus comes back before the wait is over", function () {
  const t = settledAndTold();
  t.follower.focused(false);
  t.follower.focused(true);
  assert.deepStrictEqual(t.told.pop(), [true, 0]);
});

test("the page is told that a held focus has ended only after the request it leads to", function () {
  const held = settledAndTold();
  held.follower.focused(false);
  held.clock.advance(BLUR_MS);
  held.told.length = 0;
  held.follower.focused(true);
  held.clock.advance(FOCUS_HOLD_MS);
  assert.deepStrictEqual(held.told, [[false, 2]]);

  const used = settledAndTold();
  used.follower.focused(false);
  used.clock.advance(BLUR_MS);
  used.told.length = 0;
  used.follower.focused(true);
  used.follower.used();
  assert.deepStrictEqual(used.told, [[false, 2]]);
});

test("the page is told when a held focus is lost again", function () {
  const t = settledAndTold();
  t.follower.focused(false);
  t.clock.advance(BLUR_MS);
  t.follower.focused(true);
  t.told.length = 0;
  t.follower.focused(false);
  assert.deepStrictEqual(t.told, [[true, 1]]);
});

test("the page is told when an adjustment ends or is cut", function () {
  const ended = settledAndTold();
  ended.follower.adjustmentStarted();
  ended.follower.adjustmentEnded(false);
  assert.deepStrictEqual(ended.told, [[true, 0]]);

  const cut = settledAndTold();
  cut.follower.adjustmentStarted();
  cut.follower.adjustmentCut();
  assert.deepStrictEqual(cut.told, [[true, 0]]);
});

test("a disconnected or closed page is not settled", function () {
  const lost = settled();
  lost.follower.disconnected();
  assert.strictEqual(lost.follower.isSettled(), false);

  const closed = settled();
  closed.follower.close();
  assert.strictEqual(closed.follower.isSettled(), false);
});

test("a page is not settled while a changed room settles", function () {
  const t = settled();
  t.follower.roomChanged();
  assert.strictEqual(t.follower.isSettled(), false);
  t.clock.advance(SETTLE_MS);
  assert.strictEqual(t.follower.isSettled(), true);
});

test("a page is not settled while a lost focus is waited out", function () {
  const t = settled();
  t.follower.focused(false);
  assert.strictEqual(t.follower.isSettled(), false);
  t.clock.advance(BLUR_MS);
  assert.strictEqual(t.follower.isSettled(), true);
});

test("a page is not settled while a focus that came back is held, nor until its request is answered", function () {
  const t = lostFocus();
  assert.strictEqual(t.follower.isSettled(), true);
  t.follower.focused(true);
  assert.strictEqual(t.follower.isSettled(), false);
  t.clock.advance(FOCUS_HOLD_MS);
  assert.deepStrictEqual(t.sent, [RELEASE, fitFrame(SIZE)]);
  assert.strictEqual(t.follower.isSettled(), false);
  t.follower.responderApplied(true);
  assert.strictEqual(t.follower.isSettled(), true);
});

test("a page is not settled during an adjustment", function () {
  const t = settled();
  t.follower.adjustmentStarted();
  assert.strictEqual(t.follower.isSettled(), false);
  t.follower.adjustmentEnded(false);
  assert.strictEqual(t.follower.isSettled(), true);
});

test("a responder is settled only once the terminal has the size its room holds", function () {
  const t = settled();
  t.state.measure = OTHER_SIZE;
  assert.strictEqual(t.follower.isSettled(), false);
  t.state.current = OTHER_SIZE;
  assert.strictEqual(t.follower.isSettled(), true);
  t.state.measure = null;
  assert.strictEqual(t.follower.isSettled(), true);
});

test("the size a responder asked for is the answer to its request", function () {
  const t = settled();
  t.state.measure = OTHER_SIZE;
  t.follower.roomChanged();
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE)]);
  t.follower.sizeApplied();
  assert.strictEqual(t.follower.isSettled(), false);
  t.state.current = OTHER_SIZE;
  t.follower.sizeApplied();
  assert.strictEqual(t.follower.isSettled(), true);
});

test("a size does not answer the request of a page that is not the responder", function () {
  const t = settled();
  t.follower.responderApplied(false);
  t.state.current = OTHER_SIZE;
  t.follower.used();
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
  t.state.current = SIZE;
  t.follower.sizeApplied();
  assert.strictEqual(t.follower.isSettled(), false);
  t.follower.responderApplied(true);
  assert.strictEqual(t.follower.isSettled(), true);
});

test("a page that is not the responder and has asked for nothing is settled at any size", function () {
  const t = settled();
  t.follower.responderApplied(false);
  t.state.measure = OTHER_SIZE;
  assert.strictEqual(t.follower.isSettled(), true);
});

const THIRD_SIZE = { cols: 90, rows: 25 };

/* The terminal takes a size the session sent. */
function applySize(t: ReturnType<typeof setup>, size: Size) {
  t.state.current = size;
  t.follower.sizeApplied();
}

function changeRoom(t: ReturnType<typeof setup>, size: Size) {
  t.state.measure = size;
  t.follower.roomChanged();
  t.clock.advance(SETTLE_MS);
}

test("a responder whose room is back before its request is answered ends at the room's size", function () {
  const t = settled();
  changeRoom(t, OTHER_SIZE);
  changeRoom(t, SIZE);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE)]);
  applySize(t, OTHER_SIZE);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE), fitFrame(SIZE)]);
  assert.strictEqual(t.follower.isSettled(), false);
  applySize(t, SIZE);
  assert.strictEqual(t.follower.isSettled(), true);
  assert.strictEqual(t.sent.length, 2);
});

test("a page that becomes the responder after its room is back ends at the room's size", function () {
  const t = setup({ current: SIZE, measure: OTHER_SIZE });
  catchUp(t, false);
  changeRoom(t, SIZE);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE)]);
  t.follower.responderApplied(true);
  assert.strictEqual(t.sent.length, 1);
  applySize(t, OTHER_SIZE);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE), fitFrame(SIZE)]);
  applySize(t, SIZE);
  assert.strictEqual(t.follower.isSettled(), true);
});

test("a page that becomes the responder of a terminal already at the size asked for ends at the room's size", function () {
  const t = setup({ current: SIZE, measure: OTHER_SIZE });
  catchUp(t, false);
  t.state.current = OTHER_SIZE;
  changeRoom(t, SIZE);
  t.follower.responderApplied(true);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE), fitFrame(SIZE)]);
  applySize(t, SIZE);
  assert.strictEqual(t.follower.isSettled(), true);
  assert.strictEqual(t.sent.length, 2);
});

test("a press at the terminal's size followed by a room change ends at the room's size", function () {
  const t = settled();
  t.follower.responderApplied(false);
  t.follower.used();
  changeRoom(t, OTHER_SIZE);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE)]);
  t.follower.responderApplied(true);
  assert.deepStrictEqual(t.sent, [fitFrame(SIZE), fitFrame(OTHER_SIZE)]);
  applySize(t, OTHER_SIZE);
  assert.strictEqual(t.follower.isSettled(), true);
  assert.strictEqual(t.sent.length, 2);
});

test("a responder told of another page's earlier request still ends at the room's size", function () {
  const t = settled();
  changeRoom(t, OTHER_SIZE);
  changeRoom(t, SIZE);
  t.follower.responderApplied(false);
  t.follower.responderApplied(true);
  applySize(t, OTHER_SIZE);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE), fitFrame(SIZE)]);
  applySize(t, SIZE);
  assert.strictEqual(t.follower.isSettled(), true);
  assert.strictEqual(t.sent.length, 2);
});

test("a responder whose room is back before two requests are answered ends at the room's size", function () {
  const t = settled();
  changeRoom(t, OTHER_SIZE);
  changeRoom(t, THIRD_SIZE);
  changeRoom(t, SIZE);
  applySize(t, OTHER_SIZE);
  applySize(t, THIRD_SIZE);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE), fitFrame(THIRD_SIZE), fitFrame(SIZE)]);
  applySize(t, SIZE);
  assert.strictEqual(t.follower.isSettled(), true);
  assert.strictEqual(t.sent.length, 3);
});

test("a page that asks twice before it becomes the responder ends at the room's size", function () {
  const t = settled();
  t.follower.responderApplied(false);
  changeRoom(t, OTHER_SIZE);
  t.follower.used();
  t.state.measure = THIRD_SIZE;
  t.follower.used();
  changeRoom(t, SIZE);
  t.follower.responderApplied(true);
  applySize(t, OTHER_SIZE);
  applySize(t, THIRD_SIZE);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE), fitFrame(THIRD_SIZE), fitFrame(SIZE)]);
  applySize(t, SIZE);
  assert.strictEqual(t.follower.isSettled(), true);
  assert.strictEqual(t.sent.length, 3);
});

test("an answer that comes while the room still settles leaves the request to the settle", function () {
  const t = settled();
  changeRoom(t, OTHER_SIZE);
  t.state.measure = SIZE;
  t.follower.roomChanged();
  applySize(t, OTHER_SIZE);
  assert.strictEqual(t.sent.length, 1);
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE), fitFrame(SIZE)]);
});

test("a room that depends on the terminal's size is asked for once more at most", function () {
  const t = settled();
  changeRoom(t, OTHER_SIZE);
  t.state.measure = THIRD_SIZE;
  applySize(t, OTHER_SIZE);
  t.state.measure = OTHER_SIZE;
  applySize(t, THIRD_SIZE);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE), fitFrame(THIRD_SIZE)]);

  t.follower.used();
  t.state.measure = THIRD_SIZE;
  applySize(t, OTHER_SIZE);
  t.state.measure = OTHER_SIZE;
  applySize(t, THIRD_SIZE);
  assert.strictEqual(t.sent.length, 4);
});

test("two active pages do not keep taking the size from each other", function () {
  const pages = [setup({ current: SIZE }), setup({ current: SIZE, measure: THIRD_SIZE })];
  const frames: { from: number; size: Size }[] = [];
  let owner = 0;
  let size: Size = SIZE;
  pages.forEach(function (t, from) {
    t.follower.page!.send = function (frame) {
      if (frame.type === "fit") frames.push({ from: from, size: frame });
      return true;
    };
    catchUp(t, from === owner);
  });
  /* The session's answer to each request in turn: who is the responder now, then the size. */
  function answerAll() {
    let answered = 0;
    for (; frames.length && answered < 20; answered++) {
      const asked = frames.shift()!;
      if (asked.from !== owner) {
        pages[owner].follower.responderApplied(false);
        pages[asked.from].follower.responderApplied(true);
        owner = asked.from;
      }
      const next = { cols: asked.size.cols, rows: asked.size.rows };
      if (next.cols === size.cols && next.rows === size.rows) continue;
      size = next;
      pages.forEach((t) => applySize(t, size));
    }
    return answered;
  }

  answerAll();
  assert.deepStrictEqual(size, THIRD_SIZE);

  pages[0].state.measure = OTHER_SIZE;
  pages[0].follower.used();
  changeRoom(pages[0], SIZE);
  changeRoom(pages[1], { cols: 80, rows: 20 });
  assert.strictEqual(frames.length, 2);
  assert.strictEqual(answerAll(), 3);
  assert.deepStrictEqual(size, SIZE);
  assert.deepStrictEqual(
    pages.map((t) => t.follower.isSettled()),
    [true, true],
  );
});

test("a size asked for earlier is not answered by a later one after another page took the size", function () {
  const t = setup({ current: SIZE, measure: OTHER_SIZE });
  catchUp(t, false);
  t.follower.responderApplied(true);
  applySize(t, OTHER_SIZE);
  t.follower.responderApplied(false);
  changeRoom(t, THIRD_SIZE);
  /* The size comes back to this page with no request of its own, as after typing in it. */
  t.follower.responderApplied(true);
  assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE)]);
});

for (const [name, end] of [
  [
    "the page became the responder at that size",
    function (t) {
      t.state.current = OTHER_SIZE;
      t.follower.responderApplied(true);
    },
  ],
  ["the terminal disconnected", (t) => t.follower.disconnected()],
  [
    "the page gave the size up",
    function (t) {
      t.follower.focused(false);
      t.clock.advance(BLUR_MS);
      t.follower.used();
    },
  ],
] satisfies [string, (t: ReturnType<typeof setup>) => void][]) {
  test("a size asked for earlier is not answered by a later one after " + name, function () {
    const t = setup({ current: SIZE, measure: OTHER_SIZE });
    catchUp(t, false);
    assert.deepStrictEqual(t.sent, [fitFrame(OTHER_SIZE)]);
    t.state.measure = THIRD_SIZE;
    end(t);
    if (!t.follower.isConnected) catchUp(t, true);
    t.follower.responderApplied(true);
    applySize(t, THIRD_SIZE);
    t.sent.length = 0;
    applySize(t, OTHER_SIZE);
    assert.deepStrictEqual(t.sent, []);
  });
}
