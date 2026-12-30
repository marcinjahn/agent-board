import assert from "node:assert";
import { test } from "vitest";

import {
  PANE_MIN_COLUMNS,
  terminalPlace,
} from "../../src/rules/page-layout.ts";
import * as TerminalSize from "../../src/rules/terminal-size.ts";
import type {
  Extent,
  FollowerPage,
  Size,
  SizeFact,
  SizeFrame,
  Timer,
} from "../../src/rules/terminal-size.ts";

const { MIN_COLUMNS, room, fit, leastHeight, Follower } = TerminalSize;

const SETTLE_MS = 250;
const FOCUS_HOLD_MS = 300;
/* Longer than anything a page waits for. */
const LONG_MS = 10_000;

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
};

type State = {
  measure: Size | null;
  current: Size | null;
  sendOk: boolean;
  generation: number;
};

/* A follower on a page whose measured and current sizes the test sets, recording every frame the
   follower sends: whole in `frames`, and in `sent` what it asks for, as in "take 100x30". */
function setup(options?: SetupOptions) {
  options = options || {};
  const clock = newClock();
  const state: State = {
    measure: options.measure === undefined ? SIZE : options.measure,
    current: options.current === undefined ? null : options.current,
    sendOk: true,
    generation: 0,
  };
  const frames: SizeFrame[] = [];
  const sent: string[] = [];
  const page: FollowerPage = {
    measure: function () {
      return state.measure;
    },
    current: function () {
      return state.current;
    },
    send: function (frame) {
      frames.push(frame);
      const what = frame.type === "wantSize" ? frame.want : frame.type;
      sent.push(`${what} ${frame.cols}x${frame.rows}`);
      return state.sendOk;
    },
  };
  const follower = new Follower(page, {
    visible: options.visible === undefined ? true : options.visible,
    focused: options.focused === undefined ? true : options.focused,
    settleMs: SETTLE_MS,
    setTimeout: clock.setTimeout,
    clearTimeout: clock.clearTimeout,
  });
  return {
    follower: follower,
    state: state,
    frames: frames,
    sent: sent,
    clock: clock,
  };
}

type Page = ReturnType<typeof setup>;

/* The session's next fact, which answers every request sent so far. */
function factFor(
  t: Page,
  owner: SizeFact["owner"],
  size: Size,
  outcome: SizeFact["outcome"] = "applied",
): SizeFact {
  t.state.generation += 1;
  return {
    generation: t.state.generation,
    owner: owner,
    cols: size.cols,
    rows: size.rows,
    answered: t.follower.seq,
    outcome: outcome,
  };
}

/* The terminal takes `size`, or keeps the one it has, and the page is told of it. */
function told(
  t: Page,
  owner: SizeFact["owner"],
  size: Size = t.state.current ?? SIZE,
  outcome?: SizeFact["outcome"],
) {
  t.state.current = size;
  t.follower.factApplied(factFor(t, owner, size, outcome));
}

/* A connection whose first catch-up has just ended with `owner`. */
function endCatchUp(t: Page, owner: SizeFact["owner"]) {
  t.follower.connected();
  t.follower.resetApplied();
  told(t, owner);
  t.follower.responderApplied(owner === "you");
}

/* A connection whose first request after the catch-up is answered with `owner`. What was sent up to
   then is forgotten. */
function catchUp(t: Page, owner: SizeFact["owner"]) {
  endCatchUp(t, owner);
  t.clock.advance(SETTLE_MS);
  told(t, owner);
  t.sent.length = 0;
}

/* An active page that owns the size, with SIZE as its room. */
function holding() {
  const t = setup({ current: SIZE });
  catchUp(t, "you");
  return t;
}

/* An active page while another page owns the size, with SIZE as its room. */
function withoutSize() {
  const t = setup({ current: SIZE });
  catchUp(t, "page");
  return t;
}

/* A page without the focus while another page owns the size. */
function lostFocus() {
  const t = withoutSize();
  t.follower.focused(false);
  return t;
}

/* The same, with its tab hidden as well. */
function hiddenAndLostFocus() {
  const t = withoutSize();
  t.follower.visible(false);
  t.follower.focused(false);
  return t;
}

function changeRoom(t: Page, size: Size) {
  t.state.measure = size;
  t.follower.roomChanged();
  t.clock.advance(SETTLE_MS);
}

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
      const { cols } = fit(
        { width: roomWidth, height: 900 },
        { width, height: 20 },
      )!;
      assert.ok(
        Math.round(cols * width) <= roomWidth,
        `${cols} columns of ${width} overflow ${roomWidth}`,
      );
      assert.ok(
        Math.round((cols + 1) * width) > roomWidth,
        `${cols + 1} columns of ${width} fit ${roomWidth}`,
      );
    }
  }
  // 1458 / 8.43 is 172.9, but 173 columns draw round(1458.39) = 1458 pixels.
  assert.strictEqual(
    fit({ width: 1458, height: 900 }, { width: 8.43, height: 20 })!.cols,
    173,
  );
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
  assert.deepStrictEqual(fit({ width: 1000, height: 0 }, cell), {
    cols: 100,
    rows: 5,
  });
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
  for (const columns of [60, 80]) {
    for (const width of [320, 375, 390, 667, 844]) {
      const label = `${width} wide, ${columns} columns`;
      const least = leastHeight({ width, height: 500 }, cell, columns)!;
      const rows = (height: number) =>
        fit({ width, height }, cell, columns)!.rows;
      assert.strictEqual(rows(least), 5, label);
      assert.strictEqual(rows(2 * least), 10, `${label}, twice`);
    }
  }
});

test("with a minimum of 80 columns a narrower room gets 80, and its rows and least height at their scale", function () {
  const cell = { width: 10, height: 20 };
  // 40 columns would fit; 80 are shown at half scale.
  assert.deepStrictEqual(fit({ width: 400, height: 400 }, cell, 80), {
    cols: 80,
    rows: 40,
  });
  assert.strictEqual(leastHeight({ width: 400, height: 400 }, cell, 80), 50);
  assert.deepStrictEqual(fit({ width: 800, height: 400 }, cell, 80), {
    cols: 80,
    rows: 20,
  });
  assert.strictEqual(leastHeight({ width: 800, height: 400 }, cell, 80), 100);
  assert.deepStrictEqual(fit({ width: 1000, height: 400 }, cell, 80), {
    cols: 100,
    rows: 20,
  });
  // 80 columns of 8.43 draw round(674.4) = 674 pixels; the unrounded width would give 40 rows.
  assert.deepStrictEqual(
    fit({ width: 300, height: 356 }, { width: 8.43, height: 20 }, 80),
    { cols: 80, rows: 39 },
  );
});

test("a floor of 40, taken as 60 and 80 were before, leaves a room's columns unscaled down to 40 and scales only under them, as before", function () {
  assert.deepStrictEqual(
    fit({ width: 351, height: 400 }, { width: 7.8, height: 20 }, 40),
    { cols: 45, rows: 20 },
  );
  // 40 columns are shown at three quarters, so a cell is 15 pixels tall.
  assert.deepStrictEqual(
    fit({ width: 300, height: 400 }, { width: 10, height: 20 }, 40),
    { cols: 40, rows: 26 },
  );
  for (const floor of [40, 60, 80]) {
    assert.deepStrictEqual(
      fit({ width: 650, height: 400 }, { width: 7.8, height: 20 }, floor),
      { cols: 83, rows: 20 },
    );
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
  assert.strictEqual(
    room({ ...BAND, viewportTop: 120, frameTop: 220 })!.height,
    440,
  );
});

test("room rounds the height down to whole pixels", function () {
  assert.strictEqual(room({ ...BAND, viewportHeight: 600.9 })!.height, 440);
});

test("room keeps the last row of the terminal above the key row as the keyboard opens", function () {
  const cell = { width: 7.8, height: 18 };
  const scale = 375 / 468;
  const phone = {
    width: 375,
    viewportTop: 0,
    frameTop: 44,
    below: 60,
    frameBorders: 2,
    framePadding: 4,
  };
  const rowsWith = function (
    viewportHeight: number,
    viewportTop: number,
    frameTop: number,
  ) {
    const measures = { ...phone, viewportTop, viewportHeight, frameTop };
    const { rows } = fit(room(measures), cell)!;
    const lastRowBottom =
      frameTop +
      measures.frameBorders +
      measures.framePadding +
      rows * cell.height * scale;
    assert.ok(
      lastRowBottom <= viewportTop + viewportHeight - measures.below,
      `${rows} rows end at ${lastRowBottom} in a viewport of ${viewportHeight} at ${viewportTop}`,
    );
    return rows;
  };

  const closed = rowsWith(548, 0, 44);
  const open = rowsWith(288, 0, 44);
  assert.ok(
    closed > open,
    `${closed} rows with the keyboard closed, ${open} open`,
  );
  assert.strictEqual(rowsWith(548, 120, 164), closed);
  assert.strictEqual(rowsWith(288, 120, 164), open);
});

test("the size in a pane goes by the pane's own box: a lower pane costs rows and no columns, and neither the window nor the pane's scrolling counts, as before", function () {
  const sizeIn = (paneHeight: number, visibleHeight: number, scrolled = 0) => {
    const view = { top: 24, height: paneHeight };
    const inputsHeight = 60;
    const contentBottom = view.top + view.height - 7 - scrolled;
    const place = terminalPlace({
      compact: false,
      pane: true,
      visibleHeight,
      scrollY: scrolled,
      view,
      frame: { top: 72 - scrolled, bottom: contentBottom - inputsHeight },
      inputsHeight,
      contentBottom,
      bottomGap: 8,
    });
    const extent = room({
      width: 500,
      ...place,
      frameBorders: 2,
      framePadding: 4,
    });
    return fit(extent, { width: 7.8, height: 18 }, PANE_MIN_COLUMNS)!;
  };
  const whole = sizeIn(796, 820);
  const lower = sizeIn(376, 400);
  assert.strictEqual(lower.cols, whole.cols);
  assert.ok(lower.rows < whole.rows, `${lower.rows} of ${whole.rows} rows`);
  assert.deepStrictEqual(sizeIn(796, 2000), whole);
  assert.deepStrictEqual(sizeIn(796, 820, 30), whole);
});

test("room is null for a measure that is not finite, not positive where it must be, negative or missing", function () {
  assert.strictEqual(room(undefined), null);
  assert.strictEqual(room(null), null);
  for (const key of Object.keys(BAND)) {
    assert.strictEqual(room({ ...BAND, [key]: NaN }), null, `${key} NaN`);
    assert.strictEqual(
      room({ ...BAND, [key]: Infinity }),
      null,
      `${key} Infinity`,
    );
    assert.strictEqual(
      room({ ...BAND, [key]: undefined }),
      null,
      `${key} missing`,
    );
  }
  assert.strictEqual(room({ ...BAND, width: 0 }), null);
  assert.strictEqual(room({ ...BAND, width: -1 }), null);
  assert.strictEqual(room({ ...BAND, viewportHeight: 0 }), null);
  assert.strictEqual(room({ ...BAND, viewportHeight: -5 }), null);
  assert.strictEqual(room({ ...BAND, below: -1 }), null);
  assert.strictEqual(room({ ...BAND, frameBorders: -1 }), null);
  assert.strictEqual(room({ ...BAND, framePadding: -1 }), null);
  assert.deepStrictEqual(
    room({ ...BAND, below: 0, frameBorders: 0, framePadding: 0 }),
    { width: 800, height: 500 },
  );
});

test("nothing is sent before the first catch-up ends, and one take the settle time after it ends on an active page", function () {
  const t = setup();
  t.follower.connected();
  t.follower.used();
  t.follower.roomChanged();
  t.clock.advance(SETTLE_MS);
  t.follower.visible(false);
  t.follower.visible(true);
  t.follower.focused(false);
  t.follower.focused(true);
  t.follower.resetApplied();
  t.follower.used();
  told(t, "page");
  assert.deepStrictEqual(t.sent, []);

  t.follower.responderApplied(false);
  t.clock.advance(SETTLE_MS - 1);
  assert.deepStrictEqual(t.sent, []);
  t.clock.advance(1);
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
  t.clock.advance(LONG_MS);
  assert.strictEqual(t.sent.length, 1);
});

test("a room change within the settle after a catch-up sends the one take the settle time after the change, at the new size", function () {
  const t = setup();
  endCatchUp(t, "page");
  t.clock.advance(200);
  t.state.measure = OTHER_SIZE;
  t.follower.roomChanged();
  t.clock.advance(SETTLE_MS - 1);
  assert.deepStrictEqual(t.sent, []);
  t.clock.advance(1);
  assert.deepStrictEqual(t.sent, ["take 120x40"]);
  t.clock.advance(LONG_MS);
  assert.strictEqual(t.sent.length, 1);
});

test("a page that becomes active within the settle after a catch-up sends its one take when the settle runs out", function () {
  const t = setup({ visible: false, focused: false });
  endCatchUp(t, "page");
  t.follower.visible(true);
  t.follower.focused(true);
  assert.strictEqual(t.follower.active(), true);
  assert.deepStrictEqual(t.sent, []);
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
  t.clock.advance(LONG_MS);
  assert.strictEqual(t.sent.length, 1);
});

test("use within the settle after a catch-up sends a take at once and nothing when the settle runs out", function () {
  const t = setup();
  endCatchUp(t, "page");
  t.follower.used();
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
  t.clock.advance(SETTLE_MS);
  assert.strictEqual(t.sent.length, 1);
});

test("a disconnect within the settle after a catch-up sends nothing", function () {
  const t = setup();
  endCatchUp(t, "page");
  t.follower.disconnected();
  t.clock.advance(10 * SETTLE_MS);
  assert.deepStrictEqual(t.sent, []);
  assert.strictEqual(t.clock.pending(), 0);
});

test("a page opened with the focus waits for the settle alone, with no focus hold", function () {
  const t = setup({ focused: true });
  endCatchUp(t, "page");
  assert.strictEqual(t.clock.pending(), 1);
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
  assert.strictEqual(t.clock.pending(), 0);
});

test("every catch-up is followed by a request, also on a page that owns the size at its room", function () {
  const t = holding();
  endCatchUp(t, "you");
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
});

test("a catch-up that ends on a hidden page sends nothing, and showing the page then takes the size at once", function () {
  const t = setup({ visible: false });
  endCatchUp(t, "page");
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, []);

  t.follower.visible(true);
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
});

for (const owner of ["you", "page", "none"] as const) {
  for (const visible of [true, false]) {
    test(`a catch-up that ends with the owner "${owner}" on a ${visible ? "visible" : "hidden"} page without the focus sends nothing`, function () {
      const t = setup({ current: SIZE, visible: visible, focused: false });
      endCatchUp(t, owner);
      t.clock.advance(LONG_MS);
      assert.deepStrictEqual(t.sent, []);
      assert.strictEqual(t.follower.isSettled(), true);
    });
  }
}

test("a page that reconnected without the focus asks for nothing when its room changes", function () {
  const t = holding();
  t.follower.focused(false);
  t.follower.disconnected();
  endCatchUp(t, "none");
  changeRoom(t, OTHER_SIZE);
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, []);
  assert.strictEqual(t.follower.isSettled(), true);
});

test("a catch-up that ends while the window has no focus takes the size only once the focus is back", function () {
  const t = setup({ focused: false });
  catchUp(t, "page");
  t.follower.focused(true);
  t.clock.advance(FOCUS_HOLD_MS);
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
});

test("the requests of a connection are numbered from 1", function () {
  const t = setup();
  endCatchUp(t, "page");
  t.clock.advance(SETTLE_MS);
  changeRoom(t, OTHER_SIZE);
  assert.deepStrictEqual(t.frames, [
    { type: "wantSize", want: "take", seq: 1, cols: 100, rows: 30 },
    { type: "wantSize", want: "keep", seq: 2, cols: 120, rows: 40 },
  ]);

  t.follower.disconnected();
  t.frames.length = 0;
  endCatchUp(t, "page");
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.frames, [
    { type: "wantSize", want: "take", seq: 1, cols: 120, rows: 40 },
  ]);
});

test("a focus on a page that does not own the size sends one take once held for the focus hold time", function () {
  const t = lostFocus();
  t.follower.focused(true);
  t.clock.advance(FOCUS_HOLD_MS - 1);
  assert.deepStrictEqual(t.sent, []);
  t.clock.advance(1);
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
  t.clock.advance(LONG_MS);
  assert.strictEqual(t.sent.length, 1);
});

test("a focus right after the tab is shown again sends one take at once", function () {
  const t = hiddenAndLostFocus();
  t.follower.visible(true);
  t.clock.advance(5);
  t.follower.focused(true);
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
  t.clock.advance(LONG_MS);
  assert.strictEqual(t.sent.length, 1);
  assert.strictEqual(t.clock.pending(), 0);
});

test("a focus later than the focus hold time after the tab is shown again is held for the focus hold time", function () {
  const t = hiddenAndLostFocus();
  t.follower.visible(true);
  t.clock.advance(FOCUS_HOLD_MS + 1);
  t.follower.focused(true);
  t.clock.advance(FOCUS_HOLD_MS - 1);
  assert.deepStrictEqual(t.sent, []);
  t.clock.advance(1);
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
});

test("a tab shown again with no focus sends nothing and leaves no timer", function () {
  const t = hiddenAndLostFocus();
  t.follower.visible(true);
  assert.strictEqual(t.follower.active(), false);
  t.clock.advance(FOCUS_HOLD_MS);
  assert.deepStrictEqual(t.sent, []);
  assert.strictEqual(t.clock.pending(), 0);
});

test("a tab hidden again within the focus hold time takes nothing from a focus after it", function () {
  const t = hiddenAndLostFocus();
  t.follower.visible(true);
  t.follower.visible(false);
  t.follower.focused(true);
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, []);
  assert.strictEqual(t.follower.active(), false);
});

test("a focus lost again within the focus hold time sends nothing", function () {
  const t = lostFocus();
  t.follower.focused(true);
  t.clock.advance(100);
  t.follower.focused(false);
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, []);
  assert.strictEqual(t.follower.active(), false);
});

test("use within the focus hold time sends one take at once and nothing when the hold would end", function () {
  const t = lostFocus();
  t.follower.focused(true);
  t.clock.advance(100);
  t.follower.used();
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
  t.clock.advance(LONG_MS);
  assert.strictEqual(t.sent.length, 1);
});

test("a focus back on a page that still owns the size at its room sends nothing, however long it was away", function () {
  for (const awayMs of [0, LONG_MS]) {
    const t = holding();
    t.follower.focused(false);
    t.clock.advance(awayMs);
    t.follower.focused(true);
    t.clock.advance(FOCUS_HOLD_MS);
    assert.strictEqual(t.follower.active(), true);
    t.clock.advance(LONG_MS);
    assert.deepStrictEqual(t.sent, []);
  }
});

test("what another page does to the size makes no page ask, also not an active one", function () {
  const t = holding();
  told(t, "page", OTHER_SIZE);
  t.follower.responderApplied(false);
  told(t, "none", OTHER_SIZE);
  told(t, "page", SIZE);
  t.follower.responderApplied(true);
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, []);
});

test("use of a page that owns the size sends a take only when its room holds another size", function () {
  const t = holding();
  t.follower.used();
  assert.deepStrictEqual(t.sent, []);
  t.state.measure = OTHER_SIZE;
  t.follower.used();
  assert.deepStrictEqual(t.sent, ["take 120x40"]);
});

test("a use after a loss of focus sends nothing on a page that owns the size at its room", function () {
  const t = holding();
  t.follower.focused(false);
  t.clock.advance(300);
  t.follower.used();
  assert.strictEqual(t.clock.pending(), 0);
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, []);
  assert.strictEqual(t.follower.active(), true);
});

test("use on a page that does not own the size sends one take until it is answered, whatever the answer", function () {
  const t = withoutSize();
  t.follower.used();
  t.follower.used();
  assert.deepStrictEqual(t.sent, ["take 100x30"]);

  told(t, "page", OTHER_SIZE, "refused");
  t.follower.used();
  assert.deepStrictEqual(t.sent, ["take 100x30", "take 100x30"]);
});

test("use asks again for a size that differs from the one asked for", function () {
  const t = withoutSize();
  t.follower.used();
  t.state.measure = OTHER_SIZE;
  t.follower.used();
  assert.deepStrictEqual(t.sent, ["take 100x30", "take 120x40"]);
});

test("a take that could not be sent is tried again on the next use, under the same number", function () {
  const t = withoutSize();
  t.frames.length = 0;
  t.state.sendOk = false;
  t.follower.used();
  t.state.sendOk = true;
  t.follower.used();
  t.follower.used();
  assert.strictEqual(t.frames.length, 2);
  assert.deepStrictEqual(t.frames[1], t.frames[0]);
});

test("several room changes within the settle time send one keep, after the last", function () {
  const t = holding();
  t.state.measure = OTHER_SIZE;
  t.follower.roomChanged();
  t.clock.advance(100);
  t.follower.roomChanged();
  t.clock.advance(100);
  t.follower.roomChanged();
  t.clock.advance(SETTLE_MS - 1);
  assert.deepStrictEqual(t.sent, []);
  t.clock.advance(1);
  assert.deepStrictEqual(t.sent, ["keep 120x40"]);
  t.clock.advance(10 * SETTLE_MS);
  assert.strictEqual(t.sent.length, 1);
});

test("a room change that leaves the room at the size asked for sends nothing", function () {
  const t = holding();
  changeRoom(t, SIZE);
  assert.deepStrictEqual(t.sent, []);
});

test("a room that is back before its request is answered is asked for again", function () {
  const t = holding();
  changeRoom(t, OTHER_SIZE);
  changeRoom(t, SIZE);
  assert.deepStrictEqual(t.sent, ["keep 120x40", "keep 100x30"]);
});

test("a room change on a page that does not own the size never takes it", function () {
  const t = withoutSize();
  changeRoom(t, OTHER_SIZE);
  assert.deepStrictEqual(t.sent, ["keep 120x40"]);
});

test("a room change on a hidden page that owns the size, or one that rests after it was hidden, sends nothing", function () {
  const t = holding();
  t.state.measure = OTHER_SIZE;
  t.follower.roomChanged();
  t.follower.visible(false);
  t.clock.advance(LONG_MS);
  changeRoom(t, { cols: 80, rows: 24 });
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, []);
  assert.strictEqual(t.follower.isSettled(), true);
});

test("a hidden page that owns the size sends one keep when it is shown without the focus and its room differs", function () {
  const t = holding();
  t.follower.focused(false);
  t.follower.visible(false);
  changeRoom(t, OTHER_SIZE);
  assert.strictEqual(t.follower.isSettled(), true);
  t.follower.visible(true);
  assert.strictEqual(t.follower.isSettled(), false);
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, ["keep 120x40"]);
  told(t, "you", OTHER_SIZE);
  t.clock.advance(LONG_MS);
  assert.strictEqual(t.sent.length, 1);
  assert.strictEqual(t.follower.isSettled(), true);
});

test("a hidden page that owns the size sends nothing when it is shown and its room is the same", function () {
  const t = holding();
  t.follower.focused(false);
  t.follower.visible(false);
  t.follower.visible(true);
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, []);
});

test("a visible page without the focus that owns the size sends one keep once its changed room rested", function () {
  const t = holding();
  t.follower.focused(false);
  t.state.measure = OTHER_SIZE;
  t.follower.roomChanged();
  t.clock.advance(100);
  t.follower.roomChanged();
  t.clock.advance(SETTLE_MS - 1);
  assert.deepStrictEqual(t.sent, []);
  t.clock.advance(1);
  assert.deepStrictEqual(t.sent, ["keep 120x40"]);
  told(t, "you", OTHER_SIZE);
  t.clock.advance(LONG_MS);
  assert.strictEqual(t.sent.length, 1);
});

test("a room change on a page that neither owns the size nor has the focus sends nothing", function () {
  const t = lostFocus();
  changeRoom(t, OTHER_SIZE);
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, []);
});

test("a page that owns the size and loses the focus sends nothing", function () {
  const t = holding();
  t.follower.focused(false);
  assert.strictEqual(t.follower.active(), false);
  assert.strictEqual(t.clock.pending(), 0);
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, []);
  assert.strictEqual(t.follower.isSettled(), true);
});

test("a hidden document sends nothing", function () {
  const t = holding();
  t.follower.visible(false);
  assert.strictEqual(t.follower.active(), false);
  t.follower.visible(false);
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, []);
});

test("a document hidden before its take is answered sends nothing after it", function () {
  const t = withoutSize();
  t.follower.used();
  t.follower.visible(false);
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
});

test("closing sends nothing", function () {
  const t = holding();
  t.follower.close();
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, []);
  assert.strictEqual(t.follower.active(), false);
});

test("closing before the first catch-up has ended sends nothing", function () {
  const t = setup();
  t.follower.connected();
  t.follower.resetApplied();
  t.follower.close();
  assert.deepStrictEqual(t.sent, []);
});

test("after closing nothing is sent and no timer fires", function () {
  const t = holding();
  t.follower.roomChanged();
  t.follower.focused(false);
  t.follower.focused(true);
  assert.strictEqual(t.clock.pending(), 2);
  t.follower.close();
  assert.strictEqual(t.clock.pending(), 0);
  t.sent.length = 0;

  t.follower.close();
  endCatchUp(t, "you");
  t.follower.visible(false);
  t.follower.visible(true);
  t.follower.focused(false);
  t.follower.focused(true);
  t.follower.roomChanged();
  t.follower.used();
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, []);
  assert.strictEqual(t.clock.pending(), 0);
});

test("after a disconnect nothing is sent until the next catch-up ends", function () {
  const t = holding();
  t.state.measure = OTHER_SIZE;
  t.follower.roomChanged();

  t.follower.disconnected();
  t.clock.advance(SETTLE_MS);
  t.follower.used();
  t.follower.visible(false);
  t.follower.visible(true);
  t.follower.focused(false);
  t.follower.focused(true);
  t.follower.connected();
  t.follower.used();
  t.follower.resetApplied();
  t.follower.used();
  told(t, "page");
  t.follower.responderApplied(false);
  assert.deepStrictEqual(t.sent, []);
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, ["take 120x40"]);
});

test("room changes during an adjustment send nothing, and its end sends one take", function () {
  const t = holding();
  t.follower.adjustmentStarted();
  changeRoom(t, { cols: 110, rows: 30 });
  t.state.measure = OTHER_SIZE;
  t.follower.roomChanged();
  t.clock.advance(SETTLE_MS - 1);
  assert.deepStrictEqual(t.sent, []);

  t.follower.adjustmentEnded(true);
  assert.deepStrictEqual(t.sent, ["take 120x40"]);
  t.clock.advance(10 * SETTLE_MS);
  assert.strictEqual(t.sent.length, 1);
});

test("the settle after an adjustment sends nothing when its take was already answered", function () {
  const t = holding();
  t.follower.adjustmentStarted();
  t.state.measure = OTHER_SIZE;
  t.follower.roomChanged();
  t.follower.adjustmentEnded(true);
  told(t, "you", OTHER_SIZE);
  t.clock.advance(10 * SETTLE_MS);
  assert.deepStrictEqual(t.sent, ["take 120x40"]);
});

for (const [name, activate] of [
  [
    "a held focus",
    function (t) {
      t.follower.focused(true);
      t.clock.advance(FOCUS_HOLD_MS);
    },
  ],
  ["use", (t) => t.follower.used()],
] satisfies [string, (t: Page) => void][]) {
  test(`a page made active by ${name} during an adjustment sends its one take at the end`, function () {
    const t = lostFocus();
    t.follower.adjustmentStarted();
    activate(t);
    t.clock.advance(LONG_MS);
    assert.strictEqual(t.follower.active(), true);
    assert.deepStrictEqual(t.sent, []);

    t.follower.adjustmentEnded(false);
    assert.deepStrictEqual(t.sent, ["take 100x30"]);
    t.clock.advance(LONG_MS);
    assert.strictEqual(t.sent.length, 1);
  });
}

test("an adjustment begun by a use after a loss of focus sends one take at its end", function () {
  const t = holding();
  t.follower.focused(false);
  t.clock.advance(300);
  t.follower.adjustmentStarted();
  t.follower.used();
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, []);

  t.state.measure = OTHER_SIZE;
  t.follower.adjustmentEnded(true);
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, ["take 120x40"]);
});

test("the first request after a catch-up that falls into an adjustment is made at its end", function () {
  const t = setup();
  endCatchUp(t, "page");
  t.follower.adjustmentStarted();
  t.clock.advance(10 * SETTLE_MS);
  assert.deepStrictEqual(t.sent, []);
  t.follower.adjustmentEnded(false);
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
});

test("an active page that does not own the size takes it at the end of an adjustment that changed the width", function () {
  const t = withoutSize();
  t.follower.adjustmentStarted();
  t.follower.adjustmentEnded(true);
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
});

test("a focus lost during an adjustment sends nothing, and the end asks for the room of a page that owns the size", function () {
  const t = holding();
  t.follower.adjustmentStarted();
  t.follower.used();
  t.follower.focused(false);
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, []);

  t.state.measure = OTHER_SIZE;
  t.follower.adjustmentEnded(true);
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, ["keep 120x40"]);
});

test("a focus lost during an adjustment leaves the size to the page that owns it", function () {
  const t = withoutSize();
  t.follower.adjustmentStarted();
  t.follower.used();
  t.follower.focused(false);
  t.follower.adjustmentEnded(true);
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, []);
});

test("an adjustment that ends before the catch-up does sends nothing, and the settle after it asks", function () {
  const t = setup();
  t.follower.adjustmentStarted();
  t.follower.used();
  t.follower.adjustmentEnded(true);
  t.follower.connected();
  t.follower.resetApplied();
  t.follower.adjustmentStarted();
  t.follower.used();
  t.follower.adjustmentEnded(true);
  told(t, "page");
  t.follower.responderApplied(false);
  assert.deepStrictEqual(t.sent, []);
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
});

test("an adjustment that changed nothing and held no request back sends nothing at its end", function () {
  const t = withoutSize();
  t.follower.adjustmentStarted();
  t.follower.adjustmentEnded(false);
  t.clock.advance(10 * SETTLE_MS);
  assert.deepStrictEqual(t.sent, []);
});

test("a press on a page that holds the size at an unchanged width sends nothing", function () {
  const t = holding();
  t.follower.adjustmentStarted();
  t.follower.used();
  t.follower.adjustmentEnded(false);
  t.clock.advance(10 * SETTLE_MS);
  assert.deepStrictEqual(t.sent, []);
});

test("a request held back in one adjustment is not made at the end of the next", function () {
  const t = withoutSize();
  t.follower.adjustmentStarted();
  t.follower.used();
  t.follower.adjustmentEnded(false);
  told(t, "page");
  t.follower.adjustmentStarted();
  t.follower.adjustmentEnded(false);
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
});

for (const [held, hold] of [
  ["take", (t) => t.follower.used()],
  ["keep", (t) => changeRoom(t, { cols: 110, rows: 30 })],
] satisfies [string, (t: Page) => void][]) {
  test(`a cut leaves a ${held} held back to the settle, at the new room`, function () {
    const t = withoutSize();
    t.follower.adjustmentStarted();
    hold(t);
    t.follower.adjustmentCut();
    t.clock.advance(100);
    t.state.measure = OTHER_SIZE;
    t.follower.roomChanged();
    t.clock.advance(SETTLE_MS - 1);
    assert.deepStrictEqual(t.sent, []);
    t.clock.advance(1);
    assert.deepStrictEqual(t.sent, [held + " 120x40"]);
    t.clock.advance(10 * SETTLE_MS);
    assert.strictEqual(t.sent.length, 1);
  });
}

test("a cut with no request held back starts no settle and sends nothing", function () {
  const t = withoutSize();
  t.follower.adjustmentStarted();
  t.follower.adjustmentCut();
  assert.strictEqual(t.clock.pending(), 0);
  assert.deepStrictEqual(t.sent, []);
});

test("a cut followed by closing sends nothing", function () {
  const t = holding();
  t.follower.adjustmentStarted();
  t.follower.used();
  t.follower.adjustmentCut();
  t.follower.close();
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, []);
});

test("closing ends an adjustment: neither its end nor its cut sends anything after it", function () {
  const t = withoutSize();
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
  const t = withoutSize();
  t.follower.adjustmentStarted();
  t.follower.used();
  t.follower.adjustmentStarted();
  t.follower.adjustmentEnded(false);
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
});

test("an end or a cut without a start changes nothing", function () {
  const t = withoutSize();
  t.follower.adjustmentEnded(true);
  t.follower.adjustmentCut();
  assert.strictEqual(t.clock.pending(), 0);
  assert.deepStrictEqual(t.sent, []);
});

test("an adjustment outlives a reconnection: nothing is sent until its end", function () {
  const t = withoutSize();
  t.follower.adjustmentStarted();
  t.follower.disconnected();
  endCatchUp(t, "page");
  t.follower.used();
  t.clock.advance(10 * SETTLE_MS);
  assert.deepStrictEqual(t.sent, []);
  t.follower.adjustmentEnded(false);
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
});

test("a disconnect drops a request held back, and the settle after the next catch-up asks instead", function () {
  const t = withoutSize();
  t.follower.adjustmentStarted();
  t.follower.used();
  t.follower.disconnected();
  endCatchUp(t, "page");
  t.follower.adjustmentEnded(false);
  assert.deepStrictEqual(t.sent, []);
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
});

test("a page is settled once caught up, with the request that follows answered and its size on the terminal", function () {
  const t = setup({ current: OTHER_SIZE });
  const settled = () => t.follower.isSettled();
  assert.strictEqual(settled(), false);
  t.follower.connected();
  assert.strictEqual(settled(), false);
  t.follower.resetApplied();
  told(t, "page");
  assert.strictEqual(settled(), false);
  t.follower.responderApplied(false);
  assert.strictEqual(settled(), false);
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
  assert.strictEqual(settled(), false);

  t.follower.factApplied(factFor(t, "you", SIZE));
  assert.strictEqual(
    settled(),
    false,
    "the terminal does not show the size yet",
  );
  t.state.current = SIZE;
  assert.strictEqual(settled(), true);

  endCatchUp(t, "you");
  assert.strictEqual(
    settled(),
    false,
    "a second catch-up on the same connection",
  );
  t.clock.advance(SETTLE_MS);
  told(t, "you");
  assert.strictEqual(settled(), true);
});

test("an answer to an earlier request does not settle a page", function () {
  const t = withoutSize();
  t.follower.used();
  const first = factFor(t, "you", SIZE);
  t.state.measure = OTHER_SIZE;
  t.follower.used();
  t.state.current = SIZE;
  t.follower.factApplied(first);
  assert.strictEqual(t.follower.isSettled(), false);
  told(t, "you", OTHER_SIZE);
  assert.strictEqual(t.follower.isSettled(), true);
});

test("a refused request settles a page at the size of the page that owns it", function () {
  const t = withoutSize();
  changeRoom(t, OTHER_SIZE);
  assert.strictEqual(t.follower.isSettled(), false);
  told(t, "page", SIZE, "refused");
  assert.strictEqual(t.follower.isSettled(), true);
});

test("a request answered with not yet settles a page as soon as the sizes match, with no further answer", function () {
  const t = withoutSize();
  t.follower.used();
  t.follower.factApplied(factFor(t, "you", SIZE, "notYet"));
  t.state.current = OTHER_SIZE;
  assert.strictEqual(t.follower.isSettled(), false);
  t.state.current = SIZE;
  assert.strictEqual(t.follower.isSettled(), true);
});

test("a page that owns the size is settled only at the size its room holds", function () {
  const t = holding();
  told(t, "you", OTHER_SIZE);
  assert.strictEqual(t.follower.isSettled(), false);
  t.state.measure = OTHER_SIZE;
  assert.strictEqual(t.follower.isSettled(), true);
});

test("another page's change of the size leaves a page settled once its terminal shows it", function () {
  const t = withoutSize();
  t.follower.factApplied(factFor(t, "page", OTHER_SIZE));
  assert.strictEqual(t.follower.isSettled(), false);
  t.state.current = OTHER_SIZE;
  assert.strictEqual(t.follower.isSettled(), true);
});

test("a page with no room to measure asks for nothing and is settled at the size it is told", function () {
  const t = setup({ measure: null });
  endCatchUp(t, "page");
  t.clock.advance(SETTLE_MS);
  assert.deepStrictEqual(t.sent, []);
  assert.strictEqual(t.follower.isSettled(), true);
});

test("a fact older than the latest one is ignored, and one of the same generation is not", function () {
  const t = holding();
  const latest = t.follower.fact!;
  t.follower.factApplied({
    ...latest,
    generation: latest.generation - 1,
    owner: "page",
    cols: OTHER_SIZE.cols,
  });
  assert.strictEqual(t.follower.isSettled(), true);
  t.follower.factApplied({ ...latest, cols: OTHER_SIZE.cols });
  assert.strictEqual(t.follower.isSettled(), false);
});

test("a new connection's facts are believed although their generation begins again", function () {
  const t = holding();
  t.state.generation = 0;
  t.follower.disconnected();
  catchUp(t, "you");
  assert.strictEqual(t.follower.isSettled(), true);
  told(t, "page");
  t.follower.used();
  assert.deepStrictEqual(t.sent, ["take 100x30"]);
});

test("a disconnected or closed page is not settled", function () {
  const lost = holding();
  lost.follower.disconnected();
  assert.strictEqual(lost.follower.isSettled(), false);

  const closed = holding();
  closed.follower.close();
  assert.strictEqual(closed.follower.isSettled(), false);
});

test("a page is not settled while a changed room settles, a focus is held or the divider moves", function () {
  const room = holding();
  room.follower.roomChanged();
  assert.strictEqual(room.follower.isSettled(), false);
  room.clock.advance(SETTLE_MS);
  assert.strictEqual(room.follower.isSettled(), true);

  const focus = holding();
  focus.follower.focused(false);
  assert.strictEqual(focus.follower.isSettled(), true);
  focus.follower.focused(true);
  assert.strictEqual(focus.follower.isSettled(), false);
  focus.clock.advance(FOCUS_HOLD_MS);
  assert.strictEqual(focus.follower.isSettled(), true);

  const divider = holding();
  divider.follower.adjustmentStarted();
  assert.strictEqual(divider.follower.isSettled(), false);
  divider.follower.adjustmentEnded(false);
  assert.strictEqual(divider.follower.isSettled(), true);
});

/* A page that holds the size, and what isSettled() said and how many frames were sent at each call
   of mayHaveSettled() since. */
function holdingAndNotified() {
  const notified: [boolean, number][] = [];
  const t = holding();
  t.follower.page!.mayHaveSettled = () =>
    notified.push([t.follower.isSettled(), t.sent.length]);
  return { ...t, notified: notified };
}

test("the page is notified when a fact answers its request", function () {
  const t = holdingAndNotified();
  changeRoom(t, OTHER_SIZE);
  t.notified.length = 0;
  told(t, "you", OTHER_SIZE);
  assert.deepStrictEqual(t.notified, [[true, 1]]);
});

test("the page is notified once a changed room has settled", function () {
  const t = holdingAndNotified();
  t.follower.roomChanged();
  t.clock.advance(SETTLE_MS - 1);
  assert.deepStrictEqual(t.notified, []);
  t.clock.advance(1);
  assert.deepStrictEqual(t.notified, [[true, 0]]);
});

test("the page is notified when the focus is lost", function () {
  const t = holdingAndNotified();
  t.follower.focused(false);
  assert.deepStrictEqual(t.notified, [[true, 0]]);
});

test("the page is notified that a wait for the focus has ended only after the request it leads to", function () {
  const t = holdingAndNotified();
  told(t, "page");
  t.follower.focused(false);
  t.notified.length = 0;

  t.follower.focused(true);
  t.clock.advance(FOCUS_HOLD_MS);
  assert.deepStrictEqual(t.notified, [[false, 1]]);
});

test("the page is notified when a held focus is lost again", function () {
  const t = holdingAndNotified();
  t.follower.focused(false);
  t.follower.focused(true);
  t.notified.length = 0;
  t.follower.focused(false);
  assert.deepStrictEqual(t.notified, [[true, 0]]);
});

test("the page is notified when an adjustment ends or is cut", function () {
  const t = holdingAndNotified();
  t.follower.adjustmentStarted();
  t.follower.adjustmentEnded(false);
  assert.deepStrictEqual(t.notified, [[true, 0]]);
  t.follower.adjustmentStarted();
  t.follower.adjustmentCut();
  assert.deepStrictEqual(t.notified.pop(), [true, 0]);
});

/* A page whose server sends no facts, its first catch-up ended and the settle after it over. */
function withoutFacts(isResponder: boolean, options?: SetupOptions) {
  const t = setup(options);
  t.follower.connected();
  t.follower.resetApplied();
  t.follower.responderApplied(isResponder);
  t.clock.advance(SETTLE_MS);
  return t;
}

function showSize(t: Page, size: Size) {
  t.state.current = size;
  t.follower.sizeApplied();
}

test("a server that sends no facts is asked with one fit, and the owner and the size settle the page", function () {
  const t = withoutFacts(false, { current: OTHER_SIZE });
  t.follower.used();
  assert.deepStrictEqual(t.sent, ["fit 100x30"]);
  t.follower.responderApplied(true);
  assert.strictEqual(t.follower.isSettled(), false);
  showSize(t, SIZE);
  assert.strictEqual(t.follower.isSettled(), true);

  t.follower.visible(false);
  t.clock.advance(LONG_MS);
  assert.deepStrictEqual(t.sent, ["fit 100x30"]);
  assert.strictEqual(t.follower.isSettled(), true);
});

test("without facts a changed room is asked for only by the responder", function () {
  const owner = withoutFacts(true, { current: SIZE });
  changeRoom(owner, OTHER_SIZE);
  assert.deepStrictEqual(owner.sent, ["fit 120x40"]);

  const other = withoutFacts(false, { current: SIZE });
  other.follower.responderApplied(false);
  other.sent.length = 0;
  changeRoom(other, OTHER_SIZE);
  assert.deepStrictEqual(other.sent, []);
  assert.strictEqual(other.follower.isSettled(), true);
});

test("without facts a page that does not own the size sends nothing when it is hidden", function () {
  const t = withoutFacts(false, { current: SIZE, visible: false });
  t.follower.visible(true);
  t.follower.responderApplied(false);
  assert.deepStrictEqual(t.sent, ["fit 100x30"]);
  t.follower.visible(false);
  assert.strictEqual(t.sent.length, 1);
});

test("without facts a use asks for the room's size when an earlier request has changed the terminal since", function () {
  const t = withoutFacts(true, { current: SIZE });
  changeRoom(t, OTHER_SIZE);
  changeRoom(t, { cols: 80, rows: 24 });
  t.state.measure = SIZE;
  t.follower.used();
  assert.deepStrictEqual(t.sent, ["fit 120x40", "fit 80x24"]);
  showSize(t, OTHER_SIZE);
  t.follower.used();
  assert.deepStrictEqual(t.sent, ["fit 120x40", "fit 80x24", "fit 100x30"]);
});

for (const isResponder of [true, false]) {
  test(`without facts a room that is back before its request is answered is asked for again, on a page that was ${isResponder ? "" : "not "}the responder`, function () {
    const t = withoutFacts(isResponder, {
      current: SIZE,
      measure: isResponder ? SIZE : OTHER_SIZE,
    });
    if (isResponder) changeRoom(t, OTHER_SIZE);
    changeRoom(t, SIZE);
    if (!isResponder) t.follower.responderApplied(true);
    showSize(t, OTHER_SIZE);
    assert.deepStrictEqual(t.sent, ["fit 120x40", "fit 100x30"]);
    showSize(t, SIZE);
    assert.strictEqual(t.follower.isSettled(), true);
    assert.strictEqual(t.sent.length, 2);
  });
}
